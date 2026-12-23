// swift-tools-version: 6.2
// SPDX-License-Identifier: GPL-3.0-or-later
import PackageDescription

let package = Package(
    name: "NectarlinkDesign",
    defaultLocalization: "en",
    platforms: [.iOS(.v26)],
    products: [.library(name: "NectarlinkDesign", targets: ["NectarlinkDesign"])],
    targets: [
        .target(
            name: "NectarlinkDesign",
            resources: [.copy("Fonts")],
            swiftSettings: [.swiftLanguageMode(.v6)]
        ),
    ]
)
