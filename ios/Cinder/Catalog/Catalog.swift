import Foundation
import Observation

struct CatalogEntry: Decodable, Identifiable, Hashable, Sendable {
    var id: String
    var name: String
    var maker: String
    var repo: String
    var file: String
    var license: String
    var summary: String
    /// When set, the download must match it; otherwise Hugging Face's own hash is used.
    var sha256: String?
}

private struct CatalogFile: Decodable {
    var version: Int
    var models: [CatalogEntry]
}

/// The curated list shown first in Get Models. It ships in the app and is refreshed
/// from the repo on GitHub at launch (a plain GET; nothing about the user is sent).
@MainActor
@Observable
final class Catalog {
    private(set) var entries: [CatalogEntry] = []
    /// Size and hash for each entry, looked up on Hugging Face.
    private(set) var files: [String: HFFile] = [:]
    private(set) var unavailable: [String: String] = [:]
    private var refreshed = false

    static let remote = URL(string: "https://raw.githubusercontent.com/LucianoAdonis/ember/main/ios/Cinder/Resources/catalog.json")!

    init() {
        if let url = Bundle.main.url(forResource: "catalog", withExtension: "json"),
           let data = try? Data(contentsOf: url),
           let file = try? JSONDecoder().decode(CatalogFile.self, from: data) {
            entries = file.models
        }
    }

    func refresh() async {
        guard !refreshed, !AppSettings.offline else { return }
        refreshed = true
        if let (data, response) = try? await URLSession.shared.data(from: Self.remote),
           (response as? HTTPURLResponse)?.statusCode == 200,
           let file = try? JSONDecoder().decode(CatalogFile.self, from: data), !file.models.isEmpty {
            entries = file.models
        }
        await withTaskGroup(of: (String, Result<HFFile, Error>).self) { group in
            for entry in entries where files[entry.id] == nil {
                group.addTask {
                    do {
                        let all = try await HuggingFace.files(in: entry.repo)
                        guard var match = all.first(where: { $0.path == entry.file }) else {
                            return (entry.id, .failure(CatalogError.fileGone(entry.file)))
                        }
                        if let pinned = entry.sha256 { match.sha256 = pinned }
                        return (entry.id, .success(match))
                    } catch {
                        return (entry.id, .failure(error))
                    }
                }
            }
            for await (id, result) in group {
                switch result {
                case .success(let file): files[id] = file
                case .failure(let error): unavailable[id] = error.localizedDescription
                }
            }
        }
    }

    func retry() async {
        refreshed = false
        unavailable.removeAll()
        await refresh()
    }
}

enum CatalogError: LocalizedError {
    case fileGone(String)
    var errorDescription: String? {
        switch self {
        case .fileGone(let name): return "\(name) is no longer on Hugging Face."
        }
    }
}
