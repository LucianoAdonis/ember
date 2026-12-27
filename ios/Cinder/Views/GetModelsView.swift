import SwiftUI

/// Phase 2: the curated catalog, Hugging Face search, a fit check before download,
/// and background downloads.
struct GetModelsView: View {
    @Environment(Catalog.self) private var catalog
    @Environment(DownloadManager.self) private var downloads
    @Environment(ChatSession.self) private var session
    @AppStorage(AppSettings.offlineKey) private var offline = false
    @AppStorage(AppSettings.adultKey) private var adultConfirmed = false
    @State private var query = ""
    @State private var results: [HFModel] = []
    @State private var searching = false
    @State private var searchError: String?
    @State private var askAge = false

    var body: some View {
        List {
            if !downloads.active.isEmpty {
                Section("Downloading") {
                    ForEach(downloads.active) { job in DownloadRow(job: job) }
                }
            }

            Section {
                ForEach(catalog.entries) { entry in
                    if let file = catalog.files[entry.id] {
                        NavigationLink(value: file) { CatalogRow(entry: entry, file: file) }
                    } else {
                        CatalogRow(entry: entry, file: nil, problem: catalog.unavailable[entry.id])
                    }
                }
            } header: {
                Text("Picked for Cinder")
            } footer: {
                Text("Fit is worked out for this device: \(FitCheck.usableBudget(device: session.device).byteString) available to models.")
            }

            Section {
                if adultConfirmed {
                    TextField("Search Hugging Face GGUF models", text: $query)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .submitLabel(.search)
                        .onSubmit { Task { await search() } }
                    if searching { ProgressView() }
                    if let searchError { Text(searchError).foregroundStyle(.red) }
                    ForEach(results) { model in
                        NavigationLink(value: model) {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(model.id).lineLimit(2)
                                Text("\(model.downloads ?? 0) downloads\(model.gated == true ? " · gated" : "")")
                                    .font(.caption).foregroundStyle(.secondary)
                            }
                        }
                    }
                } else {
                    Button("Search all of Hugging Face…") { askAge = true }
                }
            } header: {
                Text("Any model")
            } footer: {
                Text("Models from Hugging Face are made by others, not checked by Cinder, and may produce mature content.")
            }

            Section {
                Toggle("Offline mode", isOn: Binding(get: { offline }, set: { AppSettings.setOffline($0) }))
            } footer: {
                Text("Cinder only talks to huggingface.co, to GitHub for this list, and to your own computer if you turn that on in Models. Offline mode blocks all three; models on this device always work offline.")
            }
        }
        .navigationTitle("Get Models")
        .navigationDestination(for: HFFile.self) { FileDetailView(file: $0) }
        .navigationDestination(for: HFModel.self) { RepoView(model: $0) }
        .task(id: offline) { await catalog.refresh() }
        .refreshable { await catalog.retry() }
        .alert("Are you 18 or older?", isPresented: $askAge) {
            Button("I am 18 or older") { adultConfirmed = true }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Searching all of Hugging Face can show models that write mature content. Cinder is for adults.")
        }
    }

    private func search() async {
        let text = query.trimmingCharacters(in: .whitespaces)
        guard !text.isEmpty else { return }
        searching = true
        searchError = nil
        defer { searching = false }
        do {
            results = try await HuggingFace.search(text)
            if results.isEmpty { searchError = "No GGUF models found for “\(text)”." }
        } catch {
            searchError = error.localizedDescription
        }
    }
}

private struct CatalogRow: View {
    @Environment(ChatSession.self) private var session
    let entry: CatalogEntry
    let file: HFFile?
    var problem: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(entry.name).font(.headline)
                Spacer()
                if let file {
                    FitBadge(fit: FitCheck.check(fileBytes: file.bytes, info: nil, device: session.device))
                }
            }
            Text(entry.summary).font(.subheadline).foregroundStyle(.secondary)
            Text([entry.maker, file.map { $0.bytes.byteString } ?? "", entry.license]
                .filter { !$0.isEmpty }.joined(separator: " · "))
                .font(.caption).foregroundStyle(.secondary)
            if let problem { Text(problem).font(.caption).foregroundStyle(.orange) }
        }
        .padding(.vertical, 2)
    }
}

struct FitBadge: View {
    let fit: FitCheck

    var body: some View {
        Label(fit.verdict.label, systemImage: fit.verdict.systemImage)
            .font(.caption.bold())
            .foregroundStyle(color)
            .labelStyle(.titleAndIcon)
    }

    private var color: Color {
        switch fit.verdict {
        case .fits: return .green
        case .tight: return .orange
        case .tooBig: return .red
        }
    }
}

private struct DownloadRow: View {
    @Environment(DownloadManager.self) private var downloads
    let job: DownloadManager.Job

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(job.file.fileName).lineLimit(1)
            switch job.status {
            case .verifying:
                HStack { ProgressView(); Text("Checking SHA-256…").font(.caption) }
            case .failed(let message):
                Text(message).font(.caption).foregroundStyle(.red)
            default:
                ProgressView(value: job.fraction)
                Text("\(job.received.byteString) of \(job.total.byteString)\(job.status == .paused ? " · paused" : "")")
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
        .swipeActions {
            Button("Cancel", role: .destructive) { downloads.cancel(job.file) }
            switch job.status {
            case .paused, .failed:
                Button("Resume") { downloads.start(job.file) }.tint(.blue)
            case .downloading, .waiting:
                Button("Pause") { downloads.pause(job.file) }.tint(.orange)
            case .verifying:
                EmptyView()
            }
        }
    }
}

/// The GGUF files in one Hugging Face repo, smallest first, each with a rough fit.
struct RepoView: View {
    @Environment(ChatSession.self) private var session
    let model: HFModel
    @State private var files: [HFFile]?
    @State private var problem: String?

    var body: some View {
        List {
            if let problem { Text(problem).foregroundStyle(.red) }
            if let files {
                if files.isEmpty { Text("No single-file GGUF models here.").foregroundStyle(.secondary) }
                ForEach(files) { file in
                    NavigationLink(value: file) {
                        HStack {
                            VStack(alignment: .leading) {
                                Text(file.quantization ?? file.fileName).font(.body)
                                Text(file.bytes.byteString).font(.caption).foregroundStyle(.secondary)
                            }
                            Spacer()
                            FitBadge(fit: FitCheck.check(fileBytes: file.bytes, info: nil, device: session.device))
                        }
                    }
                }
            } else if problem == nil {
                ProgressView()
            }
        }
        .navigationTitle(model.id.split(separator: "/").last.map(String.init) ?? model.id)
        .navigationBarTitleDisplayMode(.inline)
        .task {
            do { files = try await HuggingFace.files(in: model.id) } catch { problem = error.localizedDescription }
        }
    }
}

/// One file: its header read over the network, the exact fit, and the download.
struct FileDetailView: View {
    @Environment(ChatSession.self) private var session
    @Environment(DownloadManager.self) private var downloads
    @Environment(ModelStore.self) private var store
    let file: HFFile
    @State private var info: GGUFInfo?
    @State private var headerProblem: String?
    @State private var context = 4096
    @State private var quantizedKV = false

    private var fit: FitCheck {
        FitCheck.check(fileBytes: file.bytes, info: info, device: session.device,
                       context: context, quantizedKV: quantizedKV)
    }

    var body: some View {
        List {
            Section {
                LabeledContent("Repo", value: file.repo)
                LabeledContent("Size", value: file.bytes.byteString)
                if let q = file.quantization { LabeledContent("Quantization", value: q) }
                if let info {
                    LabeledContent("Architecture", value: info.architecture)
                    if let label = info.sizeLabel { LabeledContent("Parameters", value: label) }
                    LabeledContent("Trained context", value: "\(info.contextLength / 1024)k")
                    LabeledContent("Layers", value: "\(info.blockCount)")
                    if !info.hasChatTemplate {
                        Text("No chat template in the file: Cinder will use a generic one.").font(.caption).foregroundStyle(.orange)
                    }
                } else if let headerProblem {
                    Text("Couldn't read the header: \(headerProblem)").font(.caption).foregroundStyle(.orange)
                } else {
                    HStack { ProgressView(); Text("Reading the file's header…").font(.caption) }
                }
            }

            Section {
                HStack {
                    Text("On this device")
                    Spacer()
                    FitBadge(fit: fit)
                }
                Picker("Context", selection: $context) {
                    ForEach(FitCheck.contextSteps, id: \.self) { Text("\($0 / 1024)k").tag($0) }
                }
                Toggle("Quantized KV cache (q8_0)", isOn: $quantizedKV)
            } header: {
                Text("Fit check")
            } footer: {
                Text(fit.summary)
            }

            Section {
                if downloads.isDownloaded(file) || store.models.contains(where: { $0.url.lastPathComponent == file.fileName }) {
                    Label("Downloaded. Load it in Models.", systemImage: "checkmark.circle")
                } else if let job = downloads.jobs[file.fileName] {
                    ProgressView(value: job.fraction) {
                        Text(job.status == .verifying ? "Checking SHA-256…" : "\(job.received.byteString) of \(job.total.byteString)")
                    }
                    if job.canResume {
                        Button("Resume") { downloads.start(file) }
                    } else {
                        Button("Pause") { downloads.pause(file) }
                    }
                    Button("Cancel download", role: .destructive) { downloads.cancel(file) }
                } else {
                    Button {
                        downloads.start(file)
                    } label: {
                        Label("Download \(file.bytes.byteString)", systemImage: "arrow.down.circle")
                    }
                    .disabled(fit.verdict == .tooBig && fit.maxContext == nil)
                }
            } footer: {
                Text(file.sha256 == nil ? "Hugging Face gives no hash for this file, so it can't be verified."
                     : "Downloads keep going in the background and are checked against the file's SHA-256.")
            }
        }
        .navigationTitle(file.quantization ?? "Model")
        .navigationBarTitleDisplayMode(.inline)
        .task {
            guard info == nil else { return }
            do { info = try await HuggingFace.header(of: file) } catch { headerProblem = error.localizedDescription }
        }
    }
}
