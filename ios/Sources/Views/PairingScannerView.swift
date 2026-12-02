import AVFoundation
import SwiftUI

/// QR scanner for one-time pairing payloads (AVFoundation metadata output).
struct PairingScannerView: View {
    var onScanned: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var failed = false

    var body: some View {
        ZStack {
            if failed {
                VStack(spacing: 12) {
                    Image(systemName: "camera.slash").font(.largeTitle)
                    Text("无法使用相机。请检查相机权限，或返回上一页粘贴配对内容。")
                        .multilineTextAlignment(.center)
                        .padding()
                    Button("关闭") { dismiss() }
                }
            } else {
                ScannerRepresentable { value in
                    onScanned(value)
                } onFail: {
                    failed = true
                }
                .ignoresSafeArea()
                VStack {
                    Spacer()
                    Text("对准 Windows 端显示的配对二维码")
                        .padding(10)
                        .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 10))
                        .padding(.bottom, 30)
                }
            }
        }
    }
}

private struct ScannerRepresentable: UIViewControllerRepresentable {
    var onValue: (String) -> Void
    var onFail: () -> Void

    func makeUIViewController(context: Context) -> ScannerViewController {
        let vc = ScannerViewController()
        vc.onValue = onValue
        vc.onFail = onFail
        return vc
    }

    func updateUIViewController(_ uiViewController: ScannerViewController, context: Context) {}
}

final class ScannerViewController: UIViewController, AVCaptureMetadataOutputObjectsDelegate {
    var onValue: ((String) -> Void)?
    var onFail: (() -> Void)?
    private let session = AVCaptureSession()
    private var delivered = false

    override func viewDidLoad() {
        super.viewDidLoad()
        guard let device = AVCaptureDevice.default(for: .video),
              let input = try? AVCaptureDeviceInput(device: device),
              session.canAddInput(input) else {
            onFail?()
            return
        }
        session.addInput(input)
        let output = AVCaptureMetadataOutput()
        guard session.canAddOutput(output) else {
            onFail?()
            return
        }
        session.addOutput(output)
        output.setMetadataObjectsDelegate(self, queue: .main)
        output.metadataObjectTypes = [.qr]
        let preview = AVCaptureVideoPreviewLayer(session: session)
        preview.frame = view.layer.bounds
        preview.videoGravity = .resizeAspectFill
        view.layer.addSublayer(preview)
        DispatchQueue.global(qos: .userInitiated).async { [session] in
            session.startRunning()
        }
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        if session.isRunning { session.stopRunning() }
    }

    func metadataOutput(_ output: AVCaptureMetadataOutput,
                        didOutput metadataObjects: [AVMetadataObject],
                        from connection: AVCaptureConnection) {
        guard !delivered,
              let object = metadataObjects.first as? AVMetadataMachineReadableCodeObject,
              let value = object.stringValue else { return }
        delivered = true
        session.stopRunning()
        onValue?(value)
    }
}
