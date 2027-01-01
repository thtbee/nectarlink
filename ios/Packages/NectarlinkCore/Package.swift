// swift-tools-version: 6.2
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import PackageDescription

// The Rust core and its Swift, both made by scripts/build-ios-core.sh: run it
// once before opening the project, and again when the core changes.
let package = Package(
    name: "NectarlinkCore",
    platforms: [.iOS("26.0")],
    products: [
        .library(name: "NectarlinkCore", targets: ["NectarlinkCore"])
    ],
    targets: [
        .binaryTarget(name: "NectarlinkCoreFFI", path: "NectarlinkCoreFFI.xcframework"),
        .target(
            name: "NectarlinkCore",
            dependencies: ["NectarlinkCoreFFI"],
            linkerSettings: [
                .linkedFramework("Network"),
                .linkedFramework("Security"),
                .linkedFramework("SystemConfiguration"),
                // The phone's DNS servers.
                .linkedLibrary("resolv"),
            ]
        ),
    ]
)
