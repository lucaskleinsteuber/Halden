import CoreGraphics
import CoreText
import Foundation
import Testing

@testable import HaldenKit

struct PhotoTextTests {
    /// A white picture with words on it is read, with the line where it is (counted from the top).
    @Test func wordsInAPictureAreRead() throws {
        let width = 1200
        let height = 800
        let context = try #require(
            CGContext(
                data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue))
        context.setFillColor(CGColor(red: 1, green: 1, blue: 1, alpha: 1))
        context.fill(CGRect(x: 0, y: 0, width: width, height: height))
        let font = CTFontCreateWithName("Helvetica" as CFString, 90, nil)
        let black = CGColor(red: 0, green: 0, blue: 0, alpha: 1)
        let line = CTLineCreateWithAttributedString(
            NSAttributedString(
                string: "Bakery opens at seven",
                attributes: [
                    NSAttributedString.Key(kCTFontAttributeName as String): font,
                    NSAttributedString.Key(kCTForegroundColorAttributeName as String): black,
                ]))
        // Core Graphics counts from the bottom: near the top of the picture.
        context.textPosition = CGPoint(x: 100, y: 650)
        CTLineDraw(line, context)
        let found = try PhotoText.read(try #require(context.makeImage()))
        #expect(found.reader.hasPrefix("apple-vision-"))
        let first = try #require(found.lines.first)
        #expect(first.text.lowercased().contains("bakery"))
        #expect(first.corners.count == 4)
        #expect(first.corners[0][1] < 0.3, "near the top")
    }
}
