import CoreImage
import CoreImage.CIFilterBuiltins
import Foundation
import HaldenKit
import ImageIO
import UniformTypeIdentifiers
import Vision

/// Cutting out the subject on the iPhone with Apple's own tools (Vision), nothing to install.
enum SubjectCutOut {
    struct Made {
        let data: Data
        let mimeType: String
    }

    enum Failure: LocalizedError {
        case noPicture, noSubject
        var errorDescription: String? {
            switch self {
            case .noPicture: "The photo could not be read."
            case .noSubject: "No subject was found in this photo."
            }
        }
    }

    static func make(from url: URL, backdrop: Backdrop) throws -> Made {
        guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
            let cgImage = CGImageSourceCreateImageAtIndex(
                source, 0, [kCGImageSourceShouldCacheImmediately: true] as CFDictionary)
        else { throw Failure.noPicture }
        let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any]
        let orientation =
            (properties?[kCGImagePropertyOrientation] as? UInt32)
            .flatMap(CGImagePropertyOrientation.init(rawValue:)) ?? .up
        let image = CIImage(cgImage: cgImage).oriented(orientation)

        let request = VNGenerateForegroundInstanceMaskRequest()
        let handler = VNImageRequestHandler(ciImage: image)
        try handler.perform([request])
        guard let result = request.results?.first, !result.allInstances.isEmpty else { throw Failure.noSubject }
        let maskBuffer = try result.generateScaledMaskForImage(forInstances: result.allInstances, from: handler)
        let mask = CIImage(cvPixelBuffer: maskBuffer)

        let below: CIImage
        switch backdrop {
        case .transparent:
            below = CIImage.empty()
        case .color(let red, let green, let blue):
            below = CIImage(
                color: CIColor(red: CGFloat(red) / 255, green: CGFloat(green) / 255, blue: CGFloat(blue) / 255)
            )
            .cropped(to: image.extent)
        case .blurred:
            below = image.clampedToExtent().applyingGaussianBlur(sigma: 30).cropped(to: image.extent)
        }
        let blend = CIFilter.blendWithMask()
        blend.inputImage = image
        blend.backgroundImage = below
        blend.maskImage = mask
        guard let output = blend.outputImage?.cropped(to: image.extent) else { throw Failure.noPicture }

        let context = ImagePipeline.editContext
        let space = CGColorSpace(name: CGColorSpace.sRGB)!
        if case .transparent = backdrop {
            guard let data = context.pngRepresentation(of: output, format: .RGBA8, colorSpace: space) else {
                throw Failure.noPicture
            }
            return Made(data: data, mimeType: "image/png")
        }
        guard
            let data = context.jpegRepresentation(
                of: output, colorSpace: space,
                options: [
                    CIImageRepresentationOption(rawValue: kCGImageDestinationLossyCompressionQuality as String): 0.92
                ])
        else { throw Failure.noPicture }
        return Made(data: data, mimeType: "image/jpeg")
    }
}
