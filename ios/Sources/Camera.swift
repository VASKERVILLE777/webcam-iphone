import AVFoundation

/// Captura fotogramas NV12 de la cámara elegida, a 30 por segundo.
final class Camera: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate {
    let session = AVCaptureSession()

    /// Se llaman desde la cola de la cámara.
    var onFrame: ((CVPixelBuffer, CMTime) -> Void)?
    var onError: ((String) -> Void)?

    private let queue = DispatchQueue(label: "webcam.camera", qos: .userInteractive)
    private let output = AVCaptureVideoDataOutput()
    private var input: AVCaptureDeviceInput?
    private var orientation = AVCaptureVideoOrientation.portrait
    private static let framesPerSecond: Int32 = 30

    override init() {
        super.init()
        output.videoSettings = [
            kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
        ]
        output.alwaysDiscardsLateVideoFrames = true
        output.setSampleBufferDelegate(self, queue: queue)
    }

    func start(_ settings: CameraSettings) {
        queue.async {
            self.applySettings(settings)
            if !self.session.isRunning { self.session.startRunning() }
            // La linterna solo se enciende con la sesión en marcha.
            self.applyTorch(settings.torch)
        }
    }

    func configure(_ settings: CameraSettings) {
        queue.async {
            self.applySettings(settings)
            self.applyTorch(settings.torch)
        }
    }

    func stop() {
        queue.async {
            if self.session.isRunning { self.session.stopRunning() }
        }
    }

    func setOrientation(_ orientation: AVCaptureVideoOrientation) {
        queue.async {
            self.orientation = orientation
            self.applyOrientation()
        }
    }

    private func applySettings(_ settings: CameraSettings) {
        let position: AVCaptureDevice.Position = settings.front ? .front : .back

        session.beginConfiguration()
        defer { session.commitConfiguration() }

        if input?.device.position != position {
            guard let device = AVCaptureDevice.default(.builtInWideAngleCamera, for: .video, position: position),
                  let newInput = try? AVCaptureDeviceInput(device: device) else {
                onError?("No se pudo abrir la cámara")
                return
            }
            // La cámara nueva puede no admitir el tamaño anterior.
            session.sessionPreset = .high
            if let input { session.removeInput(input) }
            input = nil
            guard session.canAddInput(newInput) else {
                onError?("No se pudo abrir la cámara")
                return
            }
            session.addInput(newInput)
            input = newInput
        }
        if !session.outputs.contains(output), session.canAddOutput(output) {
            session.addOutput(output)
        }

        let preset: AVCaptureSession.Preset = settings.height >= 1080 ? .hd1920x1080 : .hd1280x720
        if session.canSetSessionPreset(preset) { session.sessionPreset = preset }

        if let device = input?.device, (try? device.lockForConfiguration()) != nil {
            let duration = CMTime(value: 1, timescale: Self.framesPerSecond)
            let supported = device.activeFormat.videoSupportedFrameRateRanges.contains {
                $0.minFrameRate <= Double(Self.framesPerSecond) && $0.maxFrameRate >= Double(Self.framesPerSecond)
            }
            if supported {
                device.activeVideoMinFrameDuration = duration
                device.activeVideoMaxFrameDuration = duration
            }
            device.unlockForConfiguration()
        }
        applyOrientation()
    }

    private func applyOrientation() {
        guard let connection = output.connection(with: .video),
              connection.isVideoOrientationSupported else { return }
        connection.videoOrientation = orientation
    }

    private func applyTorch(_ on: Bool) {
        guard let device = input?.device, device.hasTorch,
              (try? device.lockForConfiguration()) != nil else { return }
        let mode: AVCaptureDevice.TorchMode = on ? .on : .off
        if device.isTorchModeSupported(mode) { device.torchMode = mode }
        device.unlockForConfiguration()
    }

    func captureOutput(_ output: AVCaptureOutput, didOutput sampleBuffer: CMSampleBuffer,
                       from connection: AVCaptureConnection) {
        guard let pixelBuffer = CMSampleBufferGetImageBuffer(sampleBuffer) else { return }
        onFrame?(pixelBuffer, CMSampleBufferGetPresentationTimeStamp(sampleBuffer))
    }
}
