import Foundation
import Observation

struct ModelFile: Identifiable, Hashable, Sendable {
    var url: URL
    var bytes: UInt64
    var id: URL { url }
    var name: String { url.deletingPathExtension().lastPathComponent }
}

/// GGUF files live in the app's Documents folder, so they also show up in the Files app
/// ("On My iPhone > Cinder") and in Finder's device view for drag-and-drop from a Mac.
@MainActor
@Observable
final class ModelStore {
    private(set) var models: [ModelFile] = []
    private(set) var importing: String?
    var lastError: String?

    let folder: URL = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]

    init() {
        refresh()
    }

    func refresh() {
        let keys: [URLResourceKey] = [.fileSizeKey, .isRegularFileKey]
        let urls = (try? FileManager.default.contentsOfDirectory(
            at: folder, includingPropertiesForKeys: keys, options: [.skipsHiddenFiles])) ?? []
        models = urls
            .filter { $0.pathExtension.lowercased() == "gguf" }
            .map { url in
                excludeFromBackup(url)
                let size = (try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
                return ModelFile(url: url, bytes: UInt64(size))
            }
            .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    /// Copies a GGUF picked in the Files app into the app's folder. Large files take a while.
    func importFile(at source: URL) async {
        guard source.pathExtension.lowercased() == "gguf" else {
            lastError = "\(source.lastPathComponent) is not a .gguf file."
            return
        }
        importing = source.lastPathComponent
        defer { importing = nil }
        let destination = folder.appendingPathComponent(source.lastPathComponent)
        let result: Result<Void, Error> = await Task.detached(priority: .userInitiated) {
            let scoped = source.startAccessingSecurityScopedResource()
            defer { if scoped { source.stopAccessingSecurityScopedResource() } }
            do {
                if FileManager.default.fileExists(atPath: destination.path) {
                    try FileManager.default.removeItem(at: destination)
                }
                try FileManager.default.copyItem(at: source, to: destination)
                return .success(())
            } catch {
                return .failure(error)
            }
        }.value
        if case .failure(let error) = result {
            lastError = "Import failed: \(error.localizedDescription)"
        }
        refresh()
    }

    func delete(_ model: ModelFile) {
        do {
            try FileManager.default.removeItem(at: model.url)
        } catch {
            lastError = "Could not delete: \(error.localizedDescription)"
        }
        refresh()
    }

    /// Models are large and re-downloadable; keep them out of iCloud backups.
    private func excludeFromBackup(_ url: URL) {
        var url = url
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? url.setResourceValues(values)
    }
}
