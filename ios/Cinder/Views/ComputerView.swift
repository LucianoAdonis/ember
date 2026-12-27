import SwiftUI

/// Connects to a model server running on a computer in the same network.
struct ComputerView: View {
    @Environment(ChatSession.self) private var session
    @AppStorage(AppSettings.computerKey) private var enabled = false
    @State private var connection = ComputerConnection(
        transport: HTTPTransport(), keys: KeyStore(load: ComputerKey.load, save: ComputerKey.save))

    var body: some View {
        @Bindable var connection = connection
        List {
            Section {
                Toggle("Use models on my computer", isOn: Binding(get: { enabled }, set: { turn($0) }))
            } footer: {
                Text("While you chat with one of these models, your messages go to your computer over your Wi-Fi without encryption, and Cinder can't check which computer answers at the address. Use it only on networks you trust.")
            }

            // Always here while in use: the list below is gone until the next Connect.
            if let model = session.remote?.model {
                Section("In use") {
                    LabeledContent(model.name, value: model.host)
                    LabeledContent("API key", value: model.key == nil ? "None" : "Sent with each message")
                    Button("Stop using") { Task { await session.disconnectComputer() } }
                }
            }

            if enabled {
                Section {
                    Picker("Server", selection: $connection.server) {
                        ForEach(ComputerServer.allCases) { Text($0.title).tag($0) }
                    }
                    TextField("Address, like 192.168.1.20", text: $connection.address)
                        .keyboardType(.URL)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .submitLabel(.go)
                        .onSubmit { connection.connect() }
                    SecureField("API key, if your server asks for one", text: $connection.keyText)
                    if connection.keyWasCleared {
                        Text("The key was cleared because it belonged to the previous address. Type it again if this one needs it.")
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                    }
                    Button {
                        connection.connect()
                    } label: {
                        HStack {
                            Text("Connect")
                            if connection.connecting { Spacer(); ProgressView() }
                        }
                    }
                    .disabled(connection.connecting || connection.address.trimmingCharacters(in: .whitespaces).isEmpty)
                } header: {
                    Text("Your computer")
                } footer: {
                    Text(help)
                }

                if let problem = connection.problem {
                    Section { Label(problem, systemImage: "exclamationmark.triangle") }
                }

                if let connected = connection.connected {
                    Section("Models on \(connected.host() ?? "your computer")") {
                        if connection.models.isEmpty {
                            Text("Connected, but the server lists no chat models. Download or load one on your computer.")
                                .foregroundStyle(.secondary)
                        }
                        ForEach(connection.models, id: \.self) { row($0, at: connected) }
                    }
                }
            }
        }
        .navigationTitle("On your computer")
        .navigationBarTitleDisplayMode(.inline)
        .onAppear {
            connection.onKeyChanged = { [session] url, key in session.keyChanged(to: key, at: url) }
            connection.appeared()
        }
        .onDisappear { connection.cancel() }
    }

    private func turn(_ on: Bool) {
        AppSettings.setComputerEnabled(on)
        guard !on else { return }
        connection.turnedOff()
        Task { await session.disconnectComputer() }
    }

    private func row(_ name: String, at url: URL) -> some View {
        let model = RemoteModel(baseURL: url, key: connection.connectedKey, name: name)
        return HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text(name).lineLimit(2)
                if RemoteProtocol.runsInCloud(name) {
                    Text("Runs on Ollama's cloud, not on your computer").font(.caption).foregroundStyle(.orange)
                }
            }
            Spacer()
            if session.remote?.model == model {
                Text("In use").foregroundStyle(.secondary)
            } else {
                Button("Use") { Task { await session.use(model) } }
                    .buttonStyle(.borderedProminent)
                    .disabled(session.loadingModel != nil)
            }
        }
    }

    private var help: String {
        switch connection.server {
        case .lmStudio: return "In LM Studio, open the Developer tab, start the server and turn on Serve on Local Network. Port 1234 unless you add another to the address."
        case .ollama: return "Ollama only listens to its own computer until OLLAMA_HOST is set to 0.0.0.0. Port 11434 unless you add another to the address."
        case .llamaCpp: return "Start it with llama-server -m model.gguf --host 0.0.0.0. Port 8080 unless you add another to the address."
        case .other: return "Any server with an OpenAI-compatible API. Include the port in the address."
        }
    }
}
