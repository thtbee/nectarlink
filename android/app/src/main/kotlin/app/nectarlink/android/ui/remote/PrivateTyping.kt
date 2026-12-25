// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import androidx.compose.runtime.Composable
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.platform.InterceptPlatformTextInput
import androidx.compose.ui.platform.PlatformTextInputMethodRequest

/**
 * Text fields in [content] type for a PC, which may be anything: a letter, a password. The
 * phone's keyboard still corrects it, but is asked not to learn from it.
 */
@OptIn(ExperimentalComposeUiApi::class)
@Composable
internal fun PrivateTyping(content: @Composable () -> Unit) {
    InterceptPlatformTextInput(
        interceptor = { request, next -> next.startInputMethod(NotLearned(request)) },
        content = content,
    )
}

/** [request], with the keyboard asked not to learn from what's typed. */
internal class NotLearned(private val request: PlatformTextInputMethodRequest) : PlatformTextInputMethodRequest {
    override fun createInputConnection(outAttributes: EditorInfo): InputConnection {
        val connection = request.createInputConnection(outAttributes)
        // After the field filled in its own.
        outAttributes.imeOptions = outAttributes.imeOptions or EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
        return connection
    }
}
