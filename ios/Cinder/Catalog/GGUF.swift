import Foundation

/// The parts of a GGUF file's header that decide whether a model fits: its shape
/// (layers, heads, embedding width), its trained context and its vocabulary.
/// Read from the first few megabytes of the file, local or over HTTP, never the weights.
struct GGUFInfo: Sendable, Equatable, Codable {
    var architecture: String
    var name: String?
    var sizeLabel: String?
    var fileType: Int?
    var blockCount: Int
    var contextLength: Int
    var embeddingLength: Int
    var headCount: Int
    /// Key/value heads per layer. One entry when every layer has the same count.
    var headCountKV: [Int]
    var keyLength: Int?
    var valueLength: Int?
    var vocabularySize: Int
    var hasChatTemplate: Bool
    var tensorCount: Int
    /// How many bytes of the file the header took, for the record.
    var headerBytes: Int

    /// Bytes of K plus V for one token in every layer, in elements (multiply by the cache type's size).
    var kvElementsPerToken: Int {
        let headDim = headCount > 0 ? embeddingLength / headCount : 0
        let perHead = (keyLength ?? headDim) + (valueLength ?? headDim)
        if headCountKV.count == blockCount {
            return headCountKV.reduce(0, +) * perHead
        }
        let heads = headCountKV.first ?? headCount
        return blockCount * heads * perHead
    }
}

enum GGUFError: LocalizedError, Equatable {
    /// The header runs past the bytes we have; ask for more.
    case needMoreData
    case notGGUF
    case unsupportedVersion(UInt32)
    case missing(String)
    case malformed

    var errorDescription: String? {
        switch self {
        case .needMoreData: return "The file ended inside its header."
        case .notGGUF: return "This is not a GGUF file."
        case .unsupportedVersion(let v): return "GGUF version \(v) is not supported."
        case .missing(let key): return "The header has no \(key)."
        case .malformed: return "The header is damaged."
        }
    }
}

enum GGUFParser {
    /// Parses the header from the start of a file. Throws `.needMoreData` when `data`
    /// stops before the metadata ends (tokenizer vocabularies alone can take several MB).
    static func parse(_ data: Data) throws -> GGUFInfo {
        var r = Reader(data: data)
        guard try r.u32() == 0x4655_4747 else { throw GGUFError.notGGUF } // "GGUF" little-endian
        let version = try r.u32()
        guard version == 2 || version == 3 else { throw GGUFError.unsupportedVersion(version) }
        let tensorCount = try r.u64()
        let kvCount = try r.u64()
        guard kvCount < 100_000 else { throw GGUFError.malformed }

        var values: [String: Value] = [:]
        for _ in 0..<kvCount {
            let key = try r.string()
            let type = try r.u32()
            values[key] = try r.value(type: type, keepArraysOf: arraysWorthKeeping(key))
        }

        guard case .string(let arch)? = values["general.architecture"] else {
            throw GGUFError.missing("general.architecture")
        }
        func int(_ key: String) -> Int? { values[key]?.int }
        func required(_ suffix: String) throws -> Int {
            guard let v = int("\(arch).\(suffix)") else { throw GGUFError.missing("\(arch).\(suffix)") }
            return v
        }
        let blocks = try required("block_count")
        let heads = int("\(arch).attention.head_count") ?? values["\(arch).attention.head_count"]?.ints?.first ?? 0
        let kvHeads: [Int]
        switch values["\(arch).attention.head_count_kv"] {
        case .array(let items)?: kvHeads = items
        case let v?: kvHeads = [v.int ?? heads]
        case nil: kvHeads = [heads]
        }
        let vocab: Int
        switch values["tokenizer.ggml.tokens"] {
        case .arrayCount(let n)?: vocab = n
        default: vocab = int("\(arch).vocab_size") ?? 32_000
        }
        return GGUFInfo(
            architecture: arch,
            name: values["general.name"]?.string,
            sizeLabel: values["general.size_label"]?.string,
            fileType: int("general.file_type"),
            blockCount: blocks,
            contextLength: try required("context_length"),
            embeddingLength: try required("embedding_length"),
            headCount: heads,
            headCountKV: kvHeads,
            keyLength: int("\(arch).attention.key_length"),
            valueLength: int("\(arch).attention.value_length"),
            vocabularySize: vocab,
            hasChatTemplate: values["tokenizer.chat_template"] != nil,
            tensorCount: Int(tensorCount),
            headerBytes: r.offset
        )
    }

    /// Integer arrays we read whole (per-layer head counts); everything else is skipped.
    private static func arraysWorthKeeping(_ key: String) -> Bool {
        key.hasSuffix(".attention.head_count_kv") || key.hasSuffix(".attention.head_count")
    }

    /// Reads the header of a local file, a few MB at a time.
    static func parse(fileAt url: URL) throws -> GGUFInfo {
        let handle = try FileHandle(forReadingFrom: url)
        defer { try? handle.close() }
        var data = Data()
        while true {
            let chunk = try handle.read(upToCount: 4 << 20) ?? Data()
            data.append(chunk)
            do {
                return try parse(data)
            } catch GGUFError.needMoreData where !chunk.isEmpty && data.count < 64 << 20 {
                continue
            }
        }
    }

    enum Value {
        case string(String)
        case number(Double)
        case integer(Int)
        case array([Int])
        case arrayCount(Int)

        var int: Int? {
            switch self {
            case .integer(let i): return i
            case .number(let d): return Int(d)
            default: return nil
            }
        }
        var ints: [Int]? { if case .array(let a) = self { return a } else { return nil } }
        var string: String? { if case .string(let s) = self { return s } else { return nil } }
    }

    struct Reader {
        let data: Data
        var offset = 0

        private mutating func bytes(_ n: Int) throws -> Data {
            guard n >= 0, offset + n <= data.count else { throw GGUFError.needMoreData }
            let start = data.startIndex + offset
            offset += n
            return data[start..<(start + n)]
        }

        private mutating func skip(_ n: Int) throws {
            guard n >= 0, offset + n <= data.count else { throw GGUFError.needMoreData }
            offset += n
        }

        private mutating func load<T: FixedWidthInteger>(_: T.Type) throws -> T {
            let raw = try bytes(MemoryLayout<T>.size)
            var value: T = 0
            for (i, byte) in raw.enumerated() { value |= T(truncatingIfNeeded: byte) << (8 * i) }
            return value
        }

        mutating func u32() throws -> UInt32 { try load(UInt32.self) }
        mutating func u64() throws -> UInt64 { try load(UInt64.self) }

        mutating func string() throws -> String {
            let length = try u64()
            guard length < 64 << 20 else { throw GGUFError.malformed }
            return String(decoding: try bytes(Int(length)), as: UTF8.self)
        }

        /// GGUF value types: 0 u8, 1 i8, 2 u16, 3 i16, 4 u32, 5 i32, 6 f32, 7 bool,
        /// 8 string, 9 array, 10 u64, 11 i64, 12 f64.
        static func scalarSize(_ type: UInt32) -> Int? {
            switch type {
            case 0, 1, 7: return 1
            case 2, 3: return 2
            case 4, 5, 6: return 4
            case 10, 11, 12: return 8
            default: return nil
            }
        }

        mutating func value(type: UInt32, keepArraysOf keep: Bool = false) throws -> Value {
            switch type {
            case 0, 7: return .integer(Int(try load(UInt8.self)))
            case 1: return .integer(Int(try load(Int8.self)))
            case 2: return .integer(Int(try load(UInt16.self)))
            case 3: return .integer(Int(try load(Int16.self)))
            case 4: return .integer(Int(try load(UInt32.self)))
            case 5: return .integer(Int(try load(Int32.self)))
            case 6: return .number(Double(Float(bitPattern: try load(UInt32.self))))
            case 10: return .integer(Int(clamping: try load(UInt64.self)))
            case 11: return .integer(Int(try load(Int64.self)))
            case 12: return .number(Double(bitPattern: try load(UInt64.self)))
            case 8: return .string(try string())
            case 9:
                let itemType = try u32()
                let count = try u64()
                guard count < 1 << 32 else { throw GGUFError.malformed }
                if keep, Reader.scalarSize(itemType) != nil, count <= 4096 {
                    var items: [Int] = []
                    for _ in 0..<count { items.append(try value(type: itemType).int ?? 0) }
                    return .array(items)
                }
                if let size = Reader.scalarSize(itemType) {
                    try skip(size * Int(count))
                } else if itemType == 8 {
                    for _ in 0..<count {
                        let length = try u64()
                        guard length < 64 << 20 else { throw GGUFError.malformed }
                        try skip(Int(length))
                    }
                } else {
                    throw GGUFError.malformed // nested arrays do not occur in model headers
                }
                return .arrayCount(Int(count))
            default:
                throw GGUFError.malformed
            }
        }
    }
}
