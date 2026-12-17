import COrt
import Foundation

public struct FaceError: Error, CustomStringConvertible {
    public let description: String
}

/// One loaded model. ONNX Runtime allows running a session from several threads.
final class OrtModel: @unchecked Sendable {
    private let model: OpaquePointer

    init(_ url: URL, threads: Int) throws {
        var error = [CChar](repeating: 0, count: 512)
        guard let model = cort_open(url.path, Int32(threads), &error, error.count) else {
            throw FaceError(description: Self.text(error))
        }
        self.model = model
    }

    deinit { cort_close(model) }

    /// The outputs with these names, or the first one.
    func run(_ input: [Float], shape: [Int64], outputs names: [String]? = nil) throws -> [[Float]] {
        var input = input
        let count = names?.count ?? 1
        var values = [UnsafeMutablePointer<Float>?](repeating: nil, count: count)
        var lengths = [Int](repeating: 0, count: count)
        var error = [CChar](repeating: 0, count: 512)
        let owned = (names ?? []).map { strdup($0) }
        defer { owned.forEach { free($0) } }
        let pointers = owned.map { UnsafePointer($0) }
        let status = pointers.withUnsafeBufferPointer { wanted in
            cort_run(
                model, &input, input.count, shape, shape.count, names == nil ? nil : wanted.baseAddress, count,
                &values, &lengths, &error, error.count)
        }
        guard status == 0 else { throw FaceError(description: Self.text(error)) }
        return (0..<count).map { index in
            defer { free(values[index]) }
            return Array(UnsafeBufferPointer(start: values[index], count: lengths[index]))
        }
    }

    private static func text(_ error: [CChar]) -> String {
        String(decoding: error.prefix { $0 != 0 }.map { UInt8(bitPattern: $0) }, as: UTF8.self)
    }
}
