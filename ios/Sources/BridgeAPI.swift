import Foundation

enum BridgeError: LocalizedError {
    case notPaired
    case http(Int, String)
    case offline(String)

    var errorDescription: String? {
        switch self {
        case .notPaired: return "尚未配对：请先在「我的」页扫码配对 Windows 端"
        case .http(let code, let body): return "Bridge 返回 \(code)：\(body)"
        case .offline(let why): return "连接失败：\(why)"
        }
    }
}

/// Client for the Bridge unified protocol v1 (docs/protocol/README.md).
/// The Bridge uses a self-signed certificate; the session accepts it only
/// for the paired base URL host — pairing itself is the trust bootstrap,
/// exactly like the desktop client. No account credentials are ever sent.
final class BridgeAPI: NSObject, URLSessionDelegate {
    static let tokenKey = "deviceToken"
    static let baseURLKey = "baseURL"

    private(set) var session: URLSession!
    /// Host currently being paired (baseURL is not stored until the token
    /// exchange succeeds, so the TLS delegate needs this transient value).
    private var pairingHost: String?

    override init() {
        super.init()
        let config = URLSessionConfiguration.default
        config.timeoutIntervalForRequest = 15
        session = URLSession(configuration: config, delegate: self, delegateQueue: nil)
    }

    var baseURL: String? {
        get { KeychainStore.read(Self.baseURLKey) }
        set {
            if let value = newValue { KeychainStore.save(value, for: Self.baseURLKey) }
            else { KeychainStore.remove(Self.baseURLKey) }
        }
    }

    var deviceToken: String? {
        get { KeychainStore.read(Self.tokenKey) }
        set {
            if let value = newValue { KeychainStore.save(value, for: Self.tokenKey) }
            else { KeychainStore.remove(Self.tokenKey) }
        }
    }

    var isPaired: Bool { baseURL != nil && deviceToken != nil }

    // Trust the paired Bridge's self-signed cert for its host only.
    func urlSession(_ session: URLSession, didReceive challenge: URLAuthenticationChallenge,
                    completionHandler: @escaping (URLSession.AuthChallengeDisposition, URLCredential?) -> Void) {
        let trustedHost = baseURL.flatMap { URL(string: $0)?.host } ?? pairingHost
        guard challenge.protectionSpace.authenticationMethod == NSURLAuthenticationMethodServerTrust,
              let trust = challenge.protectionSpace.serverTrust,
              let pairedHost = trustedHost,
              challenge.protectionSpace.host == pairedHost else {
            completionHandler(.performDefaultHandling, nil)
            return
        }
        completionHandler(.useCredential, URLCredential(trust: trust))
    }

    private func request<T: Decodable>(_ method: String, _ path: String,
                                       body: Encodable? = nil) async throws -> T {
        guard let base = baseURL, let token = deviceToken, let url = URL(string: base + path) else {
            throw BridgeError.notPaired
        }
        var req = URLRequest(url: url)
        req.httpMethod = method
        req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        if let body {
            req.httpBody = try JSONEncoder().encode(AnyEncodable(body))
            req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        let data: Data
        let response: URLResponse
        do {
            (data, response) = try await session.data(for: req)
        } catch {
            throw BridgeError.offline(error.localizedDescription)
        }
        guard let http = response as? HTTPURLResponse else { throw BridgeError.offline("无响应") }
        guard (200..<300).contains(http.statusCode) else {
            throw BridgeError.http(http.statusCode, String(data: data, encoding: .utf8) ?? "")
        }
        return try JSONDecoder().decode(T.self, from: data)
    }

    /// Exchange a one-time pairing secret for a long-lived device token.
    func pair(payload: PairingPayload) async throws {
        guard let url = URL(string: payload.baseURL + "/v1/pair") else {
            throw BridgeError.offline("配对地址无效")
        }
        var req = URLRequest(url: url)
        req.httpMethod = "POST"
        req.setValue("Bearer \(payload.secret)", forHTTPHeaderField: "Authorization")
        pairingHost = url.host
        defer { pairingHost = nil }
        let (data, response) = try await session.data(for: req)
        guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode) else {
            throw BridgeError.http((response as? HTTPURLResponse)?.statusCode ?? -1,
                                   String(data: data, encoding: .utf8) ?? "")
        }
        let decoded = try JSONDecoder().decode(PairingExchangeResponse.self, from: data)
        guard let token = decoded.resolvedToken else {
            throw BridgeError.offline("配对响应缺少设备令牌")
        }
        baseURL = payload.baseURL
        deviceToken = token
    }

    func unpair() {
        baseURL = nil
        deviceToken = nil
    }

    // MARK: Protocol endpoints

    func jobs() async throws -> [BridgeJob] {
        try await request("GET", "/v1/jobs")
    }

    func memoryDelta(projectId: String, since: UInt64) async throws -> MemoryDelta {
        try await request("GET", "/v1/protocol/memory?projectId=\(projectId)&since=\(since)")
    }

    func upsertMemory(entry: MemoryEntry, baseVersion: UInt64) async throws -> MemoryEntry {
        struct Body: Encodable {
            var entry: MemoryEntry
            var baseVersion: UInt64
        }
        return try await request("POST", "/v1/protocol/memory",
                                 body: Body(entry: entry, baseVersion: baseVersion))
    }

    func submitHandover(_ report: HandoverReport) async throws -> HandoverReport {
        try await request("POST", "/v1/protocol/handover", body: report)
    }

    func task(id: String) async throws -> ProtocolTaskResponse {
        try await request("GET", "/v1/protocol/tasks/\(id)")
    }

    func controlTask(id: String, action: String) async throws -> ControlResponse {
        struct Body: Encodable { var action: String }
        return try await request("POST", "/v1/protocol/tasks/\(id)/control", body: Body(action: action))
    }
}

private struct AnyEncodable: Encodable {
    private let encodeImpl: (Encoder) throws -> Void
    init(_ wrapped: Encodable) {
        encodeImpl = { try wrapped.encode(to: $0) }
    }
    func encode(to encoder: Encoder) throws { try encodeImpl(encoder) }
}
