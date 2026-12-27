// swift-tools-version:6.0
import PackageDescription

// Only for `swift test`: builds the parts of Cinder that need neither iOS nor llama.cpp,
// with stubs for those that do (Tests/Stubs), and tests them with a scripted transport
// (no server, no network). The app itself is
// built from project.yml.
let package = Package(
    name: "CinderCore",
    platforms: [.macOS(.v15), .iOS(.v18)],
    targets: [
        .target(name: "CinderCore", path: ".", exclude: [
            // Would be built as resources, with tools that only a Mac has.
            "Cinder/Resources",
        ], sources: [
            "Cinder/Engine/ChatTypes.swift",
            "Cinder/Remote/ComputerConnection.swift",
            "Cinder/Remote/HTTPTransport.swift",
            "Cinder/Remote/NoRedirects.swift",
            "Cinder/Remote/RemoteEngine.swift",
            "Cinder/Remote/RemoteGate.swift",
            "Cinder/Remote/RemoteKey.swift",
            "Cinder/Remote/RemoteProtocol.swift",
            "Cinder/Remote/RemoteTransport.swift",
            "Cinder/Store/AppSettings.swift",
            "Cinder/Store/ChatSession.swift",
            "Cinder/Store/FileIdentity.swift",
            "Tests/Stubs/DeviceStubs.swift",
            "Tests/Stubs/URLSessionBytes.swift",
        ]),
        .testTarget(name: "CinderCoreTests", dependencies: ["CinderCore"], path: "Tests/CinderCoreTests"),
    ],
    swiftLanguageModes: [.v5]
)
