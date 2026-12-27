import Foundation

/// Settings that decide what the app may reach on the network. Cinder talks to
/// huggingface.co (and its download CDN) and to raw.githubusercontent.com for the
/// catalog, plus a server on the person's local network once they turn that on
/// (Remote/); Offline mode blocks all of it.
enum AppSettings {
    static let offlineKey = "offlineMode"
    static let computerKey = "computerEnabled"
    static let adultKey = "adultConfirmed"

    static var offline: Bool { UserDefaults.standard.bool(forKey: offlineKey) }
    static var computerEnabled: Bool { UserDefaults.standard.bool(forKey: computerKey) }
    static var adultConfirmed: Bool { UserDefaults.standard.bool(forKey: adultKey) }
}

enum NetworkError: LocalizedError {
    case offline
    case gated(String)
    case http(Int)

    var errorDescription: String? {
        switch self {
        case .offline: return "Offline mode is on. Turn it off in Get Models to download."
        case .gated(let repo): return "\(repo) asks you to accept its license on huggingface.co first, which Cinder can't do for you yet."
        case .http(let code): return "Hugging Face answered \(code)."
        }
    }
}

struct HFModel: Decodable, Identifiable, Hashable, Sendable {
    var id: String
    var downloads: Int?
    var likes: Int?
    var gated: Bool?

    enum CodingKeys: String, CodingKey { case id, downloads, likes, gated }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        downloads = try? c.decode(Int.self, forKey: .downloads)
        likes = try? c.decode(Int.self, forKey: .likes)
        // "gated" is false, "auto" or "manual".
        if let flag = try? c.decode(Bool.self, forKey: .gated) {
            gated = flag
        } else {
            gated = (try? c.decode(String.self, forKey: .gated)) != nil
        }
    }
}

/// One GGUF file in a Hugging Face repo.
struct HFFile: Identifiable, Hashable, Sendable, Codable {
    var repo: String
    var path: String
    var bytes: UInt64
    /// The LFS object id, which is the file's SHA-256.
    var sha256: String?

    var id: String { "\(repo)/\(path)" }
    var fileName: String { (path as NSString).lastPathComponent }
    var downloadURL: URL {
        URL(string: "https://huggingface.co/\(repo)/resolve/main/\(path.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? path)")!
    }
    /// "Q4_K_M" and friends, read from the file name.
    var quantization: String? {
        let name = fileName.uppercased()
        let known = ["IQ1_S", "IQ1_M", "IQ2_XXS", "IQ2_XS", "IQ2_S", "IQ2_M", "IQ3_XXS", "IQ3_XS", "IQ3_S", "IQ3_M",
                     "IQ4_XS", "IQ4_NL", "Q2_K_L", "Q2_K", "Q3_K_S", "Q3_K_M", "Q3_K_L", "Q3_K_XL", "Q4_0", "Q4_1",
                     "Q4_K_S", "Q4_K_M", "Q4_K_L", "Q5_0", "Q5_1", "Q5_K_S", "Q5_K_M", "Q5_K_L", "Q6_K_L", "Q6_K",
                     "Q8_0", "BF16", "F16", "F32"]
        return known.first { name.contains($0) }
    }
}

enum HuggingFace {
    static let api = URL(string: "https://huggingface.co/api/")!

    private static let session: URLSession = {
        let config = URLSessionConfiguration.default
        config.httpAdditionalHeaders = ["User-Agent": "Cinder-iOS"]
        config.timeoutIntervalForRequest = 30
        return URLSession(configuration: config)
    }()

    private static func get(_ url: URL, range: ClosedRange<Int>? = nil) async throws -> Data {
        guard !AppSettings.offline else { throw NetworkError.offline }
        var request = URLRequest(url: url)
        if let range { request.setValue("bytes=\(range.lowerBound)-\(range.upperBound)", forHTTPHeaderField: "Range") }
        let (data, response) = try await session.data(for: request)
        let code = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard (200..<300).contains(code) else { throw NetworkError.http(code) }
        return data
    }

    /// GGUF repos matching a search, most downloaded first.
    static func search(_ query: String) async throws -> [HFModel] {
        var components = URLComponents(url: api.appendingPathComponent("models"), resolvingAgainstBaseURL: false)!
        components.queryItems = [
            .init(name: "search", value: query),
            .init(name: "filter", value: "gguf"),
            .init(name: "sort", value: "downloads"),
            .init(name: "direction", value: "-1"),
            .init(name: "limit", value: "40"),
        ]
        return try JSONDecoder().decode([HFModel].self, from: try await get(components.url!))
    }

    /// The single-file GGUFs in a repo (split files and multimodal projectors left out).
    static func files(in repo: String) async throws -> [HFFile] {
        struct Entry: Decodable {
            struct LFS: Decodable { var oid: String?; var size: UInt64? }
            var type: String
            var path: String
            var size: UInt64?
            var lfs: LFS?
        }
        let url = api.appendingPathComponent("models/\(repo)/tree/main")
        var components = URLComponents(url: url, resolvingAgainstBaseURL: false)!
        components.queryItems = [.init(name: "recursive", value: "true")]
        let data: Data
        do {
            data = try await get(components.url!)
        } catch NetworkError.http(let code) where code == 401 || code == 403 {
            throw NetworkError.gated(repo)
        }
        return try JSONDecoder().decode([Entry].self, from: data)
            .filter { entry in
                let path = entry.path.lowercased()
                return entry.type == "file" && path.hasSuffix(".gguf")
                    && !path.contains("mmproj") && path.range(of: #"-\d{5}-of-\d{5}\.gguf$"#, options: .regularExpression) == nil
            }
            .map { HFFile(repo: repo, path: $0.path, bytes: $0.lfs?.size ?? $0.size ?? 0, sha256: $0.lfs?.oid) }
            .sorted { $0.bytes < $1.bytes }
    }

    /// Reads a remote file's GGUF header with range requests, growing until it parses.
    static func header(of file: HFFile) async throws -> GGUFInfo {
        var length = 2 << 20
        var data = Data()
        while true {
            if data.count < length {
                data.append(try await get(file.downloadURL, range: data.count...(length - 1)))
            }
            do {
                return try GGUFParser.parse(data)
            } catch GGUFError.needMoreData where length < 64 << 20 && data.count >= length {
                length *= 2
            }
        }
    }
}
