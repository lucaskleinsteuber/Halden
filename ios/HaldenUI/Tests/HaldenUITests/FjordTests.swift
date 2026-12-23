import Foundation
import SwiftUI
import Testing

@testable import HaldenUI

@Suite("Fjord design")
struct FjordTests {
    @Test("Text is readable on every surface, in both themes and with every accent", arguments: FjordAccent.all)
    func contrast(accent: FjordAccent) {
        for dark in [true, false] {
            let palette = FjordPalette(dark: dark, accent: accent.rgb)
            for surface in [FjordToken.window, .field, .sidebar] {
                #expect(palette.rgb(.text).contrast(with: palette.rgb(surface)) >= 7)
                #expect(palette.rgb(.textMuted).contrast(with: palette.rgb(surface)) >= 4.9)
            }
            #expect(palette.rgb(.accentText).contrast(with: palette.rgb(.window)) >= 5)
            #expect(palette.rgb(.dangerText).contrast(with: palette.rgb(.window)) >= 5)
            #expect(palette.rgb(.warningText).contrast(with: palette.rgb(.window)) >= 5)
            #expect(palette.rgb(.onAccent).contrast(with: palette.rgb(.accent)) >= 4.5)
        }
    }

    @Test("The accent as text is what docs/DESIGN.md says")
    func accentText() {
        #expect(FjordPalette(dark: true).rgb(.accentText).hex == "#79A9B9")
        #expect(FjordPalette(dark: false).rgb(.accentText).hex == "#1F6F8B")
        #expect(FjordPalette.onAccent(for: FjordRGB(0xF5E663)) == .black)
    }

    @Test("Colours are read from text, and nonsense is refused")
    func hex() {
        #expect(FjordRGB(hex: "#1F6F8B") == FjordAccent.fjordBlue.rgb)
        #expect(FjordRGB(hex: " 1f6f8b ")?.hex == "#1F6F8B")
        for wrong in ["", "#12345", "#1234567", "+12345", "zzzzzz"] { #expect(FjordRGB(hex: wrong) == nil) }
    }

    @Test("The appearance is kept, and unreadable values fall back to the defaults")
    @MainActor func stored() throws {
        let name = "fjord-\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: name))
        defer { defaults.removePersistentDomain(forName: name) }
        #expect(FjordAppearance(from: defaults) == FjordAppearance())

        let store = FjordAppearanceStore(defaults: defaults)
        store.appearance.theme = .light
        store.appearance.accent = FjordRGB(0x4F7A3A)
        store.appearance.corners = .round
        #expect(FjordAppearanceStore(defaults: defaults).appearance == store.appearance)
        #expect(store.appearance.accentName == "Moss")

        defaults.set("neon", forKey: "appearance.theme")
        defaults.set("pink", forKey: "appearance.accent")
        defaults.set("wavy", forKey: "appearance.corners")
        #expect(FjordAppearance(from: defaults) == FjordAppearance())
    }

    @Test("Both fonts are in the package and can be used under their names")
    func fonts() {
        FjordFonts.register()
        for family in [FjordFonts.family, FjordFonts.monoFamily] {
            let font = CTFontCreateWithName(family as CFString, 17, nil)
            #expect(CTFontCopyFamilyName(font) as String == family)
        }
    }

    @Test("Every icon draws something, inside its 24 by 24 square")
    func glyphs() {
        let square = CGRect(x: 0, y: 0, width: 24, height: 24)
        for (name, glyph) in FjordIconSet.glyphs {
            let drawn = [glyph.stroke, glyph.fill].filter { !$0.isEmpty }
            #expect(!drawn.isEmpty, "\(name)")
            for data in drawn {
                let box = FjordIconPath(data: data).path(in: square).boundingRect
                #expect(box.width + box.height > 0 && square.insetBy(dx: 0.9, dy: 0.9).contains(box), "\(name) \(box)")
            }
        }
        for (symbol, glyph) in FjordIconSet.aliases { #expect(FjordIconSet.glyphs[glyph] != nil, "\(symbol)") }
    }

    @Test("Every symbol the app names has an icon of ours")
    func symbolsInTheApp() throws {
        let ios = URL(filePath: #filePath).deletingLastPathComponent().appending(path: "../../..").standardized
        let call = /(?:systemName|systemImage|fjordIcon|FjordIcon\(|[iI]con: |symbol: |var symbol)[^\n]*/
        let name = /"([a-z][a-zA-Z0-9]*(?:\.[a-zA-Z0-9]+)*)"/
        var missing: Set<String> = []
        var seen = 0
        for folder in ["App", "LockedCamera", "Widgets", "Shared", "Watch"] {
            let files = FileManager.default.enumerator(at: ios.appending(path: folder), includingPropertiesForKeys: nil)
            for case let file as URL in try #require(files) where file.pathExtension == "swift" {
                let text = try String(contentsOf: file, encoding: .utf8)
                for line in text.matches(of: call) {
                    for symbol in line.output.matches(of: name) {
                        seen += 1
                        if !FjordIconSet.contains(String(symbol.output.1)) { missing.insert(String(symbol.output.1)) }
                    }
                }
            }
        }
        // The names HaldenKit gives its modes, looks and kinds of photos.
        let property = /var symbol: String \{(?s:.*?)\n    \}/
        let kit = FileManager.default.enumerator(
            at: ios.appending(path: "HaldenKit/Sources"), includingPropertiesForKeys: nil)
        for case let file as URL in try #require(kit) where file.pathExtension == "swift" {
            for block in try String(contentsOf: file, encoding: .utf8).matches(of: property) {
                for symbol in block.output.matches(of: name) {
                    seen += 1
                    if !FjordIconSet.contains(String(symbol.output.1)) { missing.insert(String(symbol.output.1)) }
                }
            }
        }
        #expect(seen > 100, "\(seen)")
        #expect(missing.isEmpty, "\(missing.sorted())")
    }

    @Test("The slider turns positions into values and back, on its steps and within its range")
    func slider() {
        typealias S = FjordSlider<Double>
        #expect(S.value(at: 0.5, in: -100...100, step: nil) == 0)
        #expect(S.value(at: 0.26, in: 0...10, step: 1) == 3)
        #expect(S.value(at: -3, in: 5...10, step: nil) == 5)
        #expect(S.value(at: 7, in: 5...10, step: 2) == 10)
        #expect(S.fraction(of: 25, in: 0...100) == 0.25)
        #expect(S.fraction(of: 5, in: 5...5) == 0)
        #expect(S.fraction(of: 400, in: 0...100) == 1)
    }
}
