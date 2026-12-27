import SwiftUI

/// Connects to a model server running on a computer in the same network.
struct ComputerView: View {
    @Environment(ChatSession.self) private var session
    @AppStorage(AppSettings.computerKey) private var enabled = false
    @AppStorage("computerAddress") private var address = ""
    @AppStorage("computerServer") private var server = ComputerServer.lmStudio
    @State private var apiKey = ""
    @State private var models: [String] = []
    @State private var connected: URL?
    @State private var connecting = false
    @State private var problem: String?

    var body: some View {
        List {
            Section {
                Toggle("Use models on my computer", isOn: $enabled)
            } footer: {
                Text("While you chat with one of these models, your messages go to your computer over your Wi-Fi without encryption. Use it only on networks you trust.")
            }

            if enabled {
                Section {
                    Picker("Server", selection: $server) {
                        ForEach(ComputerServer.allCases) { Text($0.title).tag($0) }
                    }
                    TextField("Address, like 192.168.1.20", text: $address)
                        .keyboardType(.URL)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .submitLabel(.go)
                        .onSubmit { Task { await connect() } }
                    SecureField("API key, if your server asks for one", text: $apiKey)
                    Button {
                        Task { await connect() }
                    } label: {
                        HStack {
                            Text("Connect")
                            if connecting { Spacer(); ProgressView() }
                        }
                    }
                    .disabled(connecting || address.trimmingCharacters(in: .whitespaces).isEmpty)
                } header: {
                    Text("Your computer")
                } footer: {
                    Text(help)
                }

                if let problem {
                    Section { Label(problem, systemImage: "exclamationmark.triangle") }
                }

                if let connected {
                    Section("Models on \(connected.host() ?? "your computer")") {
                        if models.isEmpty {
                            Text("Connected, but the server lists no chat models. Download or load one on your computer.")
                                .foregroundStyle(.secondary)
                        }
                        ForEach(models, id: \.self) { row($0, at: connected) }
                    }
                }
            }
        }
        .navigationTitle("On your computer")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear { apiKey = ComputerKey.load() }
        .onChange(of: enabled) { _, isOn in
            guard !isOn else { return }
            forget()
            if session.remote != nil { Task { await session.unload() } }
        }
        // The list belongs to the address it came from.
        .onChange(of: address) { forget() }
        .onChange(of: server) { forget() }
    }

    private func row(_ name: String, at url: URL) -> some View {
        let model = RemoteModel(baseURL: url, apiKey: apiKey.trimmingCharacters(in: .whitespacesAndNewlines), name: name)
        return HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text(name).lineLimit(2)
                if RemoteProtocol.runsInCloud(name) {
                    Text("Runs on Ollama's cloud, not on your computer").font(.caption).foregroundStyle(.orange)
                }
            }
            Spacer()
            if session.remote?.model == model {
                Button("Stop using") { Task { await session.unload() } }
                    .buttonStyle(.bordered)
            } else {
                Button("Use") { Task { await session.use(model) } }
                    .buttonStyle(.borderedProminent)
                    .disabled(session.loadingModel != nil)
            }
        }
    }

    private var help: String {
        switch server {
        case .lmStudio: return "In LM Studio, open the Developer tab, start the server and turn on Serve on Local Network. Port 1234 unless you add another to the address."
        case .ollama: return "Ollama only listens to its own computer until OLLAMA_HOST is set to 0.0.0.0. Port 11434 unless you add another to the address."
        case .llamaCpp: return "Start it with llama-server -m model.gguf --host 0.0.0.0. Port 8080 unless you add another to the address."
        case .other: return "Any server with an OpenAI-compatible API. Include the port in the address."
        }
    }

    private func forget() {
        connected = nil
        models = []
        problem = nil
    }

    private func connect() async {
        guard !connecting else { return }
        connecting = true
        defer { connecting = false }
        forget()
        let key = apiKey.trimmingCharacters(in: .whitespacesAndNewlines)
        let typed = (address, server)
        do {
            let url = try RemoteAddress.baseURL(from: address, server: server)
            let found = try await RemoteEngine.models(baseURL: url, apiKey: key)
            guard typed == (address, server), enabled else { return } // changed while waiting
            ComputerKey.save(key)
            models = found
            connected = url
        } catch {
            problem = RemoteEngine.message(for: error)
        }
    }
}
