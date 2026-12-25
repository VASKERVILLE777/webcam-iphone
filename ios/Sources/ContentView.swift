import AVFoundation
import SwiftUI

struct ContentView: View {
    @ObservedObject var model: StreamModel

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            CameraPreview(camera: model.camera).ignoresSafeArea()

            VStack {
                HStack(spacing: 8) {
                    Circle()
                        .fill(model.connected ? Color.green : Color.orange)
                        .frame(width: 10, height: 10)
                    Text(model.statusText).font(.footnote)
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 8)
                .background(Color.black.opacity(0.6), in: Capsule())
                .padding(.top, 8)

                Spacer()

                HStack(spacing: 16) {
                    Button(action: model.toggleCamera) {
                        Label("Cambiar cámara", systemImage: "arrow.triangle.2.circlepath.camera")
                    }
                    Button(action: model.toggleTorch) {
                        Label("Linterna", systemImage: model.settings.torch ? "bolt.fill" : "bolt.slash")
                    }
                    .disabled(model.settings.front)
                    Button(action: model.toggleHeight) {
                        Text(verbatim: "\(model.settings.height)p")
                    }
                }
                .labelStyle(.iconOnly)
                .font(.title3)
                .padding(16)
                .background(Color.black.opacity(0.6), in: Capsule())
                .padding(.bottom, 16)
            }
            .foregroundColor(.white)

            if model.permissionDenied {
                VStack(spacing: 12) {
                    Text("La app no tiene permiso para usar la cámara.")
                    Button("Abrir Ajustes") {
                        if let url = URL(string: UIApplication.openSettingsURLString) {
                            UIApplication.shared.open(url)
                        }
                    }
                    .buttonStyle(.borderedProminent)
                }
                .foregroundColor(.white)
                .padding(24)
                .background(Color.black.opacity(0.85), in: RoundedRectangle(cornerRadius: 16))
            }
        }
        .preferredColorScheme(.dark)
    }
}

/// Vista previa que se mantiene derecha al girar el teléfono y avisa a la
/// cámara para que el video enviado gire igual.
struct CameraPreview: UIViewRepresentable {
    let camera: Camera

    func makeUIView(context: Context) -> PreviewView {
        let view = PreviewView()
        view.camera = camera
        view.previewLayer.session = camera.session
        view.previewLayer.videoGravity = .resizeAspect
        return view
    }

    func updateUIView(_ view: PreviewView, context: Context) {
        view.applyOrientation()
    }

    final class PreviewView: UIView {
        weak var camera: Camera?

        override class var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }
        var previewLayer: AVCaptureVideoPreviewLayer { layer as! AVCaptureVideoPreviewLayer }

        override func layoutSubviews() {
            super.layoutSubviews()
            applyOrientation()
        }

        func applyOrientation() {
            guard let interface = window?.windowScene?.interfaceOrientation else { return }
            let orientation: AVCaptureVideoOrientation
            switch interface {
            case .landscapeLeft: orientation = .landscapeLeft
            case .landscapeRight: orientation = .landscapeRight
            case .portraitUpsideDown: orientation = .portraitUpsideDown
            default: orientation = .portrait
            }
            if let connection = previewLayer.connection, connection.isVideoOrientationSupported {
                connection.videoOrientation = orientation
            }
            camera?.setOrientation(orientation)
        }
    }
}
