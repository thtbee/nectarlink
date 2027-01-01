// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.clipboard

/**
 * Whether [text] looks like something nobody else should read over a shoulder: a code, a
 * password, a key or a card number. Home, the Timeline and the widget hide only this, and
 * show it on a tap. What an app marked as sensitive never gets this far (it isn't shared or
 * kept). It's a guess for the eye, not a safeguard: other text just shows.
 */
fun looksSecret(text: String): Boolean {
    val t = text.trim()
    // First: a PGP key is often longer than anything else looked at here.
    if (PRIVATE_KEY.containsMatchIn(t)) return true
    if (t.isEmpty() || t.length > MAX_LENGTH) return false
    if (LABELLED.containsMatchIn(t)) return true
    if (CODE.matches(t) || isCardNumber(t)) return true
    if (t.any { it.isWhitespace() }) return false
    if (TOKEN.matches(t)) return true
    return looksLikePassword(t)
}

/** Longer than any password or token someone copies: a document, whatever is in it. */
private const val MAX_LENGTH = 4_000

private val PRIVATE_KEY = Regex("-----BEGIN [A-Z ]*PRIVATE KEY(?: BLOCK)?-----")

/** "Password: …" and the like, in the languages the app speaks, or a message with a code in it. */
private val LABELLED = Regex(
    "(?i)(?:\\b(?:password|passcode|passphrase|passwort|kennwort|contraseña|clave|mot de passe|senha|hasło|şifre|parola|" +
        "kata sandi|mật khẩu|пароль|pin|otp|cvv|cvc|api[ _-]?key|secret)\\b|密码|密碼|パスワード|비밀번호|كلمة المرور)" +
        "\\s*(?:[:：=]\\s*\\S{4,}|(?:is|ist|es|est)\\s+(?=\\S*\\d)\\S{4,})",
)

/** A sign-in code by itself: "482913", "482-913", "G-482913". */
private val CODE = Regex("(?:[A-Z]{1,3}-)?\\d{6,8}|\\d{3}[- ]\\d{3}|\\d{4}[- ]\\d{4}")

/** Keys that say what they are by how they start, and a signed token's three parts. */
private val TOKEN = Regex(
    "(?:sk|pk|rk)[-_][\\w-]{16,}|gh[pousr]_\\w{20,}|github_pat_\\w{20,}|glpat-[\\w-]{16,}|xox[abprs]-[\\w-]{10,}|" +
        "AKIA[0-9A-Z]{16}|AIza[\\w-]{30,}|eyJ[\\w-]{8,}\\.[\\w-]{8,}\\.[\\w-]*",
)

/** 13 to 19 digits, in groups or not, whose last one checks the others as on a payment card. */
private fun isCardNumber(t: String): Boolean {
    if (t.any { !it.isAsciiDigit() && it != ' ' && it != '-' }) return false
    val digits = t.filter { it.isAsciiDigit() }
    if (digits.length !in 13..19 || digits.all { it == digits[0] }) return false
    val sum = digits.reversed().mapIndexed { i, c ->
        val d = c - '0'
        if (i % 2 == 0) d else (d * 2).let { if (it > 9) it - 9 else it }
    }.sum()
    return sum % 10 == 0
}

/** Signs a link, a path, a file name, a mail address or a version is made of: they say nothing. */
private const val ORDINARY_SIGNS = "-_./\\:,@#+()'’"

/**
 * One word made the way passwords are: letters, a digit and a sign together ("Passw0rd!"), or a
 * long run that keeps switching between capitals, small letters and digits, as made up by a
 * password manager.
 */
private fun looksLikePassword(t: String): Boolean {
    if (t.length !in 8..128 || "://" in t || t.any { it.code !in 33..126 }) return false
    val letters = t.any { it.isLetter() }
    val digits = t.any { it.isDigit() }
    if (!letters || !digits) return false
    // An address, a path or a file has its own shape.
    if ('@' in t && '.' in t.substringAfterLast('@')) return false
    if ('/' in t || '\\' in t) return false
    if (t.any { !it.isLetterOrDigit() && it !in ORDINARY_SIGNS }) return true
    if (t.length < 12 || t.any { !it.isLetterOrDigit() }) return false
    if (t.none { it.isUpperCase() } || t.none { it.isLowerCase() }) return false
    val switches = t.zipWithNext().count { (a, b) -> a.isDigit() != b.isDigit() || a.isUpperCase() != b.isUpperCase() }
    return switches * 5 > t.length * 2
}

private fun Char.isAsciiDigit(): Boolean = this in '0'..'9'
