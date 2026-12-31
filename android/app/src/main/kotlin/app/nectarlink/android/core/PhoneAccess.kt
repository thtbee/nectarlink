// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.content.Context
import android.provider.Settings
import app.nectarlink.android.calls.PhoneCalls
import app.nectarlink.android.companion.PcCompanion
import app.nectarlink.android.contacts.PhoneContacts
import app.nectarlink.android.diag.Crashes
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.mirror.InputService
import app.nectarlink.android.notifications.NotificationListener
import app.nectarlink.android.photos.RecentPhotos
import app.nectarlink.android.sms.PhoneSms
import app.nectarlink.android.storage.PhoneStorage
import app.nectarlink.android.toggles.PhoneToggles
import app.nectarlink.services.client.NectarlinkServiceContract

/**
 * What the phone allows NectarLink now, as the app's screens show it. [read] is the only
 * reader, so a start and every later look see the same list. Each field is the one of the
 * same name in [CoreState].
 */
internal data class PhoneAccess(
    val notificationAccess: Boolean,
    val backgroundUnrestricted: Boolean,
    val closedOften: Boolean,
    val companionAssociated: Boolean,
    val photoAccess: Boolean,
    val photoPartialAccess: Boolean,
    val callAccess: Boolean,
    val contactsAccess: Boolean,
    val smsAccess: Boolean,
    val overlayAccess: Boolean,
    val inputAccess: Boolean,
    val assistBlocked: Boolean,
    val harmonyNext: Boolean,
    val elevated: Boolean,
    val romServiceAvailable: Boolean,
    val romServiceCapabilities: Long,
    val dndAccess: Boolean,
    val writeSettingsAccess: Boolean,
    val storageAllFilesAccess: Boolean,
    val storageSafFolders: List<String>,
    val localNetwork: Boolean,
) {
    companion object {
        /** Asks Android for each; off the main thread. */
        fun read(context: Context): PhoneAccess = PhoneAccess(
            notificationAccess = NotificationListener.hasAccess(context),
            backgroundUnrestricted = BackgroundAccess.isUnrestricted(context),
            closedOften = BackgroundAccess.oemGuideResId() != null && Crashes.closedOften(context),
            companionAssociated = PcCompanion.isAssociated(context),
            photoAccess = RecentPhotos.hasAccess(context),
            photoPartialAccess = RecentPhotos.hasPartialAccess(context),
            callAccess = PhoneCalls.hasAll(context),
            contactsAccess = PhoneContacts.canRead(context),
            smsAccess = PhoneSms.hasAll(context),
            overlayAccess = Settings.canDrawOverlays(context),
            inputAccess = InputService.running ||
                Elevated.hasCapability(NectarlinkServiceContract.CAP_INPUT_INJECTION) ||
                InputService.enabled(context),
            assistBlocked = HarmonyOs.assistBlocked(context),
            harmonyNext = HarmonyOs.isNext,
            elevated = Elevated.helperRunning,
            romServiceAvailable = Elevated.romServiceActive,
            romServiceCapabilities = Elevated.romServiceCapabilities,
            dndAccess = PhoneToggles.hasDndAccess(context),
            writeSettingsAccess = PhoneToggles.hasWriteSettings(context),
            storageAllFilesAccess = PhoneStorage.hasAllFilesAccess(context),
            storageSafFolders = PhoneStorage.safFolders(context).map { it.name },
            localNetwork = LocalNetwork.granted(context),
        )
    }
}

/** The state with what the phone allows now. */
internal fun CoreState.withAccess(access: PhoneAccess): CoreState = copy(
    notificationAccess = access.notificationAccess,
    backgroundUnrestricted = access.backgroundUnrestricted,
    closedOften = access.closedOften,
    companionAssociated = access.companionAssociated,
    photoAccess = access.photoAccess,
    photoPartialAccess = access.photoPartialAccess,
    callAccess = access.callAccess,
    contactsAccess = access.contactsAccess,
    smsAccess = access.smsAccess,
    overlayAccess = access.overlayAccess,
    inputAccess = access.inputAccess,
    assistBlocked = access.assistBlocked,
    harmonyNext = access.harmonyNext,
    elevated = access.elevated,
    romServiceAvailable = access.romServiceAvailable,
    romServiceCapabilities = access.romServiceCapabilities,
    // Allowed now, or never possible here: nothing to ask the user for.
    remoteInputRequested = if (access.inputAccess || access.assistBlocked) false else remoteInputRequested,
    dndAccess = access.dndAccess,
    writeSettingsAccess = access.writeSettingsAccess,
    storageAllFilesAccess = access.storageAllFilesAccess,
    storageSafFolders = access.storageSafFolders,
    localNetwork = access.localNetwork,
)
