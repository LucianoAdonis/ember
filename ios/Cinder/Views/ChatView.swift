import SwiftUI

struct ChatView: View {
    @Environment(ChatSession.self) private var session
    @State private var draft = ""
    @State private var showSettings = false
    @FocusState private var inputFocused: Bool

    var body: some View {
        VStack(spacing: 0) {
            if session.activeModelName == nil, session.messages.isEmpty {
                ContentUnavailableView(
                    "No model loaded",
                    systemImage: "shippingbox",
                    description: Text("Load a GGUF model in the Models tab, or connect to one on your computer there.")
                )
            } else {
                if let host = session.remote?.model.host {
                    Label("Running on your computer (\(host))", systemImage: "desktopcomputer")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .padding(.vertical, 6)
                }
                messageList
                if session.activeModelName != nil {
                    inputBar
                } else {
                    Text(howToContinue)
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .padding()
                }
            }
        }
        .navigationTitle(session.activeModelName ?? "Cinder")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItemGroup(placement: .topBarTrailing) {
                Button { showSettings = true } label: { Label("Settings", systemImage: "slider.horizontal.3") }
                Button { session.clearChat() } label: { Label("Clear", systemImage: "trash") }
                    .disabled(session.messages.isEmpty)
            }
        }
        .sheet(isPresented: $showSettings) { ChatSettingsView() }
    }

    /// Under a chat whose model is not in use.
    private var howToContinue: String {
        if let model = session.loadingModel { return "Loading \(model.name)…" }
        switch session.chatOwner {
        case .computer(_, let name):
            return "Disconnected. To continue this chat, use \(name) again in Models > On your computer. Choosing another model starts a new chat."
        case .device(let url, _):
            return "No model is loaded. To continue this chat, load \(url.deletingPathExtension().lastPathComponent) again in Models. Choosing another model starts a new chat."
        case nil:
            return "Choose a model in Models to start a chat."
        }
    }

    private var messageList: some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 12) {
                    ForEach(session.messages) { message in
                        MessageBubble(message: message, isStreaming: session.isGenerating && message.id == session.messages.last?.id)
                            .id(message.id)
                    }
                    if session.activeModelName != nil, !session.isGenerating, session.messages.last?.role == .assistant {
                        Button("Regenerate", systemImage: "arrow.clockwise") { session.regenerate() }
                            .font(.caption)
                            .buttonStyle(.bordered)
                    }
                    if session.activeModelName != nil, !session.isGenerating, session.messages.last?.role == .user {
                        Button("Try Again", systemImage: "arrow.clockwise") { session.regenerate() }
                            .font(.caption)
                            .buttonStyle(.bordered)
                    }
                    Color.clear.frame(height: 1).id("bottom")
                }
                .padding()
            }
            .scrollDismissesKeyboard(.interactively)
            .onChange(of: session.messages.last?.text) {
                proxy.scrollTo("bottom", anchor: .bottom)
            }
        }
    }

    private var inputBar: some View {
        HStack(alignment: .bottom, spacing: 8) {
            TextField("Message", text: $draft, axis: .vertical)
                .lineLimit(1...6)
                .textFieldStyle(.roundedBorder)
                .focused($inputFocused)
            if session.isGenerating {
                Button { session.stopGenerating() } label: {
                    Image(systemName: "stop.circle.fill").font(.title)
                }
            } else {
                Button {
                    if session.send(draft) { draft = "" }
                } label: {
                    Image(systemName: "arrow.up.circle.fill").font(.title)
                }
                .disabled(draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        .padding(.horizontal)
        .padding(.vertical, 8)
        .background(.bar)
    }
}

private struct MessageBubble: View {
    let message: ChatMessage
    let isStreaming: Bool

    var body: some View {
        switch message.role {
        case .notice:
            Text(message.text)
                .font(.footnote)
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, alignment: .center)
        case .user:
            HStack {
                Spacer(minLength: 40)
                Text(message.text)
                    .padding(10)
                    .background(Color.accentColor.opacity(0.18), in: RoundedRectangle(cornerRadius: 14))
                    .textSelection(.enabled)
            }
        case .assistant:
            VStack(alignment: .leading, spacing: 4) {
                Text(message.text.isEmpty && isStreaming ? "…" : message.text)
                    .padding(10)
                    .background(Color(.secondarySystemBackground), in: RoundedRectangle(cornerRadius: 14))
                    .textSelection(.enabled)
                if let s = message.stats {
                    Text(statsLine(s))
                        .font(.caption2.monospacedDigit())
                        .foregroundStyle(.secondary)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func statsLine(_ s: GenerationStats) -> String {
        var parts = [
            String(format: "%.1f tok/s", s.generationTokensPerSecond),
            "\(s.generatedTokens) tok",
            s.onComputer
                ? String(format: "first token %.1f s", s.promptSeconds)
                : String(format: "prompt %d tok %.1f tok/s", s.promptTokensEvaluated, s.promptTokensPerSecond),
        ]
        if s.stopReason != .endOfTurn { parts.append(s.stopReason.rawValue) }
        if s.droppedTurns > 0 { parts.append("\(s.droppedTurns) old turns dropped") }
        return parts.joined(separator: " · ")
    }
}

private struct ChatSettingsView: View {
    @Environment(ChatSession.self) private var session
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        @Bindable var session = session
        NavigationStack {
            Form {
                Section("System prompt") {
                    TextField("System prompt", text: $session.systemPrompt, axis: .vertical)
                        .lineLimit(3...10)
                }
                Section("Sampling") {
                    LabeledSlider(title: "Temperature", value: $session.sampling.temperature, range: 0...2, step: 0.05)
                    LabeledSlider(title: "Min-p", value: $session.sampling.minP, range: 0...0.5, step: 0.01)
                    LabeledSlider(title: "Repeat penalty", value: $session.sampling.repeatPenalty, range: 1...1.5, step: 0.01)
                    Stepper("Max reply: \(session.sampling.maxTokens) tokens", value: $session.sampling.maxTokens, in: 64...2048, step: 64)
                }
                if let report = session.engine?.report {
                    Section("Chat template") {
                        Text(report.usesFallbackTemplate ? "Unknown to llama.cpp, using chatml" : "From the model file")
                        if let template = report.chatTemplate {
                            Text(template)
                                .font(.caption2.monospaced())
                                .lineLimit(12)
                                .textSelection(.enabled)
                        }
                    }
                }
            }
            .navigationTitle("Chat settings")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { Button("Done") { dismiss() } }
        }
    }
}

private struct LabeledSlider: View {
    let title: String
    @Binding var value: Float
    let range: ClosedRange<Float>
    let step: Float

    var body: some View {
        VStack(alignment: .leading) {
            HStack {
                Text(title)
                Spacer()
                Text(String(format: "%.2f", value)).monospacedDigit().foregroundStyle(.secondary)
            }
            Slider(value: $value, in: range, step: step)
        }
    }
}
