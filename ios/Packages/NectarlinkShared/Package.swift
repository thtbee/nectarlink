// swift-tools-version: 6.2
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import PackageDescription

let package = Package(
    name: "NectarlinkShared",
    platforms: [.iOS(.v26)],
    products: [.library(name: "NectarlinkShared", targets: ["NectarlinkShared"])],
    targets: [.target(name: "NectarlinkShared")],
    swiftLanguageModes: [.v6]
)
