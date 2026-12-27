import Foundation

/// The programs people run models with on a computer, and the port each one uses.
enum ComputerServer: String, CaseIterable, Identifiable, Sendable {
    case lmStudio, ollama, llamaCpp, other

    var id: String { rawValue }
    var title: String {
        switch self {
        case .lmStudio: return "LM Studio"
        case .ollama: return "Ollama"
        case .llamaCpp: return "llama.cpp server"
        case .other: return "Other"
        }
    }
    var defaultPort: Int? {
        switch self {
        case .lmStudio: return 1234
        case .ollama: return 11434
        case .llamaCpp: return 8080
        case .other: return nil
        }
    }
}

enum RemoteError: LocalizedError, Equatable {
    case badAddress
    case missingPort
    case notLocal(String)
    case turnedOff
    case offline
    /// Offline mode was turned on, or the computer connection off, during a request.
    case interrupted
    case keyForAnotherServer
    case keyRefused
    case redirected
    case http(Int, String)
    case server(String)
    case badAnswer
    case droppedReply
    case onlyReasoning

    var errorDescription: String? {
        switch self {
        case .badAddress: return "That address doesn't look right. Use something like 192.168.1.20:1234 or my-mac.local:1234."
        case .missingPort: return "Add the server's port to the address, for example 192.168.1.20:8000."
        case .notLocal(let host): return "\(host) is not on your local network. Use the computer's local IPv4 address (192.168…, 10… or 172.16–31…) or its .local name."
        case .turnedOff: return "The connection to your computer is turned off. Turn it on in Models > On your computer."
        case .offline: return "Offline mode is on. Turn it off in Get Models to use your computer's models."
        case .interrupted: return "Stopped, because Offline mode was turned on or the connection to your computer was turned off."
        case .keyForAnotherServer: return "The saved API key belongs to another address. Type the key for this one."
        case .keyRefused: return "The server refused the API key. Check it in Models > On your computer."
        case .redirected: return "The server at that address points to another one, and Cinder doesn't follow it. Enter the model server's own address."
        case .http(let code, let detail): return detail.isEmpty ? "Your computer's server answered \(code)." : "Your computer's server answered \(code): \(detail)"
        case .server(let detail): return "Your computer's server reported an error: \(detail)"
        case .badAnswer: return "Something answered at that address, but not like a model server. Check the address and port."
        case .droppedReply: return "The connection to your computer closed before the reply ended."
        case .onlyReasoning: return "The model used the whole reply for thinking. Raise Max reply in the chat settings and regenerate."
        }
    }
}

/// Where the server is. Only addresses that look local are accepted. A single-word name
/// ("nas") is one of them, but the network's DNS decides where it leads: a search domain
/// or a dotless domain can take it outside. An IP address or a .local name is the safer choice.
enum RemoteAddress {
    /// Turns what a person types ("192.168.1.20", "my-mac.local:1234", "http://…/v1")
    /// into the server's base URL, always ending in /v1.
    static func baseURL(from text: String, server: ComputerServer) throws -> URL {
        let typed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !typed.isEmpty else { throw RemoteError.badAddress }
        guard let parts = URLComponents(string: typed.contains("://") ? typed : "http://" + typed),
              let scheme = parts.scheme?.lowercased(), scheme == "http" || scheme == "https",
              parts.user == nil, parts.password == nil,
              let host = parts.host?.lowercased(), !host.isEmpty,
              !hasUnreadPort(typed, parts)
        else { throw RemoteError.badAddress }
        // Other characters, escaped or not, can turn into dots later ("evil%E3%80%82com").
        guard host.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || "-._".contains($0)) }) else {
            throw RemoteError.badAddress
        }
        guard isLocal(host) else { throw RemoteError.notLocal(host) }

        var url = URLComponents()
        url.scheme = scheme
        url.host = host
        if let port = parts.port {
            guard (1...65535).contains(port) else { throw RemoteError.badAddress }
            url.port = port
        } else if scheme == "http" {
            guard let port = server.defaultPort else { throw RemoteError.missingPort }
            url.port = port
        }
        var path = parts.path
        while path.hasSuffix("/") { path.removeLast() }
        url.path = path.hasSuffix("/v1") ? path : path + "/v1"
        guard let result = url.url, let finalHost = result.host() else { throw RemoteError.badAddress }
        // What the request will really use, in case building the URL changed it.
        guard isLocal(finalHost.lowercased()) else { throw RemoteError.notLocal(finalHost) }
        return result
    }

    /// A port too long to be a number is dropped without a word; the default must not replace it.
    private static func hasUnreadPort(_ typed: String, _ parts: URLComponents) -> Bool {
        guard parts.port == nil else { return false }
        let rest = typed.range(of: "://").map { typed[$0.upperBound...] } ?? typed[...]
        let authority = rest.prefix { !"/?#".contains($0) }
        guard let colon = authority.lastIndex(of: ":") else { return false }
        return authority.index(after: colon) != authority.endIndex
    }

    /// Scheme, host and port: what an API key is tied to. This names an address, not a
    /// machine; another computer can hold the same address later or on another network.
    static func origin(of url: URL) -> String {
        let scheme = (url.scheme ?? "").lowercased()
        let port = url.port ?? (scheme == "https" ? 443 : 80)
        return "\(scheme)://\((url.host() ?? "").lowercased()):\(port)"
    }

    /// Private IPv4 ranges, .local names and single-label names. Info.plist's ATS
    /// exceptions (project.yml) list the same ranges.
    static func isLocal(_ host: String) -> Bool {
        if host.hasSuffix(".local") { return host.count > ".local".count }
        if host.contains(":") { return false } // IPv6
        let labels = host.split(separator: ".", omittingEmptySubsequences: false)
        // A leading digit would let numeric spellings of any address through (0x08080808).
        if labels.count == 1 { return host.first?.isLetter == true }
        guard labels.count == 4 else { return false }
        let octets = labels.compactMap { label -> Int? in
            // "010" is octal to some parsers; accept plain decimal only.
            guard label.allSatisfy({ $0.isASCII && $0.isNumber }), let n = Int(label),
                  n <= 255, String(n) == label else { return nil }
            return n
        }
        guard octets.count == 4 else { return false }
        switch (octets[0], octets[1]) {
        case (10, _), (192, 168), (169, 254): return true
        case (172, 16...31): return true
        default: return false
        }
    }
}

struct RemoteTurn: Equatable, Sendable {
    var role: String
    var content: String
}

/// The OpenAI chat API as LM Studio, Ollama and llama.cpp's server speak it.
enum RemoteProtocol {
    struct Options: Sendable {
        var temperature: Double
        var minP: Double
        var repeatPenalty: Double
        var maxTokens: Int
    }

    /// Drops empty turns and joins neighbours with the same role: strict chat templates
    /// (Mistral, Gemma) refuse two user turns in a row, which a failed reply leaves behind.
    static func normalize(_ turns: [RemoteTurn]) -> [RemoteTurn] {
        var result: [RemoteTurn] = []
        for turn in turns where !turn.content.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            if let last = result.last, last.role == turn.role {
                result[result.count - 1].content += "\n\n" + turn.content
            } else {
                result.append(turn)
            }
        }
        return result
    }

    static func chatBody(model: String, turns: [RemoteTurn], options: Options) throws -> Data {
        let body: [String: Any] = [
            "model": model,
            "messages": normalize(turns).map { ["role": $0.role, "content": $0.content] },
            "stream": true,
            "stream_options": ["include_usage": true],
            "temperature": options.temperature,
            "min_p": options.minP,
            // llama.cpp and LM Studio read the first name, MLX the second.
            "repeat_penalty": options.repeatPenalty,
            "repetition_penalty": options.repeatPenalty,
            "max_tokens": options.maxTokens,
        ]
        return try JSONSerialization.data(withJSONObject: body)
    }

    /// Model ids from GET /v1/models, without the embedding models that can't chat.
    static func modelIDs(from data: Data) throws -> [String] {
        guard let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { throw RemoteError.badAnswer }
        if let detail = errorDetail(root) { throw RemoteError.server(detail) }
        // Ollama answers "data": null when it has no models.
        if root["data"] is NSNull { return [] }
        guard let list = root["data"] as? [[String: Any]] else { throw RemoteError.badAnswer }
        return list.compactMap { $0["id"] as? String }
            .filter { !$0.lowercased().contains("embed") }
            .sorted { $0.localizedStandardCompare($1) == .orderedAscending }
    }

    /// Ollama lists models that run on its own cloud next to the local ones.
    static func runsInCloud(_ model: String) -> Bool {
        let name = model.lowercased()
        return name.hasSuffix("-cloud") || name.hasSuffix(":cloud")
    }

    /// `{"error": "…"}` or `{"error": {"message": "…"}}`.
    static func errorDetail(_ object: [String: Any]) -> String? {
        if let text = object["error"] as? String { return text }
        if let error = object["error"] as? [String: Any] { return error["message"] as? String ?? "unknown" }
        return nil
    }

    static func failure(status: Int, body: Data) -> RemoteError {
        if (300..<400).contains(status) { return .redirected }
        if status == 401 || status == 403 { return .keyRefused }
        let object = (try? JSONSerialization.jsonObject(with: body)) as? [String: Any]
        return .http(status, String((object.flatMap(errorDetail) ?? "").prefix(300)))
    }
}

/// Reads a streamed reply line by line.
struct ReplyStream {
    enum Event: Equatable {
        case none
        case text(String)
        case reasoning
        case done
    }

    private(set) var promptTokens: Int?
    private(set) var completionTokens: Int?
    private(set) var finishReason: String?
    private(set) var sawDone = false
    private(set) var pieces = 0
    private(set) var hasText = false

    var ended: Bool { sawDone || finishReason != nil }

    mutating func read(_ line: Data) throws -> Event {
        guard line.starts(with: Data("data:".utf8)) else { return .none }
        let payload = String(decoding: line.dropFirst(5), as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
        if payload == "[DONE]" { sawDone = true; return .done }
        guard let object = try? JSONSerialization.jsonObject(with: Data(payload.utf8)) as? [String: Any] else { return .none }
        if let detail = RemoteProtocol.errorDetail(object) { throw RemoteError.server(detail) }
        if let usage = object["usage"] as? [String: Any] {
            promptTokens = usage["prompt_tokens"] as? Int ?? promptTokens
            completionTokens = usage["completion_tokens"] as? Int ?? completionTokens
        }
        guard let choice = (object["choices"] as? [[String: Any]])?.first else { return .none }
        if let reason = choice["finish_reason"] as? String { finishReason = reason }
        guard let delta = choice["delta"] as? [String: Any] else { return .none }
        if let text = delta["content"] as? String, !text.isEmpty {
            pieces += 1
            hasText = true
            return .text(text)
        }
        for key in ["reasoning_content", "reasoning"] {
            if let text = delta[key] as? String, !text.isEmpty {
                pieces += 1
                return .reasoning
            }
        }
        return .none
    }
}
