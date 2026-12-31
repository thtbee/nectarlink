// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.android.BuildConfig

/** Capabilities that depend on the build and Android's version; kept apart from Android so they can be tested. */
internal object StoreCapabilities {
    /** Bulk history and attachments (#755) and all contacts (#1591), independent of live texts, calls and contacts. */
    fun backup(store: String = BuildConfig.STORE): Boolean = store == "github"

    /** Android 11, which brought `MediaStore.createTrashRequest`. */
    const val TRASH_REQUEST_SDK = 30

    /** Android 15, which hides sensitive notifications (one-time codes) from listeners without an app op. */
    const val SENSITIVE_HIDDEN_SDK = 35

    /**
     * `photos.delete.ask`: the Play build moves photos a PC deletes to the
     * trash only after Android asks on the phone, which needs Android's trash
     * request. Below Android 11 nothing would ask, so the PC isn't told to
     * look at the phone. [wholePhotos]: the phone may read photos and the place
     * they were taken; without the place, a PC's Move would trash the only
     * whole one, and it moves nothing without this.
     */
    fun photosDeleteAsk(wholePhotos: Boolean, play: Boolean, sdk: Int): Boolean =
        wholePhotos && play && sdk >= TRASH_REQUEST_SDK

    /**
     * `notify.sensitive`: the listener gets the notifications Android hides
     * as sensitive ([readsSensitive]). The Play build never grants the app op
     * that shows them from Android 15 on, and doesn't offer one a GitHub
     * build granted before it was installed over it; below Android 15 nothing
     * is hidden, so it's offered there as everywhere.
     */
    fun notifySensitive(notificationAccess: Boolean, readsSensitive: Boolean, play: Boolean, sdk: Int): Boolean =
        notificationAccess && readsSensitive && (!play || sdk < SENSITIVE_HIDDEN_SDK)
}
