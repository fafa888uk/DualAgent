import Foundation
import LocalAuthentication

/// Shared app state. Data comes only from the paired Bridge; when the
/// Bridge is unreachable the UI shows an explicit offline state and never
/// presents stale data as live.
@MainActor
final class AppState: ObservableObject {
    let api = BridgeAPI()

    @Published var jobs: [BridgeJob] = []
    @Published var memoryEntries: [MemoryEntry] = []
    @Published var connection: ConnectionState = .unknown
    @Published var lastError: String?
    @Published var projectId: String = UserDefaults.standard.string(forKey: "projectId") ?? "" {
        didSet { UserDefaults.standard.set(projectId, forKey: "projectId") }
    }
    @Published var memoryWatermark: UInt64 = 0
    @Published var requireBiometrics: Bool = UserDefaults.standard.bool(forKey: "requireBiometrics") {
        didSet { UserDefaults.standard.set(requireBiometrics, forKey: "requireBiometrics") }
    }
    @Published var unlocked: Bool = false

    enum ConnectionState {
        case unknown, online, offline, unpaired
    }

    var isPaired: Bool { api.isPaired }

    func unlockIfNeeded() async {
        guard requireBiometrics, api.isPaired else { unlocked = true; return }
        let context = LAContext()
        var error: NSError?
        guard context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: &error) else {
            // No biometrics available: fall back to device passcode policy.
            do {
                unlocked = try await context.evaluatePolicy(.deviceOwnerAuthentication,
                                                             localizedReason: "解锁 DualAgent")
            } catch { unlocked = false }
            return
        }
        do {
            unlocked = try await context.evaluatePolicy(.deviceOwnerAuthenticationWithBiometrics,
                                                         localizedReason: "解锁 DualAgent")
        } catch {
            unlocked = false
            lastError = "Face ID 解锁失败：\(error.localizedDescription)"
        }
    }

    private var generation = 0
    private var pendingRefresh: Task<Void, Never>?
    private var pendingProject: String?

    func resetConnectionData() {
        generation += 1; pendingRefresh?.cancel(); pendingRefresh = nil; pendingProject = nil
        jobs = []; memoryEntries = []; memoryWatermark = 0; lastError = nil
        connection = api.isPaired ? .unknown : .unpaired
    }

    func refresh() async {
        guard api.isPaired else { resetConnectionData(); return }
        let project = projectId
        if let pendingRefresh, pendingProject == project { await pendingRefresh.value; return }
        generation += 1
        let ticket = generation
        pendingRefresh?.cancel()
        pendingProject = project
        let task = Task { @MainActor in
            defer { if generation == ticket { pendingRefresh = nil; pendingProject = nil } }
            do {
                let fresh = try await api.jobs()
                guard ticket == generation, api.isPaired, project == projectId else { return }
                if fresh != jobs { jobs = fresh }
                connection = .online; lastError = nil
                guard !project.isEmpty else { return }
                let delta = try await api.memoryDelta(projectId: project, since: memoryWatermark)
                guard ticket == generation, api.isPaired, project == projectId, delta.projectId == project else { return }
                let entries = delta.entries.filter { $0.projectId == project }
                guard !entries.isEmpty else { return }
                var indexed = Dictionary(memoryEntries.map { ($0.id,$0) }, uniquingKeysWith: { _, newer in newer })
                var watermark = memoryWatermark
                for entry in entries {
                    if entry.deleted { indexed.removeValue(forKey: entry.id) } else { indexed[entry.id] = entry }
                    watermark = max(watermark, entry.seq)
                }
                memoryEntries = indexed.values.sorted { $0.seq < $1.seq }; memoryWatermark = watermark
            } catch {
                guard ticket == generation, !Task.isCancelled else { return }
                connection = .offline
                lastError = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
            }
        }
        pendingRefresh = task
        await task.value
    }

    func control(jobId: String, action: String) async {
        do {
            _ = try await api.controlTask(id: jobId, action: action)
            // A pre-action read may have already returned an old task snapshot.
            generation += 1; pendingRefresh?.cancel(); pendingRefresh = nil; pendingProject = nil
            await refresh()
        } catch {
            lastError = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
        }
    }
}
