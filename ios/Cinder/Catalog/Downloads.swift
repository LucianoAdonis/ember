import CryptoKit
import Foundation
import Observation

/// Model downloads straight from Hugging Face in a background URLSession: they go on
/// while Cinder is in the background or even closed, resume after a failure or a
/// pause, and are checked against the file's SHA-256 before they appear in Models.
@MainActor
@Observable
final class DownloadManager: NSObject {
    enum Status: Equatable {
        case waiting
        case downloading
        case paused
        case verifying
        case failed(String)
    }

    struct Job: Identifiable, Equatable {
        var file: HFFile
        var status: Status
        var received: UInt64 = 0
        var total: UInt64
        var id: String { file.fileName }
        var fraction: Double { total > 0 ? min(1, Double(received) / Double(total)) : 0 }
        var canResume: Bool {
            switch status {
            case .paused, .failed: return true
            default: return false
            }
        }
    }

    static let sessionIdentifier = "com.neorgon.cinder.downloads"

    private(set) var jobs: [String: Job] = [:]
    var lastError: String?
    /// Called on the main actor when a verified model lands in Documents.
    var onFinished: (() -> Void)?
    /// iOS's completion handler from a background relaunch, called when events are delivered.
    var backgroundCompletion: (() -> Void)?

    private var resumeData: [String: Data] = [:]
    private var tasks: [String: URLSessionDownloadTask] = [:]
    @ObservationIgnored private var session: URLSession!

    private let documents = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]

    var active: [Job] { jobs.values.sorted { $0.id < $1.id } }

    override init() {
        super.init()
        let config = URLSessionConfiguration.background(withIdentifier: Self.sessionIdentifier)
        config.isDiscretionary = false
        config.sessionSendsLaunchEvents = true
        config.allowsCellularAccess = true
        session = URLSession(configuration: config, delegate: self, delegateQueue: nil)
        // Pick up downloads that kept running while the app was closed.
        session.getAllTasks { tasks in
            let found = tasks.compactMap { $0 as? URLSessionDownloadTask }
            Task { @MainActor in
                for task in found {
                    guard let file = Self.decode(task.taskDescription) else { continue }
                    self.tasks[file.fileName] = task
                    self.jobs[file.fileName] = Job(file: file, status: .downloading,
                                                   received: UInt64(max(0, task.countOfBytesReceived)), total: file.bytes)
                }
            }
        }
    }

    func isDownloaded(_ file: HFFile) -> Bool {
        FileManager.default.fileExists(atPath: documents.appendingPathComponent(file.fileName).path)
    }

    func start(_ file: HFFile) {
        guard !AppSettings.offline else { lastError = NetworkError.offline.localizedDescription; return }
        guard jobs[file.fileName] == nil || jobs[file.fileName]?.status == .paused || isFailed(file) else { return }
        // Room for the file, plus a margin so the phone is not left full.
        let free = (try? documents.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey])
            .volumeAvailableCapacityForImportantUsage) ?? nil
        if let free, UInt64(max(0, free)) < file.bytes + (1 << 30) {
            lastError = "Not enough space: \(file.fileName) needs \(file.bytes.byteString) plus 1 GB to spare, and \(UInt64(max(0, free)).byteString) is free."
            return
        }
        let task: URLSessionDownloadTask
        if let data = resumeData.removeValue(forKey: file.fileName) {
            task = session.downloadTask(withResumeData: data)
        } else {
            task = session.downloadTask(with: file.downloadURL)
        }
        task.taskDescription = Self.encode(file)
        task.countOfBytesClientExpectsToReceive = Int64(file.bytes)
        tasks[file.fileName] = task
        jobs[file.fileName] = Job(file: file, status: .waiting, received: jobs[file.fileName]?.received ?? 0, total: file.bytes)
        task.resume()
    }

    func pause(_ file: HFFile) {
        guard let task = tasks.removeValue(forKey: file.fileName) else { return }
        jobs[file.fileName]?.status = .paused
        task.cancel(byProducingResumeData: { data in
            Task { @MainActor in
                if let data { self.resumeData[file.fileName] = data }
            }
        })
    }

    func cancel(_ file: HFFile) {
        tasks.removeValue(forKey: file.fileName)?.cancel()
        resumeData.removeValue(forKey: file.fileName)
        jobs.removeValue(forKey: file.fileName)
    }

    private func isFailed(_ file: HFFile) -> Bool {
        if case .failed? = jobs[file.fileName]?.status { return true }
        return false
    }

    // MARK: Delegate results, on the main actor

    fileprivate func progress(_ name: String, received: Int64, total: Int64) {
        guard var job = jobs[name], job.status != .paused else { return }
        job.status = .downloading
        job.received = UInt64(max(0, received))
        if total > 0 { job.total = UInt64(total) }
        jobs[name] = job
    }

    fileprivate func downloaded(_ file: HFFile, to staged: URL) {
        tasks.removeValue(forKey: file.fileName)
        jobs[file.fileName]?.status = .verifying
        let destination = documents.appendingPathComponent(file.fileName)
        Task.detached(priority: .utility) {
            let outcome = Self.verifyAndMove(staged, to: destination, expected: file.sha256)
            await MainActor.run {
                switch outcome {
                case .success:
                    self.jobs.removeValue(forKey: file.fileName)
                    self.onFinished?()
                case .failure(let error):
                    self.jobs[file.fileName]?.status = .failed(error.localizedDescription)
                }
            }
        }
    }

    fileprivate func failed(_ name: String, error: Error, resume: Data?) {
        tasks.removeValue(forKey: name)
        if let resume { resumeData[name] = resume }
        guard let job = jobs[name], job.status != .paused else { return }
        if (error as? URLError)?.code == .cancelled, resume == nil { return }
        jobs[name]?.status = .failed(error.localizedDescription)
    }

    nonisolated private static func verifyAndMove(_ staged: URL, to destination: URL, expected: String?) -> Result<Void, Error> {
        do {
            if let expected, !expected.isEmpty {
                let actual = try sha256(of: staged)
                guard actual.lowercased() == expected.lowercased() else {
                    try? FileManager.default.removeItem(at: staged)
                    return .failure(DownloadError.checksum)
                }
            }
            if FileManager.default.fileExists(atPath: destination.path) {
                try FileManager.default.removeItem(at: destination)
            }
            try FileManager.default.moveItem(at: staged, to: destination)
            var url = destination
            var values = URLResourceValues()
            values.isExcludedFromBackup = true
            try? url.setResourceValues(values)
            return .success(())
        } catch {
            return .failure(error)
        }
    }

    nonisolated static func sha256(of url: URL) throws -> String {
        let handle = try FileHandle(forReadingFrom: url)
        defer { try? handle.close() }
        var hasher = SHA256()
        while let chunk = try handle.read(upToCount: 8 << 20), !chunk.isEmpty {
            hasher.update(data: chunk)
        }
        return hasher.finalize().map { String(format: "%02x", $0) }.joined()
    }

    nonisolated static func encode(_ file: HFFile) -> String? {
        (try? JSONEncoder().encode(file)).flatMap { String(data: $0, encoding: .utf8) }
    }

    nonisolated static func decode(_ text: String?) -> HFFile? {
        text.flatMap { $0.data(using: .utf8) }.flatMap { try? JSONDecoder().decode(HFFile.self, from: $0) }
    }

    nonisolated fileprivate func stagingURL(for name: String) -> URL {
        let folder = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("Downloads", isDirectory: true)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder.appendingPathComponent(name)
    }
}

enum DownloadError: LocalizedError {
    case checksum
    case badResponse(Int)
    var errorDescription: String? {
        switch self {
        case .checksum: return "The download doesn't match the file on Hugging Face (SHA-256). It was deleted; try again."
        case .badResponse(let code): return "Hugging Face answered \(code)."
        }
    }
}

extension DownloadManager: URLSessionDownloadDelegate {
    nonisolated func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask,
                                didWriteData bytesWritten: Int64, totalBytesWritten: Int64,
                                totalBytesExpectedToWrite: Int64) {
        guard let file = Self.decode(downloadTask.taskDescription) else { return }
        Task { @MainActor in self.progress(file.fileName, received: totalBytesWritten, total: totalBytesExpectedToWrite) }
    }

    nonisolated func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask,
                                didFinishDownloadingTo location: URL) {
        guard let file = Self.decode(downloadTask.taskDescription) else { return }
        let code = (downloadTask.response as? HTTPURLResponse)?.statusCode ?? 200
        guard (200..<300).contains(code) else {
            Task { @MainActor in self.failed(file.fileName, error: DownloadError.badResponse(code), resume: nil) }
            return
        }
        // The temporary file is deleted when this method returns: move it now.
        let staged = stagingURL(for: file.fileName)
        try? FileManager.default.removeItem(at: staged)
        do {
            try FileManager.default.moveItem(at: location, to: staged)
            Task { @MainActor in self.downloaded(file, to: staged) }
        } catch {
            Task { @MainActor in self.failed(file.fileName, error: error, resume: nil) }
        }
    }

    nonisolated func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        guard let error, let file = Self.decode(task.taskDescription) else { return }
        let resume = (error as NSError).userInfo[NSURLSessionDownloadTaskResumeData] as? Data
        Task { @MainActor in self.failed(file.fileName, error: error, resume: resume) }
    }

    nonisolated func urlSessionDidFinishEvents(forBackgroundURLSession session: URLSession) {
        Task { @MainActor in
            self.backgroundCompletion?()
            self.backgroundCompletion = nil
        }
    }
}
