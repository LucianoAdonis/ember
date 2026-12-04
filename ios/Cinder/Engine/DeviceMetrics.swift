import Foundation
import Metal
import os
import UIKit

/// A point-in-time reading of the numbers that decide which models fit:
/// what iOS lets this app use, what it uses now, and the GPU's working-set limit.
struct DeviceSnapshot: Codable, Sendable {
    var date: Date
    /// Bytes the app can still allocate before iOS kills it (os_proc_available_memory).
    var availableBytes: UInt64
    /// The app's physical footprint, the number iOS's memory limit is measured against.
    var footprintBytes: UInt64
    var thermalState: String

    /// Footprint plus what is still available: the app's total budget right now.
    var budgetBytes: UInt64 { availableBytes + footprintBytes }
}

/// Facts about the device that do not change while the app runs.
struct DeviceInfo: Codable, Sendable {
    var modelIdentifier: String // e.g. "iPhone17,1"
    var systemVersion: String
    var physicalMemoryBytes: UInt64
    var processorCount: Int
    var gpuName: String
    /// Metal's recommendedMaxWorkingSetSize: how much the GPU may use comfortably.
    var gpuWorkingSetBytes: UInt64
    /// The app's total budget (footprint + available) at launch, before any model loads.
    /// With the increased-memory-limit entitlement active this is well above half of RAM.
    var launchBudgetBytes: UInt64

    static func current() -> DeviceInfo {
        var system = utsname()
        uname(&system)
        let identifier = withUnsafeBytes(of: &system.machine) { raw in
            String(decoding: raw.prefix { $0 != 0 }, as: UTF8.self)
        }
        let device = MTLCreateSystemDefaultDevice()
        return DeviceInfo(
            modelIdentifier: identifier,
            systemVersion: "\(UIDevice.current.systemName) \(UIDevice.current.systemVersion)",
            physicalMemoryBytes: ProcessInfo.processInfo.physicalMemory,
            processorCount: ProcessInfo.processInfo.activeProcessorCount,
            gpuName: device?.name ?? "none",
            gpuWorkingSetBytes: device?.recommendedMaxWorkingSetSize ?? 0,
            launchBudgetBytes: DeviceMetrics.snapshot().budgetBytes
        )
    }
}

enum DeviceMetrics {
    static func snapshot() -> DeviceSnapshot {
        DeviceSnapshot(
            date: Date(),
            availableBytes: UInt64(os_proc_available_memory()),
            footprintBytes: physicalFootprint(),
            thermalState: thermalName(ProcessInfo.processInfo.thermalState)
        )
    }

    static func physicalFootprint() -> UInt64 {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<integer_t>.size)
        let result = withUnsafeMutablePointer(to: &info) { pointer in
            pointer.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
            }
        }
        return result == KERN_SUCCESS ? info.phys_footprint : 0
    }

    static func thermalName(_ state: ProcessInfo.ThermalState) -> String {
        switch state {
        case .nominal: return "nominal"
        case .fair: return "fair"
        case .serious: return "serious"
        case .critical: return "critical"
        @unknown default: return "unknown"
        }
    }
}

extension UInt64 {
    /// "2.71 GB" style, decimal units like Finder and Hugging Face.
    var byteString: String {
        ByteCountFormatter.string(fromByteCount: Int64(clamping: self), countStyle: .file)
    }
}
