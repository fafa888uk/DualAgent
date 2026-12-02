import SwiftUI

@main
struct DualAgentApp: App {
    @StateObject private var state = AppState()
    @Environment(\.scenePhase) private var scenePhase

    var body: some Scene {
        WindowGroup {
            RootView()
                .environmentObject(state)
                .task {
                    await state.unlockIfNeeded()
                    await state.refresh()
                }
                .onChange(of: scenePhase) { _, phase in
                    if phase == .active {
                        Task { await state.refresh() }
                    }
                }
        }
    }
}

/// Liquid Glass surface: iOS 26 glassEffect where available, Material
/// fallback on earlier systems (deployment target iOS 17).
///
/// Two guards are required, not one:
/// - Compile time: `glassEffect` only exists in the iOS 26 SDK (Xcode 26,
///   Swift 6.2). A runtime `#available` check alone cannot save a build
///   made with an older SDK, where the symbol does not exist at all.
/// - Runtime: even when built with the iOS 26 SDK, devices below iOS 26
///   must take the Material path.
struct GlassCard<Content: View>: View {
    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency
    @ViewBuilder var content: Content

    var body: some View {
        if reduceTransparency {
            content.padding(14).background(Color(uiColor: .secondarySystemBackground), in: RoundedRectangle(cornerRadius: 18))
        } else {
#if compiler(>=6.2)
        if #available(iOS 26.0, *) {
            content
                .padding(14)
                .glassEffect(.regular, in: .rect(cornerRadius: 18))
        } else {
            materialSurface
        }
#else
        materialSurface
#endif
        }
    }

    private var materialSurface: some View {
        content
            .padding(14)
            .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 18))
    }
}

struct ConnectionBanner: View {
    @EnvironmentObject var state: AppState

    var body: some View {
        HStack(spacing: 8) {
            Circle()
                .fill(color)
                .frame(width: 9, height: 9)
            Text(label)
                .font(.footnote)
                .foregroundStyle(.secondary)
            Spacer()
        }
        .padding(.horizontal, 4)
    }

    private var color: Color {
        switch state.connection {
        case .online: return .green
        case .offline: return .red
        case .unpaired: return .orange
        case .unknown: return .gray
        }
    }

    private var label: String {
        switch state.connection {
        case .online: return "Bridge 在线 · 数据为实时状态"
        case .offline: return "Bridge 离线 · 显示的是上次同步数据，不代表任务仍在运行"
        case .unpaired: return "未配对 · 请到「我的」页扫码配对 Windows 端"
        case .unknown: return "正在检测连接…"
        }
    }
}

struct RootView: View {
    @AppStorage("da.theme") private var theme: WorkspaceTheme = .system
    @AppStorage("da.brand") private var hex = "4268b4"
    @Environment(\.colorScheme) private var scheme
    @EnvironmentObject var state: AppState

    var body: some View {
        Group {
            if state.requireBiometrics && state.api.isPaired && !state.unlocked {
                VStack(spacing: 16) {
                    Image(systemName: "faceid")
                        .font(.system(size: 44))
                    Text("DualAgent 已锁定")
                        .font(.headline)
                    Button("用 Face ID 解锁") {
                        Task { await state.unlockIfNeeded() }
                    }
                    .buttonStyle(.borderedProminent)
                }
                .padding()
            } else {
                TabView {
                    HomeView()
                        .tabItem { Label("消息", systemImage: "bubble.left.and.bubble.right") }
                    GroupsView()
                        .tabItem { Label("团队", systemImage: "person.3") }
                    ProjectsView()
                        .tabItem { Label("项目", systemImage: "folder") }
                    TasksView()
                        .tabItem { Label("任务", systemImage: "checklist") }
                    MeView()
                        .tabItem { Label("我的", systemImage: "person.crop.circle") }
                }
            }
        }
        .preferredColorScheme(theme.scheme)
        .tint(theme.tint(hex, dark: (theme.scheme ?? scheme) == .dark))
    }
}
