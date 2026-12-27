import Foundation

/// Tells a model file from another one put in its place under the same name. Copying,
/// downloading or dragging a file in makes a new one, whatever its name and size.
struct FileIdentity: Equatable, Sendable {
    private let file: UInt64
    private let bytes: UInt64
    private let modified: Date?
    /// Set when the file can't be read, so that it is never taken for another, not even itself.
    private let unreadable: UUID?

    /// Equal to nothing, not even itself read again.
    static var unknown: FileIdentity { FileIdentity(of: nil) }

    init(of url: URL) { self.init(of: Optional(url)) }

    private init(of url: URL?) {
        let attributes = url.flatMap { try? FileManager.default.attributesOfItem(atPath: $0.path) }
        file = (attributes?[.systemFileNumber] as? NSNumber)?.uint64Value ?? 0
        bytes = (attributes?[.size] as? NSNumber)?.uint64Value ?? 0
        modified = attributes?[.modificationDate] as? Date
        unreadable = attributes == nil ? UUID() : nil
    }
}
