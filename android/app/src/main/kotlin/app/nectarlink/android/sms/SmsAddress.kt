// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.sms

import java.nio.charset.Charset

/**
 * A sender or recipient as the phone's message store holds it, sorted out for
 * showing on a PC and for finding the contact (#1198). Plain functions, so
 * they're unit-tested; the parts that need Android stay in [PhoneSms].
 */
internal object SmsAddress {
    /** What an address is, which decides how its contact is looked for. */
    enum class Kind {
        /** A phone number. */
        NUMBER,

        /** A short number, such as a business's or a carrier's ("72975"). */
        SHORT_CODE,

        /** An email address (texts from an email gateway). */
        EMAIL,

        /** A sender ID made of letters ("AMAZON", "VM-HDFCBK"): already a name. */
        NAME,

        /** Nothing usable. */
        EMPTY,
    }

    /** URI schemes some messaging apps keep an address with. */
    private val SCHEMES = listOf("tel:", "sip:", "sips:", "sms:", "smsto:", "mms:", "mmsto:")

    /** What the store uses for a sent MMS's own address, standing for nobody. */
    private const val ADDRESS_TOKEN = "insert-address-token"

    /** What a phone number may hold besides digits. */
    private const val NUMBER_PUNCTUATION = "+-(). /"

    /** Fewest digits of a full phone number; fewer is a short code. */
    private const val MIN_NUMBER_DIGITS = 7

    /**
     * [address] without the URI dressing some apps store it with: `tel:+1 555
     * 0100` and `sip:+15550100@ims.example;user=phone` are `+1 555 0100` and
     * `+15550100`. A real email address, and anything else, stays as it is;
     * the store's stand-in for nobody is empty.
     */
    fun clean(address: String?): String {
        var a = address?.trim().orEmpty()
        if (a.equals(ADDRESS_TOKEN, ignoreCase = true)) return ""
        val scheme = SCHEMES.firstOrNull { a.startsWith(it, ignoreCase = true) } ?: return a
        a = a.substring(scheme.length).substringBefore(';').substringBefore('?')
        // A SIP address's user part is the number when it is one; its domain is no part of it.
        if (scheme.startsWith("sip")) {
            val user = a.substringBefore('@')
            if (kind(user) == Kind.NUMBER || kind(user) == Kind.SHORT_CODE) a = user
        }
        return a.trim()
    }

    /** What [address] (already [clean]ed) is. */
    fun kind(address: String): Kind {
        val a = address.trim()
        if (a.isEmpty()) return Kind.EMPTY
        if ('@' in a) return Kind.EMAIL
        val digits = a.count { it in '0'..'9' }
        val numberLike = a.all { it in '0'..'9' || it in NUMBER_PUNCTUATION } && digits > 0
        return when {
            !numberLike -> Kind.NAME
            digits >= MIN_NUMBER_DIGITS -> Kind.NUMBER
            else -> Kind.SHORT_CODE
        }
    }

    /**
     * The forms of [address] to look its contact up by, each once, in order:
     * as stored, then in international form ([e164]) and the phone's national
     * form ([national]), since the store and the contact can each have the
     * number written differently ("+44 7700 900123" in one, "07700 900123" in
     * the other). A short code only as it is; a name or an email is no number.
     */
    fun lookupForms(address: String, e164: String?, national: String?): List<String> =
        when (kind(address)) {
            Kind.NUMBER -> listOf(address, e164, national)
            Kind.SHORT_CODE -> listOf(address)
            Kind.EMAIL, Kind.NAME, Kind.EMPTY -> emptyList()
        }.mapNotNull { it?.trim()?.takeIf(String::isNotEmpty) }.distinct()

    /**
     * The people of a conversation as their addresses: cleaned, without the
     * empty ones, and each once (one person can be stored as both
     * `+15550100` and `tel:+15550100`).
     */
    fun people(addresses: List<String?>): List<String> =
        addresses.map(::clean).filter { it.isNotEmpty() }.distinctBy(::sameKey)

    /** What two addresses of one person share: the number's last digits, or the text itself. */
    private fun sameKey(address: String): String = when (kind(address)) {
        Kind.NUMBER -> address.filter { it in '0'..'9' }.takeLast(MIN_NUMBER_DIGITS + 2)
        else -> address.lowercase()
    }

    /**
     * The character set an MMS text part is in, from its `chset` column (an
     * IANA MIBenum); UTF-8 when it doesn't say or names one Java lacks.
     */
    fun charsetOf(mib: Int?): Charset = when (mib) {
        3 -> Charsets.US_ASCII
        4 -> Charsets.ISO_8859_1
        1013 -> Charsets.UTF_16BE
        1014 -> Charsets.UTF_16LE
        1015 -> Charsets.UTF_16
        else -> Charsets.UTF_8
    }

    /** Whether an MMS part of type [mime] is its text ("text/plain", whatever the case or parameters). */
    fun isText(mime: String?): Boolean = baseType(mime) == "text/plain"

    /** Whether an MMS part of type [mime] is its layout (SMIL), which shows nothing by itself. */
    fun isLayout(mime: String?): Boolean = baseType(mime) == "application/smil"

    private fun baseType(mime: String?): String = mime.orEmpty().substringBefore(';').trim().lowercase()
}
