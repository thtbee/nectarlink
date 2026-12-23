// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "NectarLink",
    targets: [
        .target(name: "FFI_MODULE"),
        .target(name: "NectarlinkCore", dependencies: ["FFI_MODULE"]),
        .target(name: "os"),
        .target(name: "NectarlinkShared"),
        .target(name: "NectarlinkDesign"),
        .target(
            name: "NectarLink",
            dependencies: ["NectarlinkCore", "NectarlinkShared", "NectarlinkDesign", "os"],
            swiftSettings: [.define("DEBUG")]
        ),
        .testTarget(name: "AppTests", dependencies: ["NectarLink", "NectarlinkCore", "NectarlinkShared"]),
    ],
    swiftLanguageModes: [.v6]
)
