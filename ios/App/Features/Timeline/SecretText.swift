// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation

/// Whether a text looks like something nobody else should read over a shoulder: a code, a
/// password, a key or a card number. Home, the Timeline and the clipboard history hide only this,
/// and show it on a tap. It's a guess for the eye, not a safeguard: other text just shows.
enum SecretText {
    static func looksSecret(_ text: String) -> Bool {
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !t.isEmpty, t.utf16.count <= maxLength else { return false }
        if privateKey.finds(in: t) || labelled.finds(in: t) { return true }
        if code.finds(in: t) || isCardNumber(t) { return true }
        if t.contains(where: \.isWhitespace) { return false }
        return token.finds(in: t) || looksLikePassword(t)
    }

    /// Longer than any key someone copies: a document, whatever is in it.
    private static let maxLength = 4_000

    private static let privateKey = Pattern("-----BEGIN [A-Z ]*PRIVATE KEY-----")

    /// "Password: …" and the like, in the languages the app speaks, or a message with a code in it.
    private static let labelled = Pattern(
        "(?i)(?:\\b(?:password|passcode|passphrase|passwort|kennwort|contraseña|clave|mot de passe|senha|hasło|şifre|parola|"
            + "kata sandi|mật khẩu|пароль|pin|otp|cvv|cvc|api[ _-]?key|secret)\\b|密码|密碼|パスワード|비밀번호|كلمة المرور)"
            + "\\s*(?:[:：=]\\s*\\S{4,}|(?:is|ist|es|est)\\s+(?=\\S*\\d)\\S{4,})"
    )

    /// A sign-in code by itself: "482913", "482-913", "G-482913".
    private static let code = Pattern("\\A(?:(?:[A-Z]{1,3}-)?[0-9]{6,8}|[0-9]{3}[- ][0-9]{3}|[0-9]{4}[- ][0-9]{4})\\z")

    /// Keys that say what they are by how they start, and a signed token's three parts.
    private static let token = Pattern(
        "\\A(?:(?:sk|pk|rk)[-_][\\w-]{16,}|gh[pousr]_\\w{20,}|github_pat_\\w{20,}|glpat-[\\w-]{16,}|xox[abprs]-[\\w-]{10,}|"
            + "AKIA[0-9A-Z]{16}|AIza[\\w-]{30,}|eyJ[\\w-]{8,}\\.[\\w-]{8,}\\.[\\w-]*)\\z"
    )

    /// 13 to 19 digits, in groups or not, whose last one checks the others as on a payment card.
    private static func isCardNumber(_ t: String) -> Bool {
        var digits: [Int] = []
        for byte in t.utf8 {
            switch byte {
            case 0x30...0x39: digits.append(Int(byte) - 0x30)
            case 0x20, 0x2D: continue
            default: return false
            }
        }
        guard (13...19).contains(digits.count), Set(digits).count > 1 else { return false }
        let sum = digits.reversed().enumerated().reduce(0) { sum, next in
            let doubled = next.offset % 2 == 0 ? next.element : next.element * 2
            return sum + (doubled > 9 ? doubled - 9 : doubled)
        }
        return sum % 10 == 0
    }

    /// Signs a link, a path, a file name, a mail address or a version is made of: they say nothing.
    private static let ordinarySigns = Set("-_./\\:,@#+()'’".unicodeScalars)

    /// One word made the way passwords are: letters, a digit and a sign together ("Passw0rd!"), or
    /// a long run that keeps switching between capitals, small letters and digits, as made up by a
    /// password manager.
    private static func looksLikePassword(_ t: String) -> Bool {
        let scalars = Array(t.unicodeScalars)
        guard (8...128).contains(scalars.count), !t.contains("://"),
              scalars.allSatisfy({ (33...126).contains($0.value) }) else { return false }
        let isLetter = scalars.map { ("a"..."z").contains($0) || ("A"..."Z").contains($0) }
        let isDigit = scalars.map { ("0"..."9").contains($0) }
        guard isLetter.contains(true), isDigit.contains(true) else { return false }
        // An address, a path or a file has its own shape.
        if let at = t.lastIndex(of: "@"), t[at...].contains(".") { return false }
        if t.contains("/") || t.contains("\\") { return false }
        let signs = scalars.indices.filter { !isLetter[$0] && !isDigit[$0] }
        if signs.contains(where: { !ordinarySigns.contains(scalars[$0]) }) { return true }
        guard scalars.count >= 12, signs.isEmpty else { return false }
        let isUpper = scalars.map { ("A"..."Z").contains($0) }
        guard isUpper.contains(true), scalars.contains(where: { ("a"..."z").contains($0) }) else { return false }
        let switches = scalars.indices.dropFirst().filter { isDigit[$0] != isDigit[$0 - 1] || isUpper[$0] != isUpper[$0 - 1] }.count
        return switches * 5 > scalars.count * 2
    }

    private struct Pattern: Sendable {
        private let regex: NSRegularExpression

        init(_ pattern: String) {
            // The patterns above are fixed; the tests run each of them.
            regex = try! NSRegularExpression(pattern: pattern)
        }

        func finds(in text: String) -> Bool {
            regex.firstMatch(in: text, range: NSRange(text.startIndex..., in: text)) != nil
        }
    }
}
