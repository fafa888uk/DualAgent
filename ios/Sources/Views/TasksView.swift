import SwiftUI

struct TasksView: View {
    @EnvironmentObject var state: AppState
    @State private var filter = "全部"
    @State private var query = ""
    @State private var cancelling: BridgeJob?
    @State private var pending: Set<String> = []

    private let filters = ["全部", "等待", "执行中", "审核中", "阻塞", "已完成", "失败", "已中断"]
    private func label(_ raw: String) -> String {
        switch raw {
        case "queued", "pending", "waiting": return "等待"
        case "running": return "执行中"
        case "review", "waiting_approval", "in_review": return "审核中"
        case "blocked": return "阻塞"
        case "completed", "done", "succeeded": return "已完成"
        case "failed", "error": return "失败"
        case "interrupted", "cancelled", "canceled", "paused": return "已中断"
        default: return raw.isEmpty ? "未知" : raw
        }
    }
    private var filtered: [BridgeJob] {
        state.jobs.filter { job in
            (filter == "全部" || label(job.state) == filter) &&
            (query.isEmpty || [job.id, job.project, job.account, job.engine ?? ""].contains { $0.localizedCaseInsensitiveContains(query) })
        }
    }
    var body: some View {
        NavigationStack {
            List {
                Section {
                    ConnectionBanner()
                    Picker("任务状态", selection: $filter) { ForEach(filters, id: \.self) { Text($0) } }
                    if let error = state.lastError { Label(error, systemImage: "exclamationmark.triangle").foregroundStyle(.red).font(.footnote) }
                }
                if filtered.isEmpty {
                    ContentUnavailableView(state.connection == .unpaired ? "尚未连接设备" : "没有匹配的任务", systemImage: "checklist", description: Text("配对状态、搜索词和状态筛选都会影响这里的结果。"))
                }
                ForEach(filtered) { job in
                    VStack(alignment: .leading, spacing: 7) {
                        Text(label(job.state)).font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                        Text(job.project.isEmpty ? "未知项目" : job.project).font(.headline)
                        Text(job.id).font(.caption.monospaced()).textSelection(.enabled)
                        Text([job.account.isEmpty ? "未知账号" : job.account, job.engine ?? "未知引擎"].joined(separator: " · ")).font(.footnote)
                        HStack {
                            if job.state == "running" { Button("暂停") { run(job.id, "pause") } }
                            if ["paused", "interrupted"].contains(job.state) { Button("恢复") { run(job.id, "resume") } }
                            if ["queued","running"].contains(job.state) { Button("取消任务", role: .destructive) { cancelling = job } }
                            if pending.contains(job.id) { ProgressView() }
                        }.buttonStyle(.borderless).disabled(state.connection != .online || pending.contains(job.id))
                    }.padding(.vertical, 4)
                }
            }
            .scrollContentBackground(.hidden).modifier(WorkspaceCanvas())
            .navigationTitle("任务").searchable(text: $query, prompt: "项目、账号或任务 ID")
            .refreshable { await state.refresh() }
            .alert("取消这个任务？", isPresented: Binding(get: { cancelling != nil }, set: { if !$0 { cancelling = nil } }), presenting: cancelling) { job in
                Button("保留任务", role: .cancel) { cancelling = nil }
                Button("取消任务", role: .destructive) { run(job.id, "cancel"); cancelling = nil }
            } message: { Text($0.id) }
        }
    }
    private func run(_ id: String, _ action: String) {
        guard pending.insert(id).inserted else { return }
        Task { defer { pending.remove(id) }; await state.control(jobId: id, action: action) }
    }
}
