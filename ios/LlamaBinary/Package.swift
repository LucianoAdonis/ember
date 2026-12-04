// swift-tools-version:5.9
// Wraps the prebuilt llama.cpp xcframework from the official release so the
// app can `import llama`. To move to a newer llama.cpp, change the build number
// in the URL and the checksum (shasum -a 256 on the zip).
import PackageDescription

let package = Package(
    name: "LlamaBinary",
    platforms: [.iOS(.v17), .macOS(.v14)],
    products: [
        .library(name: "LlamaBinary", targets: ["llama"]),
    ],
    targets: [
        .binaryTarget(
            name: "llama",
            url: "https://github.com/ggml-org/llama.cpp/releases/download/b12973/llama-b12973-xcframework.zip",
            checksum: "227ba8a4615b0804f439103f8807853e2287ba9093bd0985ca6618a5f0e2ad4c"
        ),
    ]
)
