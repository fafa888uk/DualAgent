import SwiftUI
import UIKit

enum WorkspaceTheme: String, CaseIterable, Identifiable {
    case system, light, dark, oled, aurora, glacier, graphite, custom
    var id: Self { self }
    var name: String {
        switch self {
        case .system: "跟随系统"
        case .light: "纯净浅色"
        case .dark: "深色模式"
        case .oled: "OLED 纯黑"
        case .aurora: "Aurora 极光"
        case .glacier: "冰川蓝"
        case .graphite: "石墨灰"
        case .custom: "自定义品牌色"
        }
    }
    var scheme: ColorScheme? {
        switch self {
        case .system, .custom: nil
        case .light, .glacier: .light
        default: .dark
        }
    }
    func tint(_ hex: String, dark: Bool) -> Color {
        switch self {
        case .aurora: return Color(workspaceHex: "82dbb6")
        case .glacier: return Color(workspaceHex: "236481")
        case .graphite: return Color(workspaceHex: "c2bfdb")
        case .custom:
            let n = UInt32(hex, radix:16) ?? 0x4268b4
            var c = [Double(n >> 16 & 255), Double(n >> 8 & 255), Double(n & 255)]
            func luminance(_ a: [Double]) -> Double {
                let v = a.map { c -> Double in let x = c/255; return x <= 0.04045 ? x/12.92 : pow((x+0.055)/1.055,2.4) }
                return v[0]*0.2126 + v[1]*0.7152 + v[2]*0.0722
            }
            let bg = luminance(dark ? [33,37,45] : [245,247,250])
            for _ in 0..<32 {
                let l = luminance(c)
                if (max(bg,l)+0.05)/(min(bg,l)+0.05) >= 4.5 { break }
                c = c.map { ($0*0.88+(dark ? 255.0 : 0.0)*0.12).rounded() }
            }
            return Color(red:c[0]/255,green:c[1]/255,blue:c[2]/255)
        default: return Color(workspaceHex: dark ? "a6bfff" : "4268b4")
        }
    }
    var canvas: Color {
        switch self {
        case .oled: .black
        case .aurora: Color(workspaceHex: "112325")
        case .glacier: Color(workspaceHex: "eaf2f7")
        case .graphite: Color(workspaceHex: "212124")
        default: Color(uiColor: .systemGroupedBackground)
        }
    }
}
extension Color {
    init(workspaceHex hex: String) {
        let n = UInt32(hex, radix: 16) ?? 0x4268b4
        self.init(red: Double(n >> 16 & 255)/255, green: Double(n >> 8 & 255)/255, blue: Double(n & 255)/255)
    }
}
struct WorkspaceAppearance: View {
    @AppStorage("da.theme") private var theme: WorkspaceTheme = .system
    @AppStorage("da.brand") private var hex = "4268b4"
    var body: some View {
        GlassCard {
            VStack(alignment: .leading, spacing: 10) {
                Label("外观", systemImage: "circle.lefthalf.filled").font(.headline)
                Picker("主题", selection: $theme) {
                    ForEach(WorkspaceTheme.allCases) { Text($0.name).tag($0) }
                }.pickerStyle(.menu)
                if theme == .custom {
                    ColorPicker("品牌色", selection: Binding(get: { Color(workspaceHex: hex) }, set: { color in
                        var r: CGFloat = 0, g: CGFloat = 0, b: CGFloat = 0, a: CGFloat = 0
                        if UIColor(color).getRed(&r, green: &g, blue: &b, alpha: &a) {
                            hex = String(format: "%02x%02x%02x", Int((r*255).rounded()), Int((g*255).rounded()), Int((b*255).rounded()))
                        }
                    }), supportsOpacity: false)
                }
            }.frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}
struct WorkspaceCanvas: ViewModifier {
    @AppStorage("da.theme") private var theme: WorkspaceTheme = .system
    func body(content: Content) -> some View { content.background(theme.canvas) }
}
