// swift-tools-version: 6.2
// HaldenUI: how the Halden apps look (docs/DESIGN.md). Colours, type, icons and controls, shared by
// the iPhone app, its extensions and the Mac app.
import PackageDescription

let package = Package(
    name: "HaldenUI",
    platforms: [.iOS(.v26), .macOS(.v26), .watchOS(.v26)],
    products: [.library(name: "HaldenUI", targets: ["HaldenUI"])],
    targets: [
        .target(name: "HaldenUI", resources: [.process("Fonts")]),
        .testTarget(name: "HaldenUITests", dependencies: ["HaldenUI"]),
    ],
    swiftLanguageModes: [.v6]
)
