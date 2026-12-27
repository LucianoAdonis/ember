// swift-tools-version:6.0
import PackageDescription

// Only for `swift test`: builds the parts of Cinder that need neither iOS nor llama.cpp
// and tests them with a scripted transport (no server, no network). The app itself is
// built from project.yml.
let package = Package(
    name: "CinderCore",
    platforms: [.macOS(.v15), .iOS(.v18)],
    targets: [
        .target(name: "CinderCore", path: "Cinder", sources: [
            "Engine/ChatTypes.swift",
            "Store/AppSettings.swift",
            "Remote/RemoteEngine.swift",
            "Remote/RemoteGate.swift",
            "Remote/RemoteKey.swift",
            "Remote/RemoteProtocol.swift",
            "Remote/RemoteTransport.swift",
        ]),
        .testTarget(name: "CinderCoreTests", dependencies: ["CinderCore"], path: "Tests"),
    ],
    swiftLanguageModes: [.v5]
)
