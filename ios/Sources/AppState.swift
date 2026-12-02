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

    func refresh() async {
        guard api.isPaired else { connection = .unpaired; return }
        do {
            jobs = try await api.jobs()
            connection = .online
            lastError = nil
            if !projectId.isEmpty {
                let delta = try await api.memoryDelta(projectId: projectId, since: memoryWatermark)
                for entry in delta.entries {
                    if let idx = memoryEntries.firstIndex(where: { $0.id == entry.id }) {
                        memoryEntries[idx] = entry
                    } else {
                        memoryEntries.append(entry)
                    }
                    memoryWatermark = max(memoryWatermark, entry.seq)
                }
                memoryEntries.sort { $0.seq < $1.seq }
            }
        } catch {
            connection = .offline
            lastError = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
        }
    }

    func control(jobId: String, action: String) async {
        do {
            _ = try await api.controlTask(id: jobId, action: action)
            await refresh()
        } catch {
            lastError = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
        }
    }
}
