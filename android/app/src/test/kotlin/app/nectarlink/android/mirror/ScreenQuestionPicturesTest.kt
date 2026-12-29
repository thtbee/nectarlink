// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.app.Application
import android.app.Notification
import android.app.NotificationManager
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Rect
import android.os.SystemClock
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.TextView
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowDialog
import org.robolectric.shadows.ShadowLooper
import java.io.File

/**
 * The question and the sign, light and dark, in German and Arabic too. With NECTARLINK_PICTURES
 * set to a folder it saves each as a picture.
 */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35], qualifiers = "w393dp-h873dp-xhdpi")
@ConscryptMode(ConscryptMode.Mode.OFF)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ScreenQuestionPicturesTest {
    private val app = RuntimeEnvironment.getApplication()
    private val folder = System.getenv("NECTARLINK_PICTURES")?.let(::File)

    private fun save(view: View, name: String) {
        val picture = Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
        view.draw(Canvas(picture))
        val seen = (0 until picture.height step 3).flatMap { y -> (0 until picture.width step 3).map { x -> picture.getPixel(x, y) } }
        assertTrue(name, seen.toSet().size > 1)
        folder?.mkdirs()
        folder?.let { File(it, "$name.png").outputStream().use { out -> picture.compress(Bitmap.CompressFormat.PNG, 100, out) } }
    }

    /** Buttons that are cut or not in the picture. */
    private val hidden = mutableSetOf<String>()

    /** As the shade draws it when it's open: Android's own layout for it. */
    private fun shade(context: Activity, notification: Notification, night: Boolean): View {
        val width = (377 * context.resources.displayMetrics.density).toInt()
        val frame = FrameLayout(context)
        frame.setBackgroundColor(if (night) Color.rgb(0x2B, 0x29, 0x30) else Color.rgb(0xF7, 0xF2, 0xFA))
        // Here the phone's clock and the time since it started aren't the same time.
        notification.`when` = SystemClock.uptimeMillis() - 754_000
        val builder = Notification.Builder.recoverBuilder(context, notification)
        frame.addView((builder.createBigContentView() ?: builder.createContentView()).apply(context, frame))
        // In a window, as in the shade: only there it knows which way the language runs.
        context.setContentView(frame, ViewGroup.LayoutParams(width, ViewGroup.LayoutParams.WRAP_CONTENT))
        ShadowLooper.idleMainLooper()
        val title = notification.extras.getCharSequence(Notification.EXTRA_TITLE).toString()
        val texts = texts(frame)
        // Without a real screen, one line of Arabic or Persian starts scrolled out of its own view.
        texts.filter { it.maxLines == 1 && it.layout != null }.forEach { it.bringPointIntoView(0) }
        assertTrue("$title has room", texts.any { it.text.toString() == title && it.width > 0 && it.height > 0 })
        for (action in notification.actions) {
            val button = texts.single { it.text.toString() == action.title.toString() }
            val at = Rect(0, 0, button.width, button.height).also { it.offset(button.scrollX, 0) }.also { frame.offsetDescendantRectToMyCoords(button, it) }
            val cut = (0 until button.layout.lineCount).any { button.layout.getEllipsisCount(it) > 0 }
            val shown = button.layout.getLineRight(0) > button.scrollX && button.layout.getLineLeft(0) < button.scrollX + button.width
            if (cut || !shown || at.isEmpty || !Rect(0, 0, frame.width, frame.height).contains(at)) {
                hidden += "${button.text} in ${context.resources.configuration.locales[0]} at $at of ${frame.width}x${frame.height}, cut: $cut"
            }
        }
        return frame
    }

    private fun texts(view: View): List<TextView> = when (view) {
        is TextView -> listOf(view)
        is ViewGroup -> (0 until view.childCount).flatMap { texts(view.getChildAt(it)) }
        else -> emptyList()
    }

    private companion object {
        val LANGUAGES = listOf("en", "ar", "de", "es", "fa", "fr", "in", "ja", "ko", "pl", "pt-rBR", "ru", "tr", "uk", "vi", "zh-rCN", "zh-rTW")
    }

    @Test
    fun pictures() {
        shadowOf(app).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        val manager = app.getSystemService(NotificationManager::class.java)
        MirrorAsk.set(app, "pc", true)
        for (language in LANGUAGES) for (night in listOf(false, true)) {
            RuntimeEnvironment.setQualifiers("$language-w393dp-h873dp-${if (night) "night" else "notnight"}-xhdpi")
            val name = "$language-${if (night) "dark" else "light"}"
            for (audio in listOf(false, true)) {
                val request = MirrorRequest("pc", 1920, 60, 8_000_000, audio)
                val opened = request.toIntent(Intent()).putExtra("pcName", "Studio").putExtra(MirrorRequests.OPENED_UNASKED, true)
                val screen = Robolectric.buildActivity(MirrorConsentActivity::class.java, opened).setup()
                // Its yeses take a tap only after a moment.
                ShadowLooper.idleMainLooper(1, java.util.concurrent.TimeUnit.SECONDS)
                save((ShadowDialog.getLatestDialog() as AlertDialog).window!!.decorView, "$name-question${if (audio) "-sound" else ""}")
                screen.pause().stop().destroy()
            }
            val shows: Activity = Robolectric.buildActivity(Activity::class.java).setup().get()
            manager.cancelAll()
            assertTrue(MirrorRequests.ask(app, MirrorRequest("pc", 1920, 60, 8_000_000, false), "Studio", open = false))
            save(shade(shows, shadowOf(manager).allNotifications.single(), night), "$name-notification-question")
            val service = Robolectric.buildService(MirrorService::class.java).create().get()
            MirrorService.createChannel(app)
            val sign = MirrorService::class.java.getDeclaredMethod("notification", String::class.java, Boolean::class.javaPrimitiveType)
                .apply { isAccessible = true }.invoke(service, "Studio", false) as Notification
            save(shade(shows, sign, night), "$name-notification-sign")
        }
        MirrorAsk.set(app, "pc", false)
        assertEquals(emptySet<String>(), hidden)
    }
}
