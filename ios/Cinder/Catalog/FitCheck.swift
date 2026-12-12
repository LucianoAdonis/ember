import Foundation

/// Will this model run here, and with how much context? Worked out before download
/// from the file's size and its header, against the budget iOS gives this app.
///
/// Memory = weights (the file, mapped and handed to Metal) + KV cache
/// (layers × KV heads × head size × tokens × bytes per element) + compute buffers
/// and the logits (an estimate, refined once Phase 1's measurements come in).
struct FitCheck: Sendable, Equatable {
    enum Verdict: Sendable, Equatable {
        case fits, tight, tooBig

        var label: String {
            switch self {
            case .fits: return "Fits"
            case .tight: return "Tight"
            case .tooBig: return "Too big"
            }
        }
        var systemImage: String {
            switch self {
            case .fits: return "checkmark.circle.fill"
            case .tight: return "exclamationmark.triangle.fill"
            case .tooBig: return "xmark.octagon.fill"
            }
        }
    }

    var verdict: Verdict
    /// The largest of the usual context sizes that still fits (nil when none does).
    var maxContext: Int?
    /// Memory the model would use at the context we checked.
    var neededBytes: UInt64
    var contextChecked: Int
    var usableBytes: UInt64
    /// Weights plus cache above Metal's comfortable working set: it runs, but slower.
    var exceedsGPUWorkingSet: Bool
    /// True when only the file size was known (no header yet): a rougher guess.
    var isRough: Bool

    static let contextSteps = [2048, 4096, 8192, 16384, 32768]
    /// What the app itself, its UI and iOS's slack take out of the budget.
    static let appReserve: UInt64 = 350 << 20

    /// The app's budget for a model: the total at launch minus what the app needs itself.
    static func usableBudget(device: DeviceInfo) -> UInt64 {
        device.launchBudgetBytes > appReserve ? device.launchBudgetBytes - appReserve : 0
    }

    static func kvBytes(info: GGUFInfo, context: Int, quantizedKV: Bool) -> UInt64 {
        // f16 is 2 bytes; q8_0 stores 32 values in 34 bytes.
        let bytesPerElement = quantizedKV ? 34.0 / 32.0 : 2.0
        return UInt64(Double(info.kvElementsPerToken) * Double(context) * bytesPerElement)
    }

    static func overheadBytes(info: GGUFInfo?, context: Int) -> UInt64 {
        // Compute buffers grow with the batch and the context; logits are vocab × batch floats.
        let vocab = UInt64(info?.vocabularySize ?? 128_000)
        let embd = UInt64(info?.embeddingLength ?? 3072)
        return (200 << 20) + vocab * 512 * 4 + UInt64(context) * embd * 4
    }

    /// The memory a model needs at a given context.
    static func needed(fileBytes: UInt64, info: GGUFInfo?, context: Int, quantizedKV: Bool) -> UInt64 {
        let kv: UInt64
        if let info {
            kv = kvBytes(info: info, context: context, quantizedKV: quantizedKV)
        } else {
            // Without the header, guess the cache from the file: about 1/16 of the
            // weights per 4k of context in f16 for today's GQA models.
            kv = UInt64(Double(fileBytes) / 16 * Double(context) / 4096 * (quantizedKV ? 0.53 : 1))
        }
        return fileBytes + kv + overheadBytes(info: info, context: context)
    }

    static func check(fileBytes: UInt64, info: GGUFInfo?, device: DeviceInfo,
                      context: Int = 4096, quantizedKV: Bool = false) -> FitCheck {
        let usable = usableBudget(device: device)
        let trained = info?.contextLength ?? 32768
        let steps = contextSteps.filter { $0 <= max(trained, 2048) }
        let maxContext = steps.last(where: {
            needed(fileBytes: fileBytes, info: info, context: $0, quantizedKV: quantizedKV) <= usable
        })
        let checked = min(context, steps.last ?? context)
        let need = needed(fileBytes: fileBytes, info: info, context: checked, quantizedKV: quantizedKV)
        let verdict: Verdict
        if need <= UInt64(Double(usable) * 0.85) {
            verdict = .fits
        } else if need <= usable {
            verdict = .tight
        } else {
            verdict = .tooBig
        }
        let onGPU = fileBytes + (info.map { kvBytes(info: $0, context: checked, quantizedKV: quantizedKV) } ?? 0)
        return FitCheck(
            verdict: verdict,
            maxContext: maxContext,
            neededBytes: need,
            contextChecked: checked,
            usableBytes: usable,
            exceedsGPUWorkingSet: device.gpuWorkingSetBytes > 0 && onGPU > device.gpuWorkingSetBytes,
            isRough: info == nil
        )
    }

    var summary: String {
        var parts = ["Needs about \(neededBytes.byteString) at \(contextChecked / 1024)k context; this device gives Cinder \(usableBytes.byteString)."]
        if let maxContext {
            parts.append("Up to \(maxContext / 1024)k context fits.")
        } else {
            parts.append("Not even 2k context fits.")
        }
        if exceedsGPUWorkingSet { parts.append("It is above the GPU's comfortable working set, so it will run slower.") }
        if isRough { parts.append("Rough guess from the file size; the exact check reads the file's header.") }
        return parts.joined(separator: " ")
    }
}
