import CoreGraphics
import Foundation

// The steps of `server/src/ai/faces.rs`, number for number: change both together.

/// A face in a photo. Coordinates are fractions of the photo's width and height (0–1).
public struct DetectedFace: Sendable, Equatable {
    public var x: Float
    public var y: Float
    public var width: Float
    public var height: Float
    public var score: Float
    /// What the face looks like, 128 numbers of length 1.
    public var embedding: [Float]
}

private let minScore: Float = 0.6
private let minSize: Float = 0.025
private let tile = 640
private let overlapping = 128

private struct Point {
    var x: Float
    var y: Float
}

private struct Found {
    var x1: Float
    var y1: Float
    var x2: Float
    var y2: Float
    var score: Float
    /// Right eye, left eye, nose, right and left corner of the mouth.
    var landmarks: [Point]

    var area: Float { max(x2 - x1, 0) * max(y2 - y1, 0) }

    private func shared(_ other: Found) -> Float {
        max(min(x2, other.x2) - max(x1, other.x1), 0) * max(min(y2, other.y2) - max(y1, other.y1), 0)
    }

    func containment(_ other: Found) -> Float {
        let smaller = min(area, other.area)
        return smaller <= 0 ? 0 : shared(other) / smaller
    }

    func overlap(_ other: Found) -> Float {
        let inter = shared(other)
        let union = area + other.area - inter
        return union <= 0 ? 0 : inter / union
    }

    /// The landmarks sit like a face's.
    var plausible: Bool {
        let width = x2 - x1
        let height = y2 - y1
        guard width > 0, height > 0, (0.5...2.0).contains(height / width) else { return false }
        let inside = landmarks.allSatisfy {
            $0.x >= x1 - 0.05 * width && $0.x <= x2 + 0.05 * width && $0.y >= y1 - 0.05 * height
                && $0.y <= y2 + 0.05 * height
        }
        guard inside else { return false }
        let (rightEye, leftEye, nose) = (landmarks[0], landmarks[1], landmarks[2])
        let eyes = ((leftEye.x - rightEye.x) * (leftEye.x - rightEye.x)
            + (leftEye.y - rightEye.y) * (leftEye.y - rightEye.y)).squareRoot()
        let eyeY = (leftEye.y + rightEye.y) / 2
        let mouthY = (landmarks[3].y + landmarks[4].y) / 2
        return (0.15...0.75).contains(eyes / width) && nose.y > eyeY && mouthY > nose.y - 0.02 * height
    }
}

/// YuNet and SFace, loaded once and used for many photos.
public final class FaceFinder: Sendable {
    /// The model's name as the server knows it.
    public static let model = "yunet-sface"

    private let finder: OrtModel
    private let recogniser: OrtModel

    public init(finder: URL, recogniser: URL, threads: Int = 2) throws {
        self.finder = try OrtModel(finder, threads: threads)
        self.recogniser = try OrtModel(recogniser, threads: threads)
    }

    /// Every face in an upright photo, with its description.
    public func faces(in image: CGImage) throws -> [DetectedFace] {
        guard let picture = Picture(image) else { throw FaceError(description: "the picture can't be read") }
        let w = Float(picture.width)
        let h = Float(picture.height)
        return try find(picture).map { found in
            let embedding = try describe(align(picture, found.landmarks))
            let x1 = min(max(found.x1, 0), w)
            let y1 = min(max(found.y1, 0), h)
            let x2 = min(max(found.x2, 0), w)
            let y2 = min(max(found.y2, 0), h)
            return DetectedFace(
                x: x1 / w, y: y1 / h, width: (x2 - x1) / w, height: (y2 - y1) / h, score: found.score,
                embedding: embedding)
        }
    }

    private func find(_ picture: Picture) throws -> [Found] {
        let longest = max(picture.width, picture.height)
        var found = try detect(picture, side: 640)
        if longest > 900 {
            // Small faces in a group photo only show in a bigger copy.
            found += try detect(picture, side: min(longest, 1600))
        }
        if found.isEmpty {
            for clockwise in [true, false] {
                found += try detect(picture.turned(clockwise: clockwise), side: 640).map {
                    unturn($0, width: picture.width, height: picture.height, clockwise: clockwise)
                }
            }
        }
        let shorter = Float(min(picture.width, picture.height))
        return suppress(found).filter { min($0.x2 - $0.x1, $0.y2 - $0.y1) >= minSize * shorter }
    }

    private func detect(_ picture: Picture, side: Int) throws -> [Found] {
        let scale = min(Float(side) / Float(max(picture.width, picture.height)), 1)
        let w = max(Int((Float(picture.width) * scale).rounded()), 1)
        let h = max(Int((Float(picture.height) * scale).rounded()), 1)
        let small = picture.resized(width: w, height: h)
        func starts(_ length: Int) -> [Int] {
            if length <= tile { return [0] }
            var at = Array(stride(from: 0, to: length - tile, by: tile - overlapping))
            at.append(length - tile)
            return at
        }
        var found: [Found] = []
        for top in starts(h) {
            for left in starts(w) {
                for var face in try detectTile(small, left: left, top: top) {
                    face.x1 /= scale
                    face.y1 /= scale
                    face.x2 /= scale
                    face.y2 /= scale
                    face.landmarks = face.landmarks.map { Point(x: $0.x / scale, y: $0.y / scale) }
                    found.append(face)
                }
            }
        }
        return found
    }

    private func detectTile(_ picture: Picture, left: Int, top: Int) throws -> [Found] {
        let plane = tile * tile
        var input = [Float](repeating: 0, count: 3 * plane)
        for y in 0..<min(tile, picture.height - top) {
            for x in 0..<min(tile, picture.width - left) {
                let from = ((top + y) * picture.width + left + x) * 3
                let i = y * tile + x
                // BGR, 0–255, as OpenCV feeds it.
                input[i] = Float(picture.rgb[from + 2])
                input[plane + i] = Float(picture.rgb[from + 1])
                input[2 * plane + i] = Float(picture.rgb[from])
            }
        }
        let strides = [8, 16, 32]
        let names = strides.flatMap { ["cls_\($0)", "obj_\($0)", "bbox_\($0)", "kps_\($0)"] }
        let outputs = try finder.run(input, shape: [1, 3, Int64(tile), Int64(tile)], outputs: names)
        var found: [Found] = []
        for (n, step) in strides.enumerated() {
            let (cls, obj, bbox, kps) = (outputs[n * 4], outputs[n * 4 + 1], outputs[n * 4 + 2], outputs[n * 4 + 3])
            let cells = tile / step
            guard cls.count >= cells * cells, obj.count >= cells * cells, bbox.count >= cells * cells * 4,
                kps.count >= cells * cells * 10
            else { throw FaceError(description: "unexpected face model output") }
            let s = Float(step)
            for r in 0..<cells {
                for c in 0..<cells {
                    let i = r * cells + c
                    let score = (min(max(cls[i], 0), 1) * min(max(obj[i], 0), 1)).squareRoot()
                    if score < minScore { continue }
                    let cx = (Float(c) + bbox[i * 4]) * s
                    let cy = (Float(r) + bbox[i * 4 + 1]) * s
                    let bw = exp(bbox[i * 4 + 2]) * s
                    let bh = exp(bbox[i * 4 + 3]) * s
                    let landmarks = (0..<5).map { m in
                        Point(
                            x: (kps[i * 10 + 2 * m] + Float(c)) * s + Float(left),
                            y: (kps[i * 10 + 2 * m + 1] + Float(r)) * s + Float(top))
                    }
                    found.append(
                        Found(
                            x1: cx - bw / 2 + Float(left), y1: cy - bh / 2 + Float(top),
                            x2: cx + bw / 2 + Float(left), y2: cy + bh / 2 + Float(top), score: score,
                            landmarks: landmarks))
                }
            }
        }
        return found
    }

    /// Keeps the best of overlapping detections.
    private func suppress(_ found: [Found]) -> [Found] {
        var kept: [Found] = []
        for face in found.filter(\.plausible).sorted(by: { $0.score > $1.score })
        where kept.allSatisfy({ $0.overlap(face) < 0.3 && $0.containment(face) < 0.6 }) {
            kept.append(face)
        }
        return kept
    }

    /// Detections of a turned picture, back in the original's pixels.
    private func unturn(_ found: Found, width: Int, height: Int, clockwise: Bool) -> Found {
        func back(_ p: Point) -> Point {
            clockwise ? Point(x: p.y, y: Float(height) - p.x) : Point(x: Float(width) - p.y, y: p.x)
        }
        let a = back(Point(x: found.x1, y: found.y1))
        let b = back(Point(x: found.x2, y: found.y2))
        return Found(
            x1: min(a.x, b.x), y1: min(a.y, b.y), x2: max(a.x, b.x), y2: max(a.y, b.y), score: found.score,
            landmarks: found.landmarks.map(back))
    }

    /// The face cut out and turned upright, 112×112, where SFace wants eyes, nose and mouth.
    private func align(_ picture: Picture, _ from: [Point]) -> Picture {
        let to = [
            Point(x: 38.2946, y: 51.6963), Point(x: 73.5318, y: 51.5014), Point(x: 56.0252, y: 71.7366),
            Point(x: 41.5493, y: 92.3655), Point(x: 70.7299, y: 92.2041),
        ]
        // The turn, scale and shift that best move `from` onto `to`.
        var (fx, fy, tx, ty): (Float, Float, Float, Float) = (0, 0, 0, 0)
        for i in 0..<5 {
            fx += from[i].x
            fy += from[i].y
            tx += to[i].x
            ty += to[i].y
        }
        fx /= 5
        fy /= 5
        tx /= 5
        ty /= 5
        var (numA, numB, den): (Float, Float, Float) = (0, 0, 0)
        for i in 0..<5 {
            let (x, y) = (from[i].x - fx, from[i].y - fy)
            let (u, v) = (to[i].x - tx, to[i].y - ty)
            numA += x * u + y * v
            numB += x * v - y * u
            den += x * x + y * y
        }
        var (a, b, shiftX, shiftY): (Float, Float, Float, Float) = (1, 0, 0, 0)
        if den > Float.ulpOfOne {
            a = numA / den
            b = numB / den
            shiftX = tx - (a * fx - b * fy)
            shiftY = ty - (b * fx + a * fy)
        }
        let det = a * a + b * b
        let (ia, ib) = (a / det, -b / det)
        var rgb = [UInt8](repeating: 0, count: 112 * 112 * 3)
        for row in 0..<112 {
            for column in 0..<112 {
                let (u, v) = (Float(column) - shiftX, Float(row) - shiftY)
                let colour = picture.sample(ia * u - ib * v, ib * u + ia * v)
                let i = (row * 112 + column) * 3
                rgb[i] = colour.0
                rgb[i + 1] = colour.1
                rgb[i + 2] = colour.2
            }
        }
        return Picture(width: 112, height: 112, rgb: rgb)
    }

    private func describe(_ face: Picture) throws -> [Float] {
        let plane = 112 * 112
        var input = [Float](repeating: 0, count: 3 * plane)
        for i in 0..<plane {
            input[i] = Float(face.rgb[i * 3])
            input[plane + i] = Float(face.rgb[i * 3 + 1])
            input[2 * plane + i] = Float(face.rgb[i * 3 + 2])
        }
        let values = try recogniser.run(input, shape: [1, 3, 112, 112])[0]
        let norm = max(values.reduce(0) { $0 + $1 * $1 }.squareRoot(), Float.ulpOfOne)
        return values.map { $0 / norm }
    }
}
