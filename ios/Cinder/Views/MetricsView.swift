import SwiftUI

struct MetricsView: View {
    @Environment(ChatSession.self) private var session

    var body: some View {
        let d = session.device
        let live = session.live
        List {
            Section("Device") {
                row("Model", d.modelIdentifier)
                row("System", d.systemVersion)
                row("RAM", d.physicalMemoryBytes.byteString)
                row("App budget at launch", d.launchBudgetBytes.byteString)
                row("GPU working set (Metal)", d.gpuWorkingSetBytes.byteString)
                row("Cores", "\(d.processorCount)")
            }
            Section {
                row("Footprint", live.footprintBytes.byteString)
                row("Still available", live.availableBytes.byteString)
                row("Budget now", live.budgetBytes.byteString)
                row("Peak since load or last reply", session.peakFootprint.byteString)
                row("Thermal state", live.thermalState)
            } header: {
                Text("Memory, live")
            } footer: {
                Text("iOS ends the app when the footprint reaches the budget. The budget shrinks when other apps are open.")
            }
            if let report = session.engine?.report {
                Section("Loaded model") {
                    row("Name", session.loadedModel?.name ?? "")
                    row("Type", report.modelDescription)
                    row("File", report.fileBytes.byteString)
                    row("Parameters", String(format: "%.2f B", Double(report.parameterCount) / 1e9))
                    row("Context", "\(report.contextLength) tokens")
                    row("KV cache", report.options.quantizedKV ? "q8_0" : "f16")
                    row("Load time", String(format: "%.1f s", report.loadSeconds))
                    Button {
                        Task { await session.runBenchmark() }
                    } label: {
                        HStack {
                            Text("Run benchmark (pp512, tg128)")
                            if session.isBenchmarking { Spacer(); ProgressView() }
                        }
                    }
                    .disabled(session.isBenchmarking || session.isGenerating)
                }
            }
            Section {
                if session.measurements.isEmpty {
                    Text("Load a model, chat, or run the benchmark to record measurements.")
                        .foregroundStyle(.secondary)
                }
                ForEach(session.measurements.reversed()) { m in
                    MeasurementRow(measurement: m)
                }
            } header: {
                Text("Measurements")
            } footer: {
                if !session.measurements.isEmpty {
                    ShareLink(item: session.reportMarkdown()) {
                        Label("Share report (Markdown)", systemImage: "square.and.arrow.up")
                    }
                }
            }
        }
        .navigationTitle("Metrics")
    }

    private func row(_ title: String, _ value: String) -> some View {
        LabeledContent(title) {
            Text(value).monospacedDigit().textSelection(.enabled)
        }
    }
}

private struct MeasurementRow: View {
    let measurement: Measurement

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title).font(.subheadline.weight(.semibold))
            Text(detail).font(.caption.monospacedDigit()).foregroundStyle(.secondary)
        }
    }

    private var title: String {
        switch measurement.kind {
        case .load: return "Loaded \(measurement.model)"
        case .loadFailed: return "Load failed: \(measurement.model)"
        case .generation: return "Reply, \(measurement.model)"
        case .benchmark: return "Benchmark, \(measurement.model)"
        }
    }

    private var detail: String {
        switch measurement.kind {
        case .load(let r, let before, let after):
            return String(format: "%.1f s, ctx %d. Footprint %@ → %@, %@ left",
                          r.loadSeconds, r.contextLength, before.footprintBytes.byteString,
                          after.footprintBytes.byteString, after.availableBytes.byteString)
        case .loadFailed(_, let o, let error, let before):
            return "ctx \(o.contextLength), \(before.availableBytes.byteString) available. \(error)"
        case .generation(let s, let peak, _):
            return String(format: "%.1f tok/s gen, %.1f tok/s prompt (%d tok). Peak %@",
                          s.generationTokensPerSecond, s.promptTokensPerSecond, s.promptTokensEvaluated, peak.byteString)
        case .benchmark(let b, let peak, let snap):
            return String(format: "pp%d %.1f tok/s, tg%d %.1f tok/s. Peak %@, thermal %@",
                          b.promptTokens, b.promptTokensPerSecond, b.generatedTokens, b.generationTokensPerSecond,
                          peak.byteString, snap.thermalState)
        }
    }
}
