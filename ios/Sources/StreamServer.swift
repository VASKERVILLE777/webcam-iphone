import Foundation
import Network

struct ControlMessage: Decodable {
    var camera: String?
    var height: Int?
    var torch: Bool?
    var keyframe: Bool?
}

struct StateMessage: Encodable {
    var camera: String
    var height: Int
    var torch: Bool
    var running: Bool
}

private struct HelloMessage: Encodable {
    var app = "webcam-iphone"
    var proto = 1
    var name: String
}

/// Servidor TCP que solo escucha dentro del iPhone (127.0.0.1). La PC entra
/// por el cable USB mediante usbmuxd; desde la red Wi-Fi no se puede llegar.
/// El formato de los mensajes está en PROTOCOLO.md.
final class StreamServer {
    static let port: NWEndpoint.Port = 48620

    /// Se llaman desde la cola del servidor.
    var onConnectionChange: ((Bool) -> Void)?
    var onControl: ((ControlMessage) -> Void)?
    var onNeedKeyframe: (() -> Void)?
    var onError: ((String) -> Void)?

    private enum MessageType {
        static let hello: UInt8 = 1
        static let video: UInt8 = 2
        static let state: UInt8 = 3
        static let control: UInt8 = 16
    }

    private static let maxFramesInFlight = 6
    private static let maxControlLength = 64 * 1024

    private let queue = DispatchQueue(label: "webcam.server", qos: .userInteractive)
    private let lock = NSLock()
    private var streaming = false

    // Solo se tocan desde `queue`.
    private var listener: NWListener?
    private var connection: NWConnection?
    private var wanted = false
    private var deviceName = "iPhone"
    private var framesInFlight = 0
    private var waitingForKeyframe = true

    /// Se puede leer desde cualquier hilo.
    var isStreaming: Bool {
        lock.lock()
        defer { lock.unlock() }
        return streaming
    }

    func start(deviceName: String) {
        queue.async {
            self.deviceName = deviceName
            self.wanted = true
            if self.listener == nil { self.listen() }
        }
    }

    func stop() {
        queue.async {
            self.wanted = false
            self.listener?.cancel()
            self.listener = nil
            self.drop(self.connection)
        }
    }

    func send(_ frame: EncodedFrame) {
        queue.async {
            guard let connection = self.connection else { return }
            if self.waitingForKeyframe {
                guard frame.isKeyframe else { return }
                self.waitingForKeyframe = false
            }
            // Si la PC no da abasto, es mejor saltar fotogramas que acumular retraso.
            guard self.framesInFlight < Self.maxFramesInFlight else {
                self.waitingForKeyframe = true
                return
            }
            var payload = Data([frame.isKeyframe ? 1 : 0])
            withUnsafeBytes(of: frame.microseconds.bigEndian) { payload.append(contentsOf: $0) }
            payload.append(frame.data)

            self.framesInFlight += 1
            self.write(MessageType.video, payload, to: connection) { [weak self] in
                guard let self, self.connection === connection else { return }
                self.framesInFlight -= 1
                if self.waitingForKeyframe && self.framesInFlight == 0 { self.onNeedKeyframe?() }
            }
        }
    }

    func send(_ state: StateMessage) {
        queue.async {
            guard let connection = self.connection, let json = try? JSONEncoder().encode(state) else { return }
            self.write(MessageType.state, json, to: connection)
        }
    }

    private func listen() {
        let tcp = NWProtocolTCP.Options()
        tcp.noDelay = true
        let parameters = NWParameters(tls: nil, tcp: tcp)
        parameters.allowLocalEndpointReuse = true
        parameters.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: Self.port)

        guard let listener = try? NWListener(using: parameters) else {
            retry()
            return
        }
        listener.stateUpdateHandler = { [weak self, weak listener] state in
            guard let self, let listener, self.listener === listener else { return }
            if case .failed = state {
                listener.cancel()
                self.listener = nil
                self.retry()
            }
        }
        listener.newConnectionHandler = { [weak self] connection in self?.accept(connection) }
        self.listener = listener
        listener.start(queue: queue)
    }

    private func retry() {
        onError?("Reintentando abrir la conexión USB…")
        queue.asyncAfter(deadline: .now() + 1) {
            if self.wanted && self.listener == nil { self.listen() }
        }
    }

    private func accept(_ new: NWConnection) {
        drop(connection)
        connection = new
        framesInFlight = 0
        waitingForKeyframe = true

        new.stateUpdateHandler = { [weak self, weak new] state in
            guard let self, let new, self.connection === new else { return }
            switch state {
            case .ready:
                if let hello = try? JSONEncoder().encode(HelloMessage(name: self.deviceName)) {
                    self.write(MessageType.hello, hello, to: new)
                }
                self.setStreaming(true)
                self.onNeedKeyframe?()
                self.onConnectionChange?(true)
                self.receive(from: new)
            case .failed, .cancelled:
                self.drop(new)
            default:
                break
            }
        }
        new.start(queue: queue)
    }

    private func drop(_ old: NWConnection?) {
        guard let old, connection === old else { return }
        connection = nil
        setStreaming(false)
        old.cancel()
        onConnectionChange?(false)
    }

    private func setStreaming(_ value: Bool) {
        lock.lock()
        streaming = value
        lock.unlock()
    }

    private func write(_ type: UInt8, _ payload: Data, to connection: NWConnection,
                       completion: (() -> Void)? = nil) {
        var message = Data(capacity: payload.count + 5)
        message.append(type)
        withUnsafeBytes(of: UInt32(payload.count).bigEndian) { message.append(contentsOf: $0) }
        message.append(payload)
        connection.send(content: message, completion: .contentProcessed { [weak self] error in
            if error != nil { self?.drop(connection) } else { completion?() }
        })
    }

    private func receive(from connection: NWConnection) {
        connection.receive(minimumIncompleteLength: 5, maximumLength: 5) { [weak self] header, _, _, _ in
            guard let self else { return }
            guard let header, header.count == 5 else { return self.drop(connection) }
            let bytes = [UInt8](header)
            let length = bytes[1...].reduce(0) { $0 << 8 | Int($1) }
            guard length <= Self.maxControlLength else { return self.drop(connection) }
            guard length > 0 else { return self.receive(from: connection) }

            connection.receive(minimumIncompleteLength: length, maximumLength: length) { [weak self] body, _, _, _ in
                guard let self else { return }
                guard let body, body.count == length else { return self.drop(connection) }
                if bytes[0] == MessageType.control,
                   let control = try? JSONDecoder().decode(ControlMessage.self, from: body) {
                    self.onControl?(control)
                }
                self.receive(from: connection)
            }
        }
    }
}
