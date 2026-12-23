// swift-tools-version: 6.0
import PackageDescription

let stubs = ["Security", "os", "CryptoKit", "UniformTypeIdentifiers", "UIKit", "UserNotifications", "AppIntents", "Photos", "BackgroundTasks", "NectarlinkDesign"]
let package = Package(
    name: "NectarLink",
    dependencies: [.package(url: "https://github.com/apple/swift-crypto.git", from: "3.0.0")],
    targets: [
        .target(name: "FFI_MODULE"),
        .target(name: "NectarlinkCore", dependencies: ["FFI_MODULE"]),
        .target(name: "Security"), .target(name: "os"),
        .target(name: "CryptoKit", dependencies: [.product(name: "Crypto", package: "swift-crypto")]),
        .target(name: "UniformTypeIdentifiers"),
        .target(name: "UIKit", dependencies: ["UniformTypeIdentifiers"]),
        .target(name: "UserNotifications"), .target(name: "AppIntents"), .target(name: "Photos"), .target(name: "BackgroundTasks"),
        .target(name: "NectarlinkDesign"),
        .target(name: "NectarlinkShared", dependencies: ["Security", "UniformTypeIdentifiers", "UIKit"]),
        .target(
            name: "NectarLink",
            dependencies: ["NectarlinkCore", "NectarlinkShared"] + stubs.map { .byName(name: $0) },
            swiftSettings: [.define("DEBUG")]
        ),
        .testTarget(name: "AppTests", dependencies: ["NectarLink", "NectarlinkCore", "NectarlinkShared"] + stubs.map { .byName(name: $0) }),
    ],
    swiftLanguageModes: [.v6]
)
