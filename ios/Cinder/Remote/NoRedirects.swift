import Foundation
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

/// Refuses every redirect: the 3xx answer itself comes back, and nothing goes to the new address.
final class NoRedirects: NSObject, URLSessionTaskDelegate {
    // Named explicitly: with a signature URLSession doesn't recognize it would never call
    // this, and would follow redirects.
    #if canImport(ObjectiveC)
    @objc(URLSession:task:willPerformHTTPRedirection:newRequest:completionHandler:)
    #endif
    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest, completionHandler: @escaping @Sendable (URLRequest?) -> Void) {
        completionHandler(nil)
    }
}
