import Foundation

// Protocol v1 models — field-for-field aligned with docs/protocol/*.schema.json
// (which mirror the desktop Rust serde camelCase structs).

struct AgentProfile: Codable, Identifiable, Equatable {
    var accountId: String
    var provider: String
    var capabilities: [String] = []
    var id: String { accountId }
}

struct BridgeJob: Codable, Identifiable, Equatable {
    var id: String
    var account: String = ""
    var project: String = ""
    var engine: String? = nil
    var state: String
    var ownerDevice: String? = nil
}

struct MemoryEntry: Codable, Identifiable, Equatable {
    var id: String
    var projectId: String
    var kind: String
    var title: String
    var body: String
    var tags: [String] = []
    var author: String
    var sourceTaskId: String? = nil
    var seq: UInt64 = 0
    var version: UInt64 = 0
    var updatedAtMs: UInt64 = 0
    var deleted: Bool = false
}

struct MemoryDelta: Codable {
    var projectId: String
    var entries: [MemoryEntry]
}

struct HandoverReport: Codable, Identifiable {
    var id: String
    var projectId: String
    var taskId: String
    var author: String
    var changedFiles: [String] = []
    var commits: [String] = []
    var pullRequests: [String] = []
    var testResults: [String] = []
    var pendingReviews: [String] = []
    var nextOwner: String
    var notes: String = ""
    var createdAtMs: UInt64 = 0
}

struct ProtocolTaskResponse: Codable {
    var task: BridgeJob
    var control: String
}

struct ControlResponse: Codable {
    var task: String
    var control: String
}

/// One-time pairing payload encoded in the QR code shown by the Windows app.
/// The real format produced by the Bridge `device-add` command is a URL:
///   dualagent://bridge?url=<https origin>#<one-time token>
/// A JSON object {"baseURL": ..., "secret": ...} is also accepted for
/// manual paste. `secret` is exchanged once at POST /v1/pair.
struct PairingPayload: Codable {
    var baseURL: String
    var secret: String
    var label: String?

    static func parse(_ raw: String) -> PairingPayload? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.hasPrefix("dualagent://") {
            guard let components = URLComponents(string: trimmed),
                  let base = components.queryItems?.first(where: { $0.name == "url" })?.value,
                  let token = components.fragment, !token.isEmpty else { return nil }
            return PairingPayload(baseURL: base, secret: token, label: nil)
        }
        guard let data = trimmed.data(using: .utf8) else { return nil }
        return try? JSONDecoder().decode(PairingPayload.self, from: data)
    }
}

struct PairingExchangeResponse: Codable {
    var token: String?
    var deviceToken: String?
    var deviceId: String?

    var resolvedToken: String? { token ?? deviceToken }
}
