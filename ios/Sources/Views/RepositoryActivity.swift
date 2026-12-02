import SwiftUI
import Foundation

/// Explicit public GitHub lookup, independent of Bridge pairing credentials.
/// Never use BridgeAPI.session or forward its device authorization here.
private final class PublicOnly: NSObject, URLSessionTaskDelegate {
    func urlSession(_ session: URLSession, task: URLSessionTask,
                    willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
                    completionHandler: @escaping (URLRequest?) -> Void) { completionHandler(nil) }
}
struct RepositoryActivity: View {
    struct Item: Identifiable { let id = UUID(); let title: String; let detail: String }
    @State private var slug = ""
    @State private var rows: [Item] = []
    @State private var used = ""
    @State private var error: String?
    @State private var request: Task<Void,Never>?
    @State private var generation = 0
    private var valid: Bool {
        let parts = slug.split(separator: "/", omittingEmptySubsequences: false)
        return parts.count == 2 && parts[1] != "." && parts[1] != ".." &&
        slug.range(of: #"^[A-Za-z0-9-]{1,39}/[A-Za-z0-9_.-]{1,100}$"#, options: .regularExpression) != nil
    }
    var body: some View {
        DisclosureGroup {
            VStack(alignment: .leading, spacing: 8) {
                Text("只在点击读取时访问 GitHub 公开 API；不发送 Bridge 令牌，不更改项目绑定。").font(.footnote).foregroundStyle(.secondary)
                TextField("owner/repo", text: $slug).textInputAutocapitalization(.never).autocorrectionDisabled().textFieldStyle(.roundedBorder)
                if request != nil { HStack { ProgressView(); Button("取消读取") { cancel() } } }
                else { Button("读取 GitHub") { start() }.disabled(!valid) }
                if let error { Text(error).font(.footnote).foregroundStyle(.red) }
                if !used.isEmpty { Text("来源：github.com/\(used)").font(.caption).foregroundStyle(.secondary) }
                ForEach(rows) { item in
                    VStack(alignment: .leading, spacing: 3) {
                        Text(item.title).font(.subheadline.weight(.semibold))
                        Text(item.detail).font(.footnote).textSelection(.enabled)
                    }
                }
            }.padding(.top,8)
        } label: { Label("GitHub 仓库动态", systemImage: "point.3.connected.trianglepath.dotted") }
        .onDisappear { cancel() }
    }
    private func cancel() { generation += 1; request?.cancel(); request = nil }
    private func start() {
        guard valid, request == nil else { return }
        let repo = slug; generation += 1; let ticket = generation
        rows = []; error = nil; used = repo
        request = Task { @MainActor in
            defer { if ticket == generation { request = nil } }
            let cfg = URLSessionConfiguration.ephemeral
            cfg.httpShouldSetCookies = false; cfg.httpCookieStorage = nil; cfg.urlCredentialStorage = nil
            cfg.timeoutIntervalForRequest = 10; cfg.timeoutIntervalForResource = 15
            let session = URLSession(configuration: cfg, delegate: PublicOnly(), delegateQueue: nil)
            defer { session.invalidateAndCancel() }
            for (name, endpoint) in [("默认分支",""),("最近 PR","/pulls?state=all&per_page=5"),("最近公开条目中的 Issue","/issues?state=all&per_page=15"),("最近构建","/actions/runs?per_page=5"),("发布与安装包","/releases?per_page=3")] {
                guard ticket == generation, !Task.isCancelled, let url = URL(string:"https://api.github.com/repos/\(repo)\(endpoint)") else { return }
                do {
                    var req = URLRequest(url: url); req.setValue("DualAgent-Workspace",forHTTPHeaderField:"User-Agent")
                    let (stream, response) = try await session.bytes(for:req)
                    guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode) else {
                        throw NSError(domain:"GitHub",code:(response as? HTTPURLResponse)?.statusCode ?? -1, userInfo:[NSLocalizedDescriptionKey:"GitHub HTTP \((response as? HTTPURLResponse)?.statusCode ?? -1)，请检查仓库可见性或匿名读取额度。"])
                    }
                    var data = Data()
                    for try await byte in stream { if data.count >= 1_048_576 { throw URLError(.dataLengthExceedsMaximum) }; data.append(byte) }
                    let value = try JSONSerialization.jsonObject(with:data)
                    let object = value as? [String:Any]
                    var items = value as? [[String:Any]] ?? object?["workflow_runs"] as? [[String:Any]] ?? []
                    if name.contains("Issue") { items = items.filter { $0["pull_request"] == nil } }
                    let text: String
                    if endpoint.isEmpty { text = object?["default_branch"] as? String ?? "未知" }
                    else {
                        let lines = items.prefix(5).map { item -> String in
                            let title = item["title"] as? String ?? item["display_title"] as? String ?? item["tag_name"] as? String ?? "未知标题"
                            let state = item["conclusion"] as? String ?? item["state"] as? String ?? item["status"] as? String
                            let assets = (item["assets"] as? [[String:Any]] ?? []).prefix(12).compactMap { $0["name"] as? String }
                            return ([title]+[state].compactMap{$0}+assets).joined(separator:" · ")
                        }
                        text = lines.isEmpty ? "本次返回中没有记录。" : lines.joined(separator:"\n")
                    }
                    guard ticket == generation else { return }; rows.append(Item(title:name,detail:text))
                } catch {
                    guard ticket == generation, !Task.isCancelled else { return }
                    self.error = "\(name)读取失败：\(error.localizedDescription)；未取得的状态为未知。"; return
                }
            }
        }
    }
}
