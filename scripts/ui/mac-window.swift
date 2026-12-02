// Locate *only* the window owned by the packaged executable, or validate its screenshot.
import AppKit
import Vision
import Foundation
let args=CommandLine.arguments
if args.count == 3, args[1] == "window", let pid=Int(args[2]) {
    let entries=CGWindowListCopyWindowInfo([.optionOnScreenOnly,.excludeDesktopElements], kCGNullWindowID) as? [[String:Any]] ?? []
    for w in entries {
        guard w[kCGWindowOwnerPID as String] as? Int == pid,
              w[kCGWindowLayer as String] as? Int == 0,
              let id=w[kCGWindowNumber as String] as? Int,
              let rect=w[kCGWindowBounds as String] as? [String:Any],
              (rect["Width"] as? Double ?? 0)>480,
              (rect["Height"] as? Double ?? 0)>300 else { continue }
        print(id);exit(0)
    }
    exit(2)
}
if args.count == 3, args[1] == "inspect" {
    let u=URL(fileURLWithPath:args[2])
    let r=VNRecognizeTextRequest()
    r.recognitionLevel = .accurate; r.recognitionLanguages=["zh-Hans","en-US"]
    try VNImageRequestHandler(url:u, options:[:]).perform([r])
    let text=(r.results ?? []).compactMap{$0.topCandidates(1).first?.string}.joined(separator:" ")
    // A titlebar, app logo, blank WebView, or incidental system dialog is not an application launch.
    let content=["开发工作台","工作入口","AI 账号","开发团队","任务中心","新增","账号","工作台","设置","工具","账户","工作区"].filter{text.contains($0)}
    let branded=text.localizedCaseInsensitiveContains("DualAgent") || text.localizedCaseInsensitiveContains("DUALAGENT")
    print("brand=\(branded) distinct workspace markers=\(content.count) \(content.joined(separator: ","))")
    exit(branded && content.count >= 2 ? 0 : 3)
}
exit(64)
