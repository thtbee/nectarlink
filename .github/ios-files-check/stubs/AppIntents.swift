import Foundation
public struct LocalizedStringResource: ExpressibleByStringInterpolation, Sendable { public init(stringLiteral value: String) {} }
public protocol CustomLocalizedStringResourceConvertible { var localizedStringResource: LocalizedStringResource { get } }
