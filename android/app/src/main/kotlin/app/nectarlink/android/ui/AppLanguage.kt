// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import android.app.LocaleManager
import android.content.Context
import android.content.res.Configuration
import android.os.Build
import android.os.LocaleList
import androidx.annotation.RequiresApi
import java.util.Locale

/**
 * The app's own language, kept by Android (13 and newer) as the per-app language: it shows
 * in the system's App languages screen too, and applies everywhere the app shows text,
 * notifications and background services included. Older Android follows the phone.
 */
object AppLanguage {
    /** The languages the app speaks, as BCP 47 tags, each named in its own language. */
    val languages: List<Pair<String, String>> = listOf(
        "en" to "English",
        "de" to "Deutsch",
        "ja" to "日本語",
        "zh-CN" to "简体中文",
        "zh-TW" to "繁體中文",
        "tr" to "Türkçe",
        "pt-BR" to "Português (Brasil)",
        "vi" to "Tiếng Việt",
        "es" to "Español",
        "ru" to "Русский",
        "pl" to "Polski",
        "uk" to "Українська",
        "id" to "Bahasa Indonesia",
        "ko" to "한국어",
        "ar" to "العربية",
        "fr" to "Français",
        "fa" to "فارسی",
    )

    /** Whether the phone lets the app pick its own language. */
    val supported: Boolean
        get() = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU

    /** Whether the app is in a language of its own that's written from right to left. */
    fun readsRightToLeft(configuration: Configuration): Boolean =
        !configuration.locales.isEmpty && readsRightToLeft(configuration.locales[0].language)

    internal fun readsRightToLeft(language: String): Boolean = language == "ar" || language == "fa"

    /** The picked language's tag, or "" to follow the phone. */
    @RequiresApi(Build.VERSION_CODES.TIRAMISU)
    fun current(context: Context): String {
        val locales = context.getSystemService(LocaleManager::class.java)?.applicationLocales ?: return ""
        return if (locales.isEmpty) "" else normalize(locales[0].toLanguageTag())
    }

    /** Switches to [tag] ("" for the phone's). Android restarts the open screens in it. */
    @RequiresApi(Build.VERSION_CODES.TIRAMISU)
    fun set(context: Context, tag: String) {
        val manager = context.getSystemService(LocaleManager::class.java) ?: return
        manager.applicationLocales = if (tag.isEmpty()) LocaleList.getEmptyLocaleList() else LocaleList.forLanguageTags(tag)
    }

    /**
     * One of [languages]' tags for [tag], or "" when the app doesn't speak it. Android may
     * hand back a fuller tag ("zh-Hans-CN") than the one set.
     */
    internal fun normalize(tag: String): String {
        languages.firstOrNull { it.first.equals(tag, ignoreCase = true) }?.let { return it.first }
        val lower = tag.lowercase(Locale.ROOT)
        val locale = Locale.forLanguageTag(tag)
        return when {
            lower.startsWith("zh") && ("hans" in lower || "-cn" in lower || "-sg" in lower) -> "zh-CN"
            // Traditional: Taiwan, Hong Kong, Macau, or written as Hant.
            lower.startsWith("zh") && ("hant" in lower || "-tw" in lower || "-hk" in lower || "-mo" in lower) -> "zh-TW"
            lower == "de" || lower.startsWith("de-") -> "de"
            lower == "en" || lower.startsWith("en-") -> "en"
            lower == "ja" || lower.startsWith("ja-") -> "ja"
            lower == "tr" || lower.startsWith("tr-") -> "tr"
            lower == "pt" || (locale.language.equals("pt", ignoreCase = true) && locale.country.equals("BR", ignoreCase = true)) -> "pt-BR"
            lower == "vi" || lower.startsWith("vi-") -> "vi"
            lower == "es" || lower.startsWith("es-") -> "es"
            lower == "ru" || lower.startsWith("ru-") -> "ru"
            lower == "pl" || lower.startsWith("pl-") -> "pl"
            lower == "uk" || lower.startsWith("uk-") -> "uk"
            // Android and older Java name Indonesian "in" as well as "id".
            lower == "id" || lower == "in" || lower.startsWith("id-") || lower.startsWith("in-") -> "id"
            lower == "ko" || lower.startsWith("ko-") -> "ko"
            lower == "ar" || lower.startsWith("ar-") -> "ar"
            lower == "fr" || lower.startsWith("fr-") -> "fr"
            lower == "fa" || lower.startsWith("fa-") -> "fa"
            else -> ""
        }
    }
}
