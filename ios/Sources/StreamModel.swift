import AVFoundation
import UIKit

struct CameraSettings: Equatable {
    var front = false
    var height = 1080
    var torch = false
}

/// Une cámara, compresor y servidor, y guarda el estado que se ve en pantalla.
/// Todo se usa desde el hilo principal, salvo los avisos marcados.
final class StreamModel: ObservableObject {
    @Published private(set) var settings = CameraSettings()
    @Published private(set) var connected = false
    @Published private(set) var permissionDenied = false
    @Published private(set) var errorText: String?

    let camera = Camera()
    private let encoder = H264Encoder()
    private let server = StreamServer()

    var statusText: String {
        if let errorText { return errorText }
        return connected ? "Enviando a la PC" : "Conecta el cable y abre el programa en la PC"
    }

    init() {
        // Estos cuatro avisos llegan desde hilos internos.
        camera.onFrame = { [encoder, server] pixelBuffer, time in
            if server.isStreaming { encoder.encode(pixelBuffer, time: time) }
        }
        encoder.onFrame = { [server] frame in server.send(frame) }
        server.onNeedKeyframe = { [encoder] in encoder.requestKeyframe() }
        camera.onError = { [weak self] text in
            DispatchQueue.main.async { self?.errorText = text }
        }

        server.onConnectionChange = { [weak self] connected in
            DispatchQueue.main.async {
                self?.connected = connected
                if connected { self?.sendState() }
            }
        }
        server.onControl = { [weak self] control in
            DispatchQueue.main.async { self?.apply(control) }
        }
        server.onError = { [weak self] text in
            DispatchQueue.main.async { self?.errorText = text }
        }
    }

    func enterForeground() {
        UIApplication.shared.isIdleTimerDisabled = true
        errorText = nil
        server.start(deviceName: UIDevice.current.name)
        AVCaptureDevice.requestAccess(for: .video) { [weak self] granted in
            DispatchQueue.main.async {
                guard let self else { return }
                self.permissionDenied = !granted
                if granted { self.camera.start(self.settings) }
            }
        }
    }

    /// iOS no deja usar la cámara en segundo plano, así que se cierra todo.
    func enterBackground() {
        UIApplication.shared.isIdleTimerDisabled = false
        camera.stop()
        server.stop()
        settings.torch = false
    }

    func toggleCamera() { update { $0.front.toggle() } }
    func toggleTorch() { update { $0.torch.toggle() } }
    func toggleHeight() { update { $0.height = $0.height == 1080 ? 720 : 1080 } }

    private func apply(_ control: ControlMessage) {
        update {
            if let camera = control.camera { $0.front = camera == "front" }
            if let height = control.height { $0.height = height >= 1080 ? 1080 : 720 }
            if let torch = control.torch { $0.torch = torch }
        }
        if control.keyframe == true { encoder.requestKeyframe() }
    }

    private func update(_ change: (inout CameraSettings) -> Void) {
        var next = settings
        change(&next)
        if next.front { next.torch = false }
        if next != settings {
            settings = next
            errorText = nil
            if !permissionDenied { camera.configure(next) }
        }
        sendState()
    }

    private func sendState() {
        server.send(StateMessage(
            camera: settings.front ? "front" : "back",
            height: settings.height,
            torch: settings.torch,
            running: !permissionDenied
        ))
    }
}
