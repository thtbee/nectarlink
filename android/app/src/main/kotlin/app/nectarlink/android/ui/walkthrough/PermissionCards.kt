// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.walkthrough

/** One card of setup's permissions step, as [afterAllow] sees it. */
internal data class PermissionCard(val id: String, val granted: Boolean)

/** What the permissions step does with the card on show. */
internal sealed interface AfterAllow {
    /** Nothing the user just allowed: the card stays. */
    data object Stay : AfterAllow

    /** Allowed, and nothing after it is left to allow: the card stays with its check. */
    data object Finished : AfterAllow

    /** Allowed: on to the card at [index]. */
    data class MoveTo(val index: Int) : AfterAllow
}

/**
 * Where the permissions step goes from the card at [shown]. It moves only once the card the
 * user tapped Allow on ([asked]) is granted in full and still on show: not for a granted card
 * they opened to look at or change, nor when another card's permission turns up granted. It
 * never goes back to one they passed over.
 */
internal fun afterAllow(cards: List<PermissionCard>, shown: Int, asked: String?): AfterAllow {
    val card = cards.getOrNull(shown) ?: return AfterAllow.Stay
    if (card.id != asked || !card.granted) return AfterAllow.Stay
    val next = (shown + 1..cards.lastIndex).firstOrNull { !cards[it].granted }
    return if (next == null) AfterAllow.Finished else AfterAllow.MoveTo(next)
}

/** What setup does after Android's notification prompt. */
internal enum class AfterNotificationPrompt { STAY, OPEN_ACCESS, OPEN_APP_SETTINGS }

/**
 * After Android's prompt to post notifications: [allowed], its notification access page is next,
 * unless it's on already ([access]). A no the user just gave is left at that. Where Android
 * didn't show the prompt any more ([unshown]), the tap still leads to what's missing.
 */
internal fun afterNotificationPrompt(allowed: Boolean, unshown: Boolean, access: Boolean): AfterNotificationPrompt = when {
    !allowed && !unshown -> AfterNotificationPrompt.STAY
    !access -> AfterNotificationPrompt.OPEN_ACCESS
    allowed -> AfterNotificationPrompt.STAY
    else -> AfterNotificationPrompt.OPEN_APP_SETTINGS
}

/** How long an allowed card shows its check before the next one comes. */
internal const val ALLOWED_SHOWN_MS = 700L
