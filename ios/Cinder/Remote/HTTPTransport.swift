import Foundation

/// The real transport. Nothing is cached on disk, system proxies are skipped and
/// redirects are refused, so a chat goes to the address the person typed.
struct HTTPTransport: RemoteTransport {
    func data(for request: URLRequest) async throws -> (status: Int, body: Data) {
        let config = Self.configuration()
        // Listing models is the first request, the one that brings up iOS's local
        // network question; waiting lets it go through once the person allows it.
        config.waitsForConnectivity = true
        config.timeoutIntervalForRequest = 10
        config.timeoutIntervalForResource = 30
        let session = Self.session(config)
        defer { session.invalidateAndCancel() }
        let (data, response) = try await session.data(for: request)
        return ((response as? HTTPURLResponse)?.statusCode ?? 0, data)
    }

    func stream(_ request: URLRequest, read: (Int, URLSession.AsyncBytes) async throws -> Void) async throws {
        let config = Self.configuration()
        // The server may load the model and read a long chat before its first byte.
        config.timeoutIntervalForRequest = 300
        let session = Self.session(config)
        defer { session.invalidateAndCancel() }
        try await withTaskCancellationHandler {
            let (bytes, response) = try await session.bytes(for: request)
            try await read((response as? HTTPURLResponse)?.statusCode ?? 0, bytes)
        } onCancel: {
            session.invalidateAndCancel()
        }
    }

    private static func configuration() -> URLSessionConfiguration {
        let config = URLSessionConfiguration.ephemeral
        config.connectionProxyDictionary = [:]
        return config
    }

    private static func session(_ config: URLSessionConfiguration) -> URLSession {
        URLSession(configuration: config, delegate: NoRedirects(), delegateQueue: nil)
    }
}

private final class NoRedirects: NSObject, URLSessionTaskDelegate {
    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
        completionHandler(nil)
    }
}
