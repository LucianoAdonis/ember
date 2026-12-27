import Foundation

/// Runs a request only while the settings allow talking to the person's computer, and
/// cancels it at once when they stop, even if no byte is arriving. It ends only once the
/// operation has: at once with URLSession, later with one that ignores being cancelled.
enum RemoteGate {
    /// `blocks` is `AppSettings.computerBlocks` from when the person asked: a block since then
    /// counts, even one already lifted.
    static func run<T: Sendable>(since blocks: Int, _ operation: @escaping @Sendable () async throws -> T) async throws -> T {
        let (blocked, signal) = AsyncStream.makeStream(of: Void.self)
        // Listen first, then check, so a change between the two is not missed.
        let observer = NotificationCenter.default.addObserver(
            forName: AppSettings.computerBlocked, object: nil, queue: nil
        ) { _ in signal.yield() }
        defer { NotificationCenter.default.removeObserver(observer) }
        if AppSettings.computerBlocks != blocks { throw RemoteError.interrupted }
        if let block = AppSettings.computerBlock { throw block }

        return try await withThrowingTaskGroup(of: T.self) { group in
            defer { group.cancelAll() }
            group.addTask(operation: operation)
            group.addTask {
                for await _ in blocked { throw RemoteError.interrupted }
                throw CancellationError()
            }
            group.addTask {
                // A backstop, should the setting ever change without the notification.
                while AppSettings.computerBlock == nil { try await Task.sleep(for: .milliseconds(100)) }
                throw RemoteError.interrupted
            }
            guard let result = try await group.next() else { throw CancellationError() }
            return result
        }
    }
}
