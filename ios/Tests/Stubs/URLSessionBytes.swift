#if canImport(FoundationNetworking)
import Foundation
import FoundationNetworking

// Linux has no `URLSession.bytes(for:)`. This stands in for it so that HTTPTransport is
// built and its use of the session tested there. It is written by hand after Apple's, so
// it proves nothing about Apple's own; on a Mac the real one is used. The task is made on
// the real session, which like Apple's ends the process when it is already closed, but is
// never started: nothing goes out.
extension URLSession {
    struct AsyncBytes: AsyncSequence, Sendable {
        typealias Element = UInt8
        let task: URLSessionDataTask
        let bytes: AsyncThrowingStream<UInt8, Error>
        func makeAsyncIterator() -> AsyncThrowingStream<UInt8, Error>.AsyncIterator { bytes.makeAsyncIterator() }
    }

    func bytes(for request: URLRequest) async throws -> (AsyncBytes, URLResponse) {
        let task = dataTask(with: request)
        let (bytes, feed) = AsyncThrowingStream.makeStream(of: UInt8.self)
        feed.finish()
        return (AsyncBytes(task: task, bytes: bytes),
                HTTPURLResponse(url: request.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!)
    }
}
#endif
