import SwiftUI

/// Projects: development progress from the protocol — jobs grouped by
/// project plus build/test outcomes recorded in shared memory. Release and
/// PR details live on GitHub; entries of kind build_result / test_result /
/// branch_pr in project memory are the on-device source of truth here.
struct ProjectsView: View {
    @EnvironmentObject var state: AppState

    private var grouped: [String: [BridgeJob]] {
        Dictionary(grouping: state.jobs.filter { !$0.project.isEmpty }, by: \.project)
    }

    private var outcomes: [MemoryEntry] {
        state.memoryEntries.filter {
            ["build_result", "test_result", "branch_pr", "version"].contains($0.kind)
        }
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 14) {
                    ConnectionBanner()
                    GlassCard { RepositoryActivity() }

                    let jobsByProject = grouped
                    let projects = jobsByProject.keys.sorted()
                    if projects.isEmpty && state.projectId.isEmpty {
                        Text("暂无项目数据。先在「团队」页绑定项目，或等待 Bridge 任务产生记录。")
                            .font(.footnote).foregroundStyle(.secondary)
                    }

                    ForEach(projects, id: \.self) { project in
                        GlassCard {
                            VStack(alignment: .leading, spacing: 6) {
                                Text(project).font(.headline)
                                let jobs = jobsByProject[project] ?? []
                                Text("任务 \(jobs.count) · 执行中 \(jobs.filter { $0.state == "running" }.count) · 失败 \(jobs.filter { $0.state == "failed" }.count)")
                                    .font(.footnote).foregroundStyle(.secondary)
                                Text("构建由桌面端按额度台账调度（GitHub Actions 免费 Runner 优先），手机端可查看结果与日志摘要。")
                                    .font(.caption).foregroundStyle(.secondary)
                            }
                        }
                    }

                    if !outcomes.isEmpty {
                        Text("构建 / 测试 / 版本动态").font(.headline)
                        ForEach(outcomes.reversed()) { entry in
                            GlassCard {
                                VStack(alignment: .leading, spacing: 4) {
                                    Text(entry.kind).font(.caption).bold().foregroundStyle(.indigo)
                                    Text(entry.title).font(.subheadline).bold()
                                    Text(entry.body).font(.footnote).lineLimit(8)
                                }
                            }
                        }
                    }
                }
                .padding()
            }
            .modifier(WorkspaceCanvas())
            .navigationTitle("项目")
            .refreshable { await state.refresh() }
        }
    }
}
