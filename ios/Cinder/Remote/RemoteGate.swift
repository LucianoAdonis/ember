import Foundation

/// Runs a request only while the settings allow talking to the person's computer, and
/// cancels it within a tenth of a second once they don't, even if no byte is arriving.
enum RemoteGate {
    static func run<T: Sendable>(_ operation: @escaping @Sendable () async throws -> T) async throws -> T {
        if let block = AppSettings.computerBlock { throw block }
        return try await withThrowingTaskGroup(of: T.self) { group in
            defer { group.cancelAll() }
            group.addTask(operation: operation)
            group.addTask {
                // Reading the setting covers every screen or shortcut that may change it.
                while AppSettings.computerBlock == nil { try await Task.sleep(for: .milliseconds(100)) }
                throw RemoteError.interrupted
            }
            guard let result = try await group.next() else { throw CancellationError() }
            return result
        }
    }
}
