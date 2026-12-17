// swift-tools-version: 6.2
// Finding faces and telling people apart on the iPhone, with the same two models as the server
// (YuNet and SFace) and the same steps, so the numbers match and people keep their names. Its own
// package: it needs ONNX Runtime (iOS only, fetched by `ios/fetch-onnxruntime.sh`), which the
// rest of HaldenKit, the watch and `swift test` on the Mac don't.
import PackageDescription

let package = Package(
    name: "HaldenFaces",
    platforms: [.iOS(.v26)],
    products: [.library(name: "HaldenFaces", targets: ["HaldenFaces"])],
    targets: [
        .binaryTarget(name: "onnxruntime", path: "Vendor/onnxruntime.xcframework"),
        // The few calls of ONNX Runtime's C interface that are needed.
        .target(
            name: "COrt",
            dependencies: ["onnxruntime"],
            // What Microsoft's own pod spec names, and what the static library needs besides.
            linkerSettings: [
                .linkedLibrary("c++"), .linkedLibrary("sqlite3"), .linkedLibrary("z"),
                .linkedFramework("CoreML"), .linkedFramework("Foundation"), .linkedFramework("Network"),
                .linkedFramework("Security"), .linkedFramework("SystemConfiguration"),
                .linkedFramework("UIKit"),
            ]
        ),
        .target(name: "HaldenFaces", dependencies: ["COrt"]),
        .testTarget(name: "HaldenFacesTests", dependencies: ["HaldenFaces"]),
    ],
    swiftLanguageModes: [.v6]
)
