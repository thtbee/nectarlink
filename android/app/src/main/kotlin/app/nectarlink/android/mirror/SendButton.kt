// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.graphics.Rect
import android.view.accessibility.AccessibilityNodeInfo
import java.util.Locale

/**
 * Finds a chat app's Send button. Message boxes (WhatsApp, Telegram,
 * Messenger) take the keyboard's action without doing anything, so Enter
 * sends by pressing the button next to the box instead.
 */
internal object SendButton {
    /**
     * What a button the screen reader calls Send is labeled: in the app's
     * languages and a few more. Apps without ids (Telegram, Messenger) are
     * found only this way; the rest by [isSendId] too, whatever the language.
     */
    private val LABELS = setOf(
        "send", "send message", "senden", "nachricht senden", "enviar", "enviar mensaje", "enviar mensagem",
        "gönder", "gửi", "发送", "發送", "傳送", "送信", "보내기", "전송", "kirim", "wyślij",
        "отправить", "надіслати", "إرسال", "envoyer", "invia", "verzenden", "versturen", "שלח", "שליחה", "भेजें",
    )

    /**
     * Words in an id that say something other than the message is sent:
     * a voice note, a photo, money, a location, feedback, or a label such
     * as when it was sent. Enter must not press those.
     */
    private val OTHER_SENDS = setOf(
        "voice", "audio", "mic", "record", "recording", "photo", "image", "picture", "gallery", "camera",
        "video", "file", "attach", "attachment", "location", "money", "payment", "pay", "gift", "sticker",
        "gif", "emoji", "contact", "invite", "feedback", "report", "code", "otp", "again", "later",
        "schedule", "status", "time", "state", "error", "progress",
    )

    /** Where something is on the screen. */
    data class Box(val left: Int, val top: Int, val right: Int, val bottom: Int) {
        fun contains(other: Box): Boolean =
            left <= other.left && top <= other.top && right >= other.right && bottom >= other.bottom
    }

    /** One clickable node, as far as choosing it goes. */
    class Candidate(
        val id: String?,
        val label: String?,
        val enabled: Boolean,
        val bounds: Box,
    )

    fun isSendId(id: String?): Boolean {
        val name = id?.substringAfter(":id/", "")?.lowercase(Locale.ROOT) ?: return false
        val named = name == "send" || name.startsWith("send_") || name.endsWith("_send") ||
            name.contains("send_button") || name.contains("sendbutton")
        return named && name.split('_').none { it in OTHER_SENDS }
    }

    fun isSendLabel(label: String?): Boolean =
        label?.trim()?.lowercase(Locale.ROOT)?.let { it in LABELS } == true

    /**
     * The Send button for the box at [field], or null: enabled, named Send by
     * its id or label, beside the box (within twice its height) rather than
     * around it, and of those the closest to the box.
     */
    fun pick(field: Box, candidates: List<Candidate>): Candidate? {
        val reach = 2L * maxOf(field.bottom - field.top, 1)
        return candidates
            .filter { it.enabled && (isSendId(it.id) || isSendLabel(it.label)) && !it.bounds.contains(field) }
            .map { it to distance(field, it.bounds) }
            .filter { (_, gap) -> gap <= reach * reach }
            .minByOrNull { (_, gap) -> gap }
            ?.first
    }

    /** Gap between two rectangles, 0 when they touch or overlap. */
    private fun distance(a: Box, b: Box): Long {
        val dx = maxOf(0, maxOf(a.left - b.right, b.left - a.right)).toLong()
        val dy = maxOf(0, maxOf(a.top - b.bottom, b.top - a.bottom)).toLong()
        return dx * dx + dy * dy
    }

    /** Presses the Send button by the box [field]; false if there's none. */
    fun press(field: AccessibilityNodeInfo, root: AccessibilityNodeInfo?): Boolean =
        find(field, root)?.performAction(AccessibilityNodeInfo.ACTION_CLICK) == true

    /**
     * The Send button by the box [field]; null if there's none, or when it's a
     * password box, whose Enter is the keyboard's.
     */
    fun find(field: AccessibilityNodeInfo, root: AccessibilityNodeInfo?): AccessibilityNodeInfo? {
        if (root == null || field.isPassword) return null
        val nodes = ArrayList<AccessibilityNodeInfo>()
        val found = ArrayList<Candidate>()
        collect(root, nodes, found, depth = 0)
        val box = boxOf(field)
        val chosen = pick(box, found) ?: return null
        return nodes[found.indexOf(chosen)]
    }

    /**
     * Every node named like a button, with what a tap on it presses: itself,
     * or the clickable view around it (apps often label the icon inside).
     * Text boxes are left out: a box holding the word "Send" isn't a button.
     */
    private fun collect(
        node: AccessibilityNodeInfo?,
        nodes: MutableList<AccessibilityNodeInfo>,
        found: MutableList<Candidate>,
        depth: Int,
        clickable: AccessibilityNodeInfo? = null,
    ) {
        if (node == null || depth > MAX_DEPTH || nodes.size >= MAX_NODES || !node.isVisibleToUser) return
        val target = if (node.isClickable) node else clickable
        val label = node.contentDescription?.toString() ?: node.text?.toString()
        val named = !node.isEditable && (isSendId(node.viewIdResourceName) || isSendLabel(label))
        if (target != null && !target.isEditable && named) {
            nodes += target
            found += Candidate(node.viewIdResourceName, label, node.isEnabled && target.isEnabled, boxOf(target))
        }
        for (i in 0 until node.childCount) collect(node.getChild(i), nodes, found, depth + 1, target)
    }

    private fun boxOf(node: AccessibilityNodeInfo): Box {
        val r = Rect().also(node::getBoundsInScreen)
        return Box(r.left, r.top, r.right, r.bottom)
    }

    private const val MAX_DEPTH = 40
    private const val MAX_NODES = 400
}
