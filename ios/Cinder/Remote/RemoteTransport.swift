import Foundation
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

/// How requests leave the app. The tests put a scripted one in its place.
protocol RemoteTransport: Sendable {
    associatedtype Bytes: AsyncSequence where Bytes.Element == UInt8

    func data(for request: URLRequest) async throws -> (status: Int, body: Data)
    /// Hands the status and the bytes to `read`; the connection is closed when it returns or the task is cancelled.
    func stream(_ request: URLRequest, read: (Int, Bytes) async throws -> Void) async throws
}
