import Foundation
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

/// How requests leave the app. The tests put a scripted one in its place.
protocol RemoteTransport: Sendable {
    associatedtype Bytes: AsyncSequence where Bytes.Element == UInt8

    func data(for request: URLRequest) async throws -> (status: Int, body: Data)
    /// Hands the status and the bytes to `read`; a cancelled task ends it early, and the connection is closed once `read` is over.
    func stream(_ request: URLRequest, read: (Int, Bytes) async throws -> Void) async throws
}

/// The order a streamed request lives in: open, read, close. URLSession ends the app when
/// a request is made on a session already closed, so cancelling never closes the session;
/// it cancels the request, and only once there is one.
enum StreamLifetime {
    static func run<Stream>(
        open: () async throws -> (stream: Stream, cancel: @Sendable () -> Void),
        read: (Stream) async throws -> Void,
        close: () -> Void
    ) async throws {
        defer { close() }
        try Task.checkCancellation()
        let (stream, cancel) = try await open()
        try await withTaskCancellationHandler { try await read(stream) } onCancel: { cancel() }
    }
}
