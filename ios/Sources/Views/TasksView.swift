import SwiftUI

/// Tasks: live Bridge jobs grouped by state, with real remote control
/// (pause / resume / cancel via the protocol control endpoint). Offline
/// state disables controls instead of pretending they worked.
struct TasksView: View {
    @EnvironmentObject var state: AppState
    @State private var filter: String = "全部"

    private let filters = ["全部", "执行中", "等待审批", "已完成", "异常"]

    private var filtered: [BridgeJob] {
        switch filter {
        case "执行中": return state.jobs.filter { $0.state == "running" }
        case "等待审批": return state.jobs.filter { $0.state == "review" || $0.state == "queued" }
        case "已完成": return state.jobs.filter { $0.state == "completed" || $0.state == "done" }
        case "异常": return state.jobs.filter { $0.state == "failed" || $0.state == "interrupted" }
        default: return state.jobs
        }
    }

    var body: some View {
        NavigationStack {
            VStack(alignment: .leading, spacing: 10) {
                ConnectionBanner()
                Picker("筛选", selection: $filter) {
                    ForEach(filters, id: \.self) { Text($0) }
                }
                .pickerStyle(.segmented)

                if let error = state.lastError, state.connection == .offline {
                    Text(error).font(.footnote).foregroundStyle(.red)
                }

                List(filtered) { job in
                    VStack(alignment: .leading, spacing: 6) {
                        HStack {
                            Text(job.id).font(.subheadline).bold().lineLimit(1)
                            Spacer()
                            Text(job.state)
                                .font(.caption).bold()
                                .foregroundStyle(color(for: job.state))
                        }
                        Text("账号 \(job.account) · 引擎 \(job.engine ?? "codex") · 项目 \(job.project)")
                            .font(.caption).foregroundStyle(.secondary)
                        HStack(spacing: 10) {
                            Button("暂停") { Task { await state.control(jobId: job.id, action: "pause") } }
                            Button("恢复") { Task { await state.control(jobId: job.id, action: "resume") } }
                            Button("取消", role: .destructive) { Task { await state.control(jobId: job.id, action: "cancel") } }
                        }
                        .font(.caption)
                        .disabled(state.connection != .online)
                    }
                    .padding(.vertical, 4)
                }
                .listStyle(.plain)
            }
            .padding(.horizontal)
            .navigationTitle("任务")
            .refreshable { await state.refresh() }
        }
    }

    private func color(for jobState: String) -> Color {
        switch jobState {
        case "running": return .green
        case "failed", "interrupted": return .red
        case "review", "queued": return .orange
        default: return .secondary
        }
    }
}
