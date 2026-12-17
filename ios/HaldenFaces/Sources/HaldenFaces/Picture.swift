import CoreGraphics
import Foundation

/// A picture as plain red, green and blue bytes, with the steps the server does on it (the same
/// arithmetic, so the models see the same numbers).
struct Picture {
    let width: Int
    let height: Int
    var rgb: [UInt8]

    init(width: Int, height: Int, rgb: [UInt8]) {
        self.width = width
        self.height = height
        self.rgb = rgb
    }

    init?(_ image: CGImage) {
        let width = image.width
        let height = image.height
        var rgbx = [UInt8](repeating: 0, count: width * height * 4)
        guard let space = CGColorSpace(name: CGColorSpace.sRGB) else { return nil }
        let drawn = rgbx.withUnsafeMutableBytes { bytes -> Bool in
            guard
                let context = CGContext(
                    data: bytes.baseAddress, width: width, height: height, bitsPerComponent: 8,
                    bytesPerRow: width * 4, space: space, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)
            else { return false }
            context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
            return true
        }
        guard drawn else { return nil }
        var rgb = [UInt8](repeating: 0, count: width * height * 3)
        for i in 0..<(width * height) {
            rgb[i * 3] = rgbx[i * 4]
            rgb[i * 3 + 1] = rgbx[i * 4 + 1]
            rgb[i * 3 + 2] = rgbx[i * 4 + 2]
        }
        self.init(width: width, height: height, rgb: rgb)
    }

    /// Smaller or bigger with a triangle filter, like Rust's `image::imageops::resize`.
    func resized(width newWidth: Int, height newHeight: Int) -> Picture {
        if newWidth == width && newHeight == height { return self }
        // Where each new pixel takes from, and how much.
        func weights(_ from: Int, _ to: Int) -> [(start: Int, values: [Float])] {
            let ratio = Float(from) / Float(to)
            let scale = max(ratio, 1)
            return (0..<to).map { out in
                let centre = (Float(out) + 0.5) * ratio
                let left = min(max(Int((centre - scale).rounded(.down)), 0), from - 1)
                let right = min(max(Int((centre + scale).rounded(.up)), left + 1), from)
                var values = (left..<right).map { max(1 - abs((Float($0) - (centre - 0.5)) / scale), 0) }
                let sum = values.reduce(0, +)
                values = values.map { $0 / sum }
                return (left, values)
            }
        }
        // Down the columns first, then along the rows.
        let vertical = weights(height, newHeight)
        var between = [Float](repeating: 0, count: width * newHeight * 3)
        for y in 0..<newHeight {
            let (start, values) = vertical[y]
            for (n, weight) in values.enumerated() {
                let row = (start + n) * width * 3
                for x in 0..<(width * 3) { between[y * width * 3 + x] += Float(rgb[row + x]) * weight }
            }
        }
        let horizontal = weights(width, newWidth)
        var out = [UInt8](repeating: 0, count: newWidth * newHeight * 3)
        for y in 0..<newHeight {
            for x in 0..<newWidth {
                let (start, values) = horizontal[x]
                var sum: (Float, Float, Float) = (0, 0, 0)
                for (n, weight) in values.enumerated() {
                    let i = (y * width + start + n) * 3
                    sum.0 += between[i] * weight
                    sum.1 += between[i + 1] * weight
                    sum.2 += between[i + 2] * weight
                }
                let i = (y * newWidth + x) * 3
                out[i] = UInt8(min(max(sum.0, 0), 255).rounded())
                out[i + 1] = UInt8(min(max(sum.1, 0), 255).rounded())
                out[i + 2] = UInt8(min(max(sum.2, 0), 255).rounded())
            }
        }
        return Picture(width: newWidth, height: newHeight, rgb: out)
    }

    /// Turned a quarter.
    func turned(clockwise: Bool) -> Picture {
        var out = [UInt8](repeating: 0, count: rgb.count)
        for y in 0..<height {
            for x in 0..<width {
                let (nx, ny) = clockwise ? (height - 1 - y, x) : (y, width - 1 - x)
                let to = (ny * height + nx) * 3
                let from = (y * width + x) * 3
                out[to] = rgb[from]
                out[to + 1] = rgb[from + 1]
                out[to + 2] = rgb[from + 2]
            }
        }
        return Picture(width: height, height: width, rgb: out)
    }

    /// The colour between pixels; black outside.
    func sample(_ x: Float, _ y: Float) -> (UInt8, UInt8, UInt8) {
        guard x >= 0, y >= 0, x <= Float(width - 1), y <= Float(height - 1) else { return (0, 0, 0) }
        let x0 = Int(x.rounded(.down))
        let y0 = Int(y.rounded(.down))
        let dx = x - Float(x0)
        let dy = y - Float(y0)
        let x1 = min(x0 + 1, width - 1)
        let y1 = min(y0 + 1, height - 1)
        func channel(_ c: Int) -> UInt8 {
            func p(_ x: Int, _ y: Int) -> Float { Float(rgb[(y * width + x) * 3 + c]) }
            let top = p(x0, y0) * (1 - dx) + p(x1, y0) * dx
            let bottom = p(x0, y1) * (1 - dx) + p(x1, y1) * dx
            return UInt8(min(max((top * (1 - dy) + bottom * dy).rounded(), 0), 255))
        }
        return (channel(0), channel(1), channel(2))
    }
}
