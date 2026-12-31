// SPDX-License-Identifier: GPL-3.0-or-later
// Generated from docs/design/tokens.json by `cargo xtask tokens`. Do not edit.

/// A color preset for Bloom.
public enum NLSeed: String, CaseIterable, Codable, Sendable, Identifiable {
    case black
    case honey
    case lavender
    case ocean
    case sage

    public static let standard = NLSeed.honey

    public var id: String { rawValue }
}

/// One theme variant's colors, as 0xRRGGBB.
struct Palette: Equatable, Sendable {
    var primary: UInt32
    var onPrimary: UInt32
    var primaryContainer: UInt32
    var onPrimaryContainer: UInt32
    var secondaryContainer: UInt32
    var onSecondaryContainer: UInt32
    var surface: UInt32
    var surfaceContainerLow: UInt32
    var surfaceContainer: UInt32
    var surfaceContainerHigh: UInt32
    var surfaceContainerHighest: UInt32
    var onSurface: UInt32
    var onSurfaceVariant: UInt32
    var outline: UInt32
    var outlineVariant: UInt32
    var warning: UInt32
    var error: UInt32
    var onError: UInt32
}

/// A look's corner radii.
struct ShapeScale: Equatable, Sendable {
    var xs: Double
    var sm: Double
    var md: Double
    var lg: Double
    var xl: Double
    var full: Double
}

struct SpringValues: Equatable, Sendable {
    var stiffness: Double
    var damping: Double
}

enum Tokens {
    static func seedColor(_ seed: NLSeed) -> UInt32 {
        switch seed {
        case .black: 0x18181C
        case .honey: 0xB7791F
        case .lavender: 0x7E6AA8
        case .ocean: 0x3D7DA8
        case .sage: 0x5B8C5A
        }
    }

    static func bloomLight(_ seed: NLSeed) -> Palette {
        switch seed {
        case .black: Palette(
            primary: 0x18181C,
            onPrimary: 0xFFFFFF,
            primaryContainer: 0xDCDCE2,
            onPrimaryContainer: 0x141418,
            secondaryContainer: 0xE5E5EB,
            onSecondaryContainer: 0x18181C,
            surface: 0xFAFAFC,
            surfaceContainerLow: 0xF4F4F7,
            surfaceContainer: 0xEEEEF2,
            surfaceContainerHigh: 0xE7E7EC,
            surfaceContainerHighest: 0xE0E0E6,
            onSurface: 0x111114,
            onSurfaceVariant: 0x43434A,
            outline: 0x73737C,
            outlineVariant: 0xC7C7D0,
            warning: 0x7D5200,
            error: 0xBA1A1A,
            onError: 0xFFFFFF
        )
        case .honey: Palette(
            primary: 0x8A5100,
            onPrimary: 0xFFFFFF,
            primaryContainer: 0xFFDDB8,
            onPrimaryContainer: 0x2C1600,
            secondaryContainer: 0xF3E0CB,
            onSecondaryContainer: 0x261A0C,
            surface: 0xFFF8F3,
            surfaceContainerLow: 0xFBF2EB,
            surfaceContainer: 0xF5ECE4,
            surfaceContainerHigh: 0xEFE6DE,
            surfaceContainerHighest: 0xE9E1D9,
            onSurface: 0x1F1B16,
            onSurfaceVariant: 0x51453A,
            outline: 0x837468,
            outlineVariant: 0xD5C3B5,
            warning: 0x7D5200,
            error: 0xBA1A1A,
            onError: 0xFFFFFF
        )
        case .lavender: Palette(
            primary: 0x65558F,
            onPrimary: 0xFFFFFF,
            primaryContainer: 0xE9DDFF,
            onPrimaryContainer: 0x201047,
            secondaryContainer: 0xE8DEF8,
            onSecondaryContainer: 0x1D192B,
            surface: 0xFDF7FF,
            surfaceContainerLow: 0xF7F2FA,
            surfaceContainer: 0xF2ECF4,
            surfaceContainerHigh: 0xECE6EE,
            surfaceContainerHighest: 0xE6E0E9,
            onSurface: 0x1D1B20,
            onSurfaceVariant: 0x49454E,
            outline: 0x7A757F,
            outlineVariant: 0xCAC4CF,
            warning: 0x7D5200,
            error: 0xBA1A1A,
            onError: 0xFFFFFF
        )
        case .ocean: Palette(
            primary: 0x2F628C,
            onPrimary: 0xFFFFFF,
            primaryContainer: 0xCEE5FF,
            onPrimaryContainer: 0x001D33,
            secondaryContainer: 0xD5E4F7,
            onSecondaryContainer: 0x0E1D2A,
            surface: 0xF7F9FF,
            surfaceContainerLow: 0xF1F4FA,
            surfaceContainer: 0xECEEF4,
            surfaceContainerHigh: 0xE6E8EE,
            surfaceContainerHighest: 0xE0E2E8,
            onSurface: 0x181C20,
            onSurfaceVariant: 0x42474E,
            outline: 0x72777F,
            outlineVariant: 0xC2C7CF,
            warning: 0x7D5200,
            error: 0xBA1A1A,
            onError: 0xFFFFFF
        )
        case .sage: Palette(
            primary: 0x3B6939,
            onPrimary: 0xFFFFFF,
            primaryContainer: 0xBCF0B4,
            onPrimaryContainer: 0x002204,
            secondaryContainer: 0xD6E8CF,
            onSecondaryContainer: 0x111F0F,
            surface: 0xF7FBF1,
            surfaceContainerLow: 0xF1F5EB,
            surfaceContainer: 0xEBEFE5,
            surfaceContainerHigh: 0xE6E9E0,
            surfaceContainerHighest: 0xE0E4DA,
            onSurface: 0x191D17,
            onSurfaceVariant: 0x424940,
            outline: 0x72796F,
            outlineVariant: 0xC2C8BD,
            warning: 0x7D5200,
            error: 0xBA1A1A,
            onError: 0xFFFFFF
        )
        }
    }

    static func bloomDark(_ seed: NLSeed) -> Palette {
        switch seed {
        case .black: Palette(
            primary: 0xE2E2EA,
            onPrimary: 0x141418,
            primaryContainer: 0x2E2E36,
            onPrimaryContainer: 0xF0F0F5,
            secondaryContainer: 0x26262E,
            onSecondaryContainer: 0xE2E2EA,
            surface: 0x0A0A0C,
            surfaceContainerLow: 0x060608,
            surfaceContainer: 0x141418,
            surfaceContainerHigh: 0x1E1E24,
            surfaceContainerHighest: 0x282830,
            onSurface: 0xECECF0,
            onSurfaceVariant: 0xC2C2CA,
            outline: 0x8E8E98,
            outlineVariant: 0x3E3E48,
            warning: 0xF2C14E,
            error: 0xFFB4AB,
            onError: 0x690005
        )
        case .honey: Palette(
            primary: 0xFFB95F,
            onPrimary: 0x4A2800,
            primaryContainer: 0x693C00,
            onPrimaryContainer: 0xFFDDB8,
            secondaryContainer: 0x574330,
            onSecondaryContainer: 0xF3E0CB,
            surface: 0x17130E,
            surfaceContainerLow: 0x120E0A,
            surfaceContainer: 0x241F1A,
            surfaceContainerHigh: 0x2E2924,
            surfaceContainerHighest: 0x39342E,
            onSurface: 0xEBE1D9,
            onSurfaceVariant: 0xD5C3B5,
            outline: 0x9E8E81,
            outlineVariant: 0x51453A,
            warning: 0xF2C14E,
            error: 0xFFB4AB,
            onError: 0x690005
        )
        case .lavender: Palette(
            primary: 0xCFBDFE,
            onPrimary: 0x36275D,
            primaryContainer: 0x4D3D75,
            onPrimaryContainer: 0xE9DDFF,
            secondaryContainer: 0x4A4458,
            onSecondaryContainer: 0xE8DEF8,
            surface: 0x141218,
            surfaceContainerLow: 0x0F0D13,
            surfaceContainer: 0x211F24,
            surfaceContainerHigh: 0x2B292F,
            surfaceContainerHighest: 0x36343A,
            onSurface: 0xE6E0E9,
            onSurfaceVariant: 0xCAC4CF,
            outline: 0x948F99,
            outlineVariant: 0x49454E,
            warning: 0xF2C14E,
            error: 0xFFB4AB,
            onError: 0x690005
        )
        case .ocean: Palette(
            primary: 0x9BCBFB,
            onPrimary: 0x003354,
            primaryContainer: 0x0F4A73,
            onPrimaryContainer: 0xCEE5FF,
            secondaryContainer: 0x3B4858,
            onSecondaryContainer: 0xD5E4F7,
            surface: 0x101418,
            surfaceContainerLow: 0x0B0F13,
            surfaceContainer: 0x1C2024,
            surfaceContainerHigh: 0x262A2F,
            surfaceContainerHighest: 0x31353A,
            onSurface: 0xE0E2E8,
            onSurfaceVariant: 0xC2C7CF,
            outline: 0x8C9199,
            outlineVariant: 0x42474E,
            warning: 0xF2C14E,
            error: 0xFFB4AB,
            onError: 0x690005
        )
        case .sage: Palette(
            primary: 0xA1D39A,
            onPrimary: 0x0A390F,
            primaryContainer: 0x234F24,
            onPrimaryContainer: 0xBCF0B4,
            secondaryContainer: 0x3B4B38,
            onSecondaryContainer: 0xD6E8CF,
            surface: 0x10140F,
            surfaceContainerLow: 0x0C100B,
            surfaceContainer: 0x1D211B,
            surfaceContainerHigh: 0x272B25,
            surfaceContainerHighest: 0x32362F,
            onSurface: 0xE0E4DA,
            onSurfaceVariant: 0xC2C8BD,
            outline: 0x8C9388,
            outlineVariant: 0x424940,
            warning: 0xF2C14E,
            error: 0xFFB4AB,
            onError: 0x690005
        )
        }
    }

    static let graphitePaper = Palette(
        primary: 0x1A1918,
        onPrimary: 0xF5F2EB,
        primaryContainer: 0xE8E3D7,
        onPrimaryContainer: 0x1A1918,
        secondaryContainer: 0xE8E3D7,
        onSecondaryContainer: 0x1A1918,
        surface: 0xF5F2EB,
        surfaceContainerLow: 0xF1EDE4,
        surfaceContainer: 0xF5F2EB,
        surfaceContainerHigh: 0xEFEBE2,
        surfaceContainerHighest: 0xE8E3D7,
        onSurface: 0x1A1918,
        onSurfaceVariant: 0x5E5A54,
        outline: 0x4A4743,
        outlineVariant: 0xD5CFC2,
        warning: 0x705516,
        error: 0x9E2B25,
        onError: 0xF5F2EB
    )

    static let graphiteSlate = Palette(
        primary: 0xE8EAED,
        onPrimary: 0x0D0D0E,
        primaryContainer: 0x1A1A1D,
        onPrimaryContainer: 0xE8EAED,
        secondaryContainer: 0x1A1A1D,
        onSecondaryContainer: 0xE8EAED,
        surface: 0x0D0D0E,
        surfaceContainerLow: 0x0B0B0C,
        surfaceContainer: 0x0D0D0E,
        surfaceContainerHigh: 0x141416,
        surfaceContainerHighest: 0x1A1A1D,
        onSurface: 0xE8EAED,
        onSurfaceVariant: 0x9A9CA1,
        outline: 0x7E8084,
        outlineVariant: 0x26272A,
        warning: 0xE2C47A,
        error: 0xF0A39C,
        onError: 0x0D0D0E
    )

    static let bloomShape = ShapeScale(xs: 8, sm: 12, md: 16, lg: 20, xl: 28, full: 999)
    static let graphiteShape = ShapeScale(xs: 2, sm: 3, md: 4, lg: 4, xl: 6, full: 3)

    // Spacing between letters, in em (typography).
    static let displayTracking: Double = -0.02
    static let titleTracking: Double = -0.015
    static let codeTracking: Double = 0.14
    static let graphiteLabelTracking: Double = 0.12

    // Layout.
    static let screenPadding: Double = 16
    static let gutter: Double = 10

    // Motion: springs for movement, durations (in seconds) only for fades.
    static let springGentle = SpringValues(stiffness: 220, damping: 26)
    static let springStandard = SpringValues(stiffness: 380, damping: 30)
    static let springSnappy = SpringValues(stiffness: 620, damping: 34)
    static let fadeFast: Double = 0.12
    static let fadeNormal: Double = 0.2
    static let pressScale: Double = 0.97

    // Icon sizes.
    static let iconSmall: Double = 16
    static let iconMedium: Double = 20
    static let iconLarge: Double = 24
    static let iconHuge: Double = 40

    // The NectarLink mark: honey on any theme.
    static let markLight: UInt32 = 0x8A5100
    static let markDark: UInt32 = 0xFFB95F
}
