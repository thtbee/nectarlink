// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "NectarLink",
    dependencies: [.package(url: "https://github.com/apple/swift-crypto.git", from: "3.0.0")],
    targets: [
        .target(name: "FFI_MODULE"),
        .target(name: "NectarlinkCore", dependencies: ["FFI_MODULE"]),
        .target(name: "Security"),
        .target(name: "os"),
        .target(name: "CryptoKit", dependencies: [.product(name: "Crypto", package: "swift-crypto")]),
        .target(name: "NectarlinkShared", dependencies: ["Security"]),
        .target(name: "NectarlinkDesign"),
        .target(
            name: "NectarLink",
            dependencies: ["NectarlinkCore", "NectarlinkShared", "NectarlinkDesign", "os", "CryptoKit", "Security"],
            swiftSettings: [.define("DEBUG")]
        ),
        .testTarget(name: "AppTests", dependencies: ["NectarLink", "NectarlinkCore", "NectarlinkShared", "Security", "CryptoKit"]),
    ],
    swiftLanguageModes: [.v6]
)
