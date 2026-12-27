import SwiftUI
import UniformTypeIdentifiers

struct ModelsView: View {
    @Environment(ModelStore.self) private var store
    @Environment(ChatSession.self) private var session
    @State private var showImporter = false

    var body: some View {
        @Bindable var session = session
        List {
            Section {
                if store.models.isEmpty {
                    Text("No models yet. Import a .gguf from Files, or drag one onto Cinder in Finder (your iPhone > Files).")
                        .foregroundStyle(.secondary)
                }
                ForEach(store.models) { model in
                    ModelRow(model: model)
                        .swipeActions {
                            Button("Delete", role: .destructive) {
                                Task {
                                    if session.loadedModel?.url == model.url { await session.unload() }
                                    store.delete(model)
                                }
                            }
                        }
                }
                if let name = store.importing {
                    HStack {
                        ProgressView()
                        Text("Copying \(name)…")
                    }
                }
            } header: {
                Text("On this device")
            } footer: {
                Text("Budget right now: \(session.live.budgetBytes.byteString) (\(session.live.availableBytes.byteString) free). A Q4_K_M file needs about its own size plus 0.5 to 1.5 GB for context.")
            }

            Section {
                NavigationLink {
                    ComputerView()
                } label: {
                    LabeledContent("On your computer", value: session.remote?.model.name ?? "")
                }
            } footer: {
                Text("Chat with a bigger model running on a computer in your network.")
            }

            Section("Load settings") {
                Picker("Context", selection: $session.loadOptions.contextLength) {
                    ForEach([2048, 4096, 8192, 16384] as [Int32], id: \.self) { Text("\($0 / 1024)k").tag($0) }
                }
                Toggle("Quantized KV cache (q8_0)", isOn: $session.loadOptions.quantizedKV)
                Toggle("Use GPU (Metal)", isOn: $session.loadOptions.useGPU)
            }
        }
        .navigationTitle("Models")
        .toolbar {
            Button {
                showImporter = true
            } label: {
                Label("Import", systemImage: "plus")
            }
        }
        .fileImporter(isPresented: $showImporter, allowedContentTypes: [.item]) { result in
            if case .success(let url) = result {
                Task { await store.importFile(at: url) }
            }
        }
        .refreshable { store.refresh() }
    }
}

private struct ModelRow: View {
    @Environment(ChatSession.self) private var session
    let model: ModelFile
    @State private var info: GGUFInfo?

    private var fit: FitCheck {
        FitCheck.check(fileBytes: model.bytes, info: info, device: session.device,
                       context: Int(session.loadOptions.contextLength), quantizedKV: session.loadOptions.quantizedKV)
    }

    var body: some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text(model.name).font(.body).lineLimit(2)
                HStack(spacing: 6) {
                    Text(model.bytes.byteString)
                    if let max = fit.maxContext { Text("· up to \(max / 1024)k context") }
                }
                .font(.caption).foregroundStyle(.secondary)
                FitBadge(fit: fit)
            }
            Spacer()
            if session.loadingModel == model {
                ProgressView()
            } else if session.loadedModel == model {
                Button("Unload") { Task { await session.unload() } }
                    .buttonStyle(.bordered)
            } else {
                Button("Load") { Task { await session.load(model) } }
                    .buttonStyle(.borderedProminent)
                    .disabled(session.loadingModel != nil)
            }
        }
        .task(id: model.url) {
            let url = model.url
            info = await Task.detached(priority: .utility) { try? GGUFParser.parse(fileAt: url) }.value
        }
    }
}
