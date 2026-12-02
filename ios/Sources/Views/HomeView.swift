import SwiftUI

/// Home: agent/task status at a glance + quick command entry.
/// Publishing a global instruction requires a paired, online Bridge —
/// the button is disabled otherwise, with the reason shown.
struct HomeView: View {
    @EnvironmentObject var state: AppState
    @State private var instruction: String = ""
    @State private var sentNote: String?

    private var running: [BridgeJob] { state.jobs.filter { $0.state == "running" } }
    private var waiting: [BridgeJob] { state.jobs.filter { $0.state == "queued" || $0.state == "review" } }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    ConnectionBanner()

                    GlassCard {
                        VStack(alignment: .leading, spacing: 6) {
                            Text("任务概览").font(.headline)
                            HStack(spacing: 18) {
                                stat("执行中", running.count)
                                stat("等待/审核", waiting.count)
                                stat("全部", state.jobs.count)
                            }
                        }
                    }

                    GlassCard {
                        VStack(alignment: .leading, spacing: 8) {
                            Text("发布全局指令").font(.headline)
                            TextField("例如：检查紫序当前编译错误，交给 Codex 修复，Muse 审核", text: $instruction, axis: .vertical)
                                .lineLimit(2...4)
                                .textFieldStyle(.roundedBorder)
                            Button {
                                // A global instruction is delivered as a memory
                                // entry of kind "requirement" via the protocol
                                // memory channel of the paired project; the
                                // desktop scheduler picks it up from there.
                                let text = instruction
                                let project = state.projectId
                                Task {
                                    do {
                                        let entry = MemoryEntry(
                                            id: UUID().uuidString,
                                            projectId: project,
                                            kind: "requirement",
                                            title: String(text.prefix(60)),
                                            body: text,
                                            author: "ios-user"
                                        )
                                        _ = try await state.api.upsertMemory(entry: entry, baseVersion: 0)
                                        sentNote = "已发送到项目 \(project) 的共享记忆，桌面端调度器将读取并拆解。"
                                        instruction = ""
                                        await state.refresh()
                                    } catch {
                                        sentNote = "发送失败：\((error as? LocalizedError)?.errorDescription ?? error.localizedDescription)"
                                    }
                                }
                            } label: {
                                Text("发送给调度中心")
                                    .frame(maxWidth: .infinity)
                            }
                            .buttonStyle(.borderedProminent)
                            .disabled(state.connection != .online || instruction.isEmpty || state.projectId.isEmpty)
                            if state.connection != .online {
                                Text("Bridge 不在线，指令不会被伪造发送。")
                                    .font(.footnote).foregroundStyle(.secondary)
                            }
                            if let sentNote {
                                Text(sentNote).font(.footnote).foregroundStyle(.secondary)
                            }
                        }
                    }

                    if !running.isEmpty {
                        Text("正在执行").font(.headline)
                        ForEach(running) { job in
                            jobRow(job)
                        }
                    }
                }
                .padding()
            }
            .navigationTitle("首页")
            .toolbar {
                Button { Task { await state.refresh() } } label: {
                    Image(systemName: "arrow.clockwise")
                }
            }
            .refreshable { await state.refresh() }
        }
    }

    private func stat(_ label: String, _ value: Int) -> some View {
        VStack {
            Text("\(value)").font(.title3).bold()
            Text(label).font(.caption).foregroundStyle(.secondary)
        }
    }

    private func jobRow(_ job: BridgeJob) -> some View {
        GlassCard {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(job.id).font(.subheadline).lineLimit(1)
                    Text("\(job.engine ?? "codex") · \(job.state)")
                        .font(.caption).foregroundStyle(.secondary)
                }
                Spacer()
                ProgressView()
            }
        }
    }
}
