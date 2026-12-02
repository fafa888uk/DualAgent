import SwiftUI

/// Me: pairing & device management, security options, version info.
struct MeView: View {
    @EnvironmentObject var state: AppState
    @State private var confirmUnpair = false
    @State private var pairing = false
    @State private var showScanner = false
    @State private var manualPairing: String = ""
    @State private var pairNote: String?

    var body: some View {
        NavigationStack {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 14) {
                    WorkspaceAppearance()
                    GlassCard {
                        VStack(alignment: .leading, spacing: 8) {
                            Text("设备配对").font(.headline)
                            if state.api.isPaired {
                                Label("已配对 Bridge：\(state.api.baseURL ?? "")", systemImage: "checkmark.circle.fill")
                                    .font(.footnote).foregroundStyle(.green)
                                Button("解绑本机（撤销本地令牌）", role: .destructive) {
                                    confirmUnpair = true
                                }
                                Text("解绑只清除本机 Keychain 中的令牌；如需彻底撤销，请同时在 Windows 端 Bridge 设备列表中撤销本设备。")
                                    .font(.caption).foregroundStyle(.secondary)
                            } else {
                                Text("扫描 Windows 端「工具中心 → Bridge 服务」生成的一次性二维码（5 分钟内有效、单次使用）。")
                                    .font(.footnote).foregroundStyle(.secondary)
                                Button {
                                    showScanner = true
                                } label: {
                                    Label("扫码配对", systemImage: "qrcode.viewfinder")
                                        .frame(maxWidth: .infinity)
                                }
                                .buttonStyle(.borderedProminent)
                                TextField("或粘贴配对 JSON", text: $manualPairing)
                                    .textFieldStyle(.roundedBorder)
                                    .autocorrectionDisabled()
                                    .textInputAutocapitalization(.never)
                                Button("用粘贴内容配对") {
                                    Task { await pair(raw: manualPairing) }
                                }
                                .disabled(manualPairing.isEmpty || pairing)
                                if pairing { ProgressView("正在配对…") }
                            }
                            if let pairNote {
                                Text(pairNote).font(.footnote).foregroundStyle(.secondary)
                            }
                        }
                    }

                    GlassCard {
                        VStack(alignment: .leading, spacing: 8) {
                            Text("安全").font(.headline)
                            Toggle("Face ID 解锁", isOn: $state.requireBiometrics)
                            Text("设备令牌保存在 Keychain（本机、解锁后可读）。远程控制只经已配对的 Bridge，不向公网暴露端口。")
                                .font(.caption).foregroundStyle(.secondary)
                        }
                    }

                    GlassCard {
                        VStack(alignment: .leading, spacing: 4) {
                            Text("关于").font(.headline)
                            Text("DualAgent iOS \(Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "未知") · 统一协议 v1")
                                .font(.footnote).foregroundStyle(.secondary)
                            Text("更新遵循 iOS 实际签名与安装机制：未签名 IPA 需自签后安装，本应用不会承诺绕过系统限制静默更新。")
                                .font(.caption).foregroundStyle(.secondary)
                        }
                    }
                }
                .padding()
            }
            .scrollDismissesKeyboard(.interactively)
            .modifier(WorkspaceCanvas())
            .navigationTitle("我的")
            .confirmationDialog("确认清除本机配对令牌？", isPresented: $confirmUnpair) {
                Button("解绑本机", role: .destructive) { state.api.unpair(); state.resetConnectionData(); state.unlocked = true; Task { await state.refresh() } }
                Button("取消", role: .cancel) {}
            }
            .sheet(isPresented: $showScanner) {
                PairingScannerView { raw in
                    showScanner = false
                    Task { await pair(raw: raw) }
                }
            }
        }
    }

    private func pair(raw: String) async {
        guard !pairing else { return }
        guard let payload = PairingPayload.parse(raw) else {
            pairNote = "配对内容无效：需要 Windows 端生成的配对 JSON。"
            return
        }
        pairing = true; defer { pairing = false }
        do {
            try await state.api.pair(payload: payload)
            state.resetConnectionData()
            manualPairing = ""
            pairNote = "配对成功，正在同步…"
            await state.refresh()
        } catch {
            pairNote = "配对失败：\((error as? LocalizedError)?.errorDescription ?? error.localizedDescription)"
        }
    }
}
