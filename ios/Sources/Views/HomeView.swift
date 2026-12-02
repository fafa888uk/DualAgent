import SwiftUI

/// Home: agent/task status at a glance + quick command entry.
/// Publishing a global instruction requires a paired, online Bridge —
/// the button is disabled otherwise, with the reason shown.
struct HomeView: View {
    @EnvironmentObject var state: AppState
    @State private var instruction: String = ""
    @State private var sending = false
    @State private var sentNote: String?

    private var running: [BridgeJob] { state.jobs.filter { $0.state == "running" } }
    private var waiting: [BridgeJob] { state.jobs.filter { $0.state == "queued" || $0.state == "review" } }

    var body: some View {
        NavigationStack {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 16) {
                    Text("DUALAGENT  /  WORKSPACE").font(.caption2.monospaced().weight(.semibold)).foregroundStyle(.secondary).accessibilityHidden(true)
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
                            Text("发送项目指令").font(.headline)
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
                                guard !sending else { return }; sending = true
                                Task {
                                    defer { sending = false }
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
                                        if instruction == text { instruction = "" }
                                        await state.refresh()
                                    } catch {
                                        sentNote = "发送失败：\((error as? LocalizedError)?.errorDescription ?? error.localizedDescription)"
                                    }
                                }
                            } label: {
                                Text(sending ? "正在发送…" : "发送给调度中心")
                                    .frame(maxWidth: .infinity)
                            }
                            .buttonStyle(.borderedProminent)
                            .disabled(sending || state.connection != .online || instruction.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || state.projectId.isEmpty)
                            if state.connection != .online {
                                Text("Bridge 不在线，指令不会被伪造发送。")
                                    .font(.footnote).foregroundStyle(.secondary)
                            }
                            if let sentNote {
                                Text(sentNote).font(.footnote).foregroundStyle(.secondary)
                            }
                        }
                    }

                    Text("项目消息").font(.headline)
                    let entries = state.memoryEntries.reversed().filter { !$0.deleted && ["requirement", "handover", "review", "note"].contains($0.kind) }
                    if entries.isEmpty {
                        ContentUnavailableView("暂无项目消息", systemImage: "bubble.left.and.bubble.right", description: Text("配对 Bridge 并绑定项目后，这里显示共享指令、交接与评审记录。"))
                    } else {
                        ForEach(entries) { entry in
                            VStack(alignment: .leading, spacing: 5) {
                                Text(entry.author.isEmpty ? "未知作者" : entry.author).font(.caption).foregroundStyle(.secondary)
                                Text(entry.title).font(.headline)
                                if entry.body != entry.title { Text(entry.body).font(.body).textSelection(.enabled) }
                            }.frame(maxWidth: .infinity, alignment: .leading)
                            Divider()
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
            .scrollDismissesKeyboard(.interactively)
            .modifier(WorkspaceCanvas())
            .navigationTitle("消息")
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
            Text(state.connection == .unknown || state.connection == .unpaired ? "—" : "\(value)").font(.title3).bold()
            Text(label).font(.caption).foregroundStyle(.secondary)
        }
    }

    private func jobRow(_ job: BridgeJob) -> some View {
        GlassCard {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(job.id).font(.subheadline).lineLimit(1)
                    Text("\(job.engine ?? "未知引擎") · \(job.state)")
                        .font(.caption).foregroundStyle(.secondary)
                }
                Spacer()
                ProgressView()
            }
        }
    }
}
