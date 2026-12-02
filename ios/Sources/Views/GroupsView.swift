import SwiftUI

/// Groups: project binding, participating agents (derived from live Bridge
/// jobs) and the shared project memory synced via the protocol delta feed.
struct GroupsView: View {
    @EnvironmentObject var state: AppState
    @State private var projectInput: String = ""

    private var agents: [String] {
        Array(Set(state.jobs.map { $0.account }.filter { !$0.isEmpty })).sorted()
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 14) {
                    ConnectionBanner()

                    GlassCard {
                        VStack(alignment: .leading, spacing: 8) {
                            Text("项目绑定").font(.headline)
                            Text("填写桌面端项目 id（在 Windows「协同平台 → 群组」创建时生成，如 proj-lilashift）。绑定后本机自动增量同步该项目的共享记忆。")
                                .font(.footnote).foregroundStyle(.secondary)
                            HStack {
                                TextField("proj-...", text: $projectInput)
                                    .textFieldStyle(.roundedBorder)
                                    .autocorrectionDisabled()
                                    .textInputAutocapitalization(.never)
                                Button("绑定") {
                                    state.projectId = projectInput.trimmingCharacters(in: .whitespaces)
                                    state.memoryWatermark = 0
                                    state.memoryEntries = []
                                    Task { await state.refresh() }
                                }
                                .buttonStyle(.borderedProminent)
                            }
                            if !state.projectId.isEmpty {
                                Text("当前项目：\(state.projectId)").font(.footnote)
                            }
                        }
                    }

                    GlassCard {
                        VStack(alignment: .leading, spacing: 6) {
                            Text("参与智能体").font(.headline)
                            if agents.isEmpty {
                                Text("暂无来自 Bridge 的智能体任务记录。").font(.footnote).foregroundStyle(.secondary)
                            } else {
                                ForEach(agents, id: \.self) { account in
                                    HStack {
                                        Image(systemName: "person.crop.circle")
                                        Text(account)
                                        Spacer()
                                        let active = state.jobs.filter { $0.account == account && $0.state == "running" }.count
                                        Text(active > 0 ? "运行记录 \(active)" : "暂无执行记录")
                                            .font(.caption)
                                            .foregroundStyle(active > 0 ? .green : .secondary)
                                    }
                                }
                            }
                        }
                    }

                    Text("共享项目记忆").font(.headline)
                    if state.memoryEntries.isEmpty {
                        Text("暂无记忆条目，或尚未绑定项目。").font(.footnote).foregroundStyle(.secondary)
                    } else {
                        ForEach(state.memoryEntries.reversed()) { entry in
                            GlassCard {
                                VStack(alignment: .leading, spacing: 4) {
                                    HStack {
                                        Text(entry.kind).font(.caption).bold()
                                            .foregroundStyle(.indigo)
                                        Spacer()
                                        Text("seq \(entry.seq) · v\(entry.version)")
                                            .font(.caption2).foregroundStyle(.secondary)
                                    }
                                    Text(entry.title).font(.subheadline).bold()
                                    Text(entry.body).font(.footnote).lineLimit(6)
                                    Text("by \(entry.author)").font(.caption2).foregroundStyle(.secondary)
                                }
                            }
                        }
                    }
                }
                .padding()
            }
            .scrollDismissesKeyboard(.interactively)
            .modifier(WorkspaceCanvas())
            .navigationTitle("团队")
            .refreshable { await state.refresh() }
            .onAppear { projectInput = state.projectId }
        }
    }
}
