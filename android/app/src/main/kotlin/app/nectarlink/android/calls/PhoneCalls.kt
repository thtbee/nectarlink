// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.calls

import android.Manifest
import android.annotation.SuppressLint
import android.app.NotificationManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.database.ContentObserver
import android.database.Cursor
import android.graphics.Bitmap
import android.media.AudioManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.CallLog
import android.provider.ContactsContract
import android.telecom.PhoneAccount
import android.telecom.PhoneAccountHandle
import android.telecom.TelecomManager
import android.telephony.SubscriptionManager
import android.telephony.TelephonyManager
import android.util.Log
import android.view.KeyEvent
import androidx.core.content.ContextCompat
import androidx.core.content.edit
import app.nectarlink.android.contacts.PhoneContacts
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.core.Call
import app.nectarlink.core.CallCommand
import app.nectarlink.core.CallLogEntry
import app.nectarlink.core.CallPhase
import app.nectarlink.core.CallSim
import app.nectarlink.core.ReadFailure
import app.nectarlink.services.client.NectarlinkServiceContract
import java.io.ByteArrayOutputStream
import java.security.MessageDigest
import java.util.concurrent.Executors

/** One positive idle reading is enough unless the other service sees a live call. */
internal fun phoneIdle(state: Int?, inCall: Boolean?): Boolean =
    (state == TelephonyManager.CALL_STATE_IDLE || state == null && inCall == false) && inCall != true

/**
 * A stable SIM/calling-account ID within the protocol's 64-byte limit. Long
 * Android account IDs, and any with control characters (which a PC refuses),
 * are hashed, not truncated, so two accounts cannot collapse into one choice.
 */
internal fun simProtocolId(rawId: String): String {
    val bytes = rawId.toByteArray(Charsets.UTF_8)
    if (bytes.size <= PhoneCalls.MAX_ID_BYTES && rawId.none(Char::isISOControl)) return rawId
    val hex = MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }
    return "h" + hex.take(PhoneCalls.MAX_ID_BYTES - 1)
}

/**
 * The phone's calls, for PCs (docs/protocol/calls.md): follows the call
 * state while the app runs, answers, declines or silences a ringing
 * call when a PC asks, lists recent calls (`call.log`), and places calls
 * (`call.dial`). The call's audio stays on the phone.
 */
internal class PhoneCalls(
    context: Context,
    private val onChange: (Call) -> Unit,
    private val onLogChanged: () -> Unit = {},
) {
    private val context = context.applicationContext
    private val main = Handler(Looper.getMainLooper())
    /** Contact lookups and reports, in order, off the main thread. */
    private val worker = Executors.newSingleThreadExecutor()
    private var receiver: BroadcastReceiver? = null
    private var logObserver: ContentObserver? = null
    private val notifyLog = Runnable { onLogChanged() }

    /** The call in progress (changed on the main thread, read by PCs' requests). */
    @Volatile
    private var current: Tracked? = null

    /** Contacts found for the call in progress, by number (only touched on [worker]). */
    private val contacts = HashMap<String, Pair<String?, ByteArray?>>()

    /**
     * Whether Do Not Disturb kept the ringing call quiet, by its ID: a missed
     * call says the same as it rang (only touched on [worker]).
     */
    private var rangQuiet: Pair<String, Boolean?>? = null

    /** Number dialed from a PC, used when Android's OFFHOOK broadcast omits the number. */
    @Volatile
    private var lastDialed: Pair<String, Long>? = null

    internal data class Tracked(
        val id: String,
        val incoming: Boolean,
        var number: String?,
        var name: String? = null,
        @Volatile var answered: Boolean = false,
        /** Declined from a PC: not a missed call. */
        @Volatile var declined: Boolean = false,
        /** When it was answered (Unix ms). */
        var since: Long? = null,
        /** Started from [CallCompanion] without a telephony broadcast (for example, READ_PHONE_STATE not granted). */
        var fromCompanion: Boolean = false,
        /** Still ringing for the caller, with this phone's ringer silenced (the volume key, or a PC). */
        var silenced: Boolean = false,
    ) {
        fun decline(hangUp: () -> Boolean): Boolean {
            if (!hangUp()) return false
            if (!answered) declined = true
            return true
        }

        fun checkMissed() = incoming && !answered && !declined

        fun updateCaller(newNumber: String?, newName: String?): Boolean {
            if (newNumber != null && number != newNumber) {
                if (number != null) name = null
                number = newNumber
                if (newName != null) name = newName
                return true
            }
            if (newName == null || name == newName) return false
            name = newName
            return true
        }
    }

    /** Hears the ringtone stop while a call still rings (the volume key). */
    private val ringSilence = RingSilence(
        audio = context.applicationContext.getSystemService(AudioManager::class.java),
        main = main,
        stillRinging = { current?.let { it.incoming && !it.answered } == true },
        onSilenced = ::ringSilenced,
    )

    /**
     * This phone's ringer stopped for the ringing call while it still rings for the
     * caller: every PC is told, so they stop ringing too and keep the call (on the
     * main thread).
     */
    private fun ringSilenced() {
        val call = current ?: return
        if (!call.incoming || call.answered || call.silenced) return
        call.silenced = true
        report(call, CallPhase.RINGING)
    }

    fun start() {
        instance = this
        if (!canFollow(context)) {
            receiver?.let { runCatching { context.unregisterReceiver(it) } }
            receiver = null
        } else if (receiver == null) {
            receiver = object : BroadcastReceiver() {
                override fun onReceive(context: Context, intent: Intent) {
                    val state = intent.getStringExtra(TelephonyManager.EXTRA_STATE) ?: return
                    // Only sent with the call log permission; a second broadcast
                    // carries it when there is one.
                    @Suppress("DEPRECATION")
                    val number = intent.getStringExtra(TelephonyManager.EXTRA_INCOMING_NUMBER)
                    stateChanged(state, number?.takeIf { it.isNotBlank() })
                }
            }.also {
                ContextCompat.registerReceiver(
                    context,
                    it,
                    IntentFilter(TelephonyManager.ACTION_PHONE_STATE_CHANGED),
                    // A system broadcast: other apps can't send it here.
                    ContextCompat.RECEIVER_NOT_EXPORTED,
                )
            }
        }
        if (!canReadLog(context)) {
            logObserver?.let { runCatching { context.contentResolver.unregisterContentObserver(it) } }
            logObserver = null
            main.removeCallbacks(notifyLog)
        } else if (logObserver == null) {
            runCatching {
                logObserver = object : ContentObserver(main) {
                    override fun onChange(selfChange: Boolean) {
                        main.removeCallbacks(notifyLog)
                        main.postDelayed(notifyLog, LOG_SETTLE_MS)
                    }
                }.also {
                    context.contentResolver.registerContentObserver(CallLog.Calls.CONTENT_URI, true, it)
                }
            }.onFailure { Log.w(TAG, "couldn't watch call log: ${it.javaClass.name}") }
        }
    }

    fun stop() {
        receiver?.let { runCatching { context.unregisterReceiver(it) } }
        receiver = null
        logObserver?.let { runCatching { context.contentResolver.unregisterContentObserver(it) } }
        logObserver = null
        main.removeCallbacks(notifyLog)
        ringSilence.stop()
        current = null
        // The IDLE broadcast that would unmute it no longer arrives.
        restoreRinger()
    }

    private fun stateChanged(state: String, number: String?) {
        val call = current
        when (state) {
            TelephonyManager.EXTRA_STATE_RINGING -> when {
                call == null -> {
                    val tracked = Tracked(
                        id = System.currentTimeMillis().toString(),
                        incoming = true,
                        number = number ?: CallCompanion.number(),
                        name = CallCompanion.name(),
                    )
                    current = tracked
                    report(tracked, CallPhase.RINGING)
                    ringSilence.start()
                    // A screen turned off for PCs lights, so the call shows (#1424).
                    (context.applicationContext as? app.nectarlink.android.NectarlinkApplication)?.core?.lightScreenForAlert()
                }
                // The same call again, now with its number.
                call.number == null && number != null && !call.answered -> {
                    call.fromCompanion = false
                    call.number = number
                    report(call, CallPhase.RINGING)
                }
                else -> call.fromCompanion = false
            }
            TelephonyManager.EXTRA_STATE_OFFHOOK -> {
                ringSilence.stop()
                offHook(call, number)
            }
            TelephonyManager.EXTRA_STATE_IDLE -> if (call != null) {
                ringSilence.stop()
                current = null
                lastDialed = null
                restoreRinger()
                if (call.checkMissed()) {
                    // Missed, or turned down on the phone: the call log knows,
                    // once it's written.
                    main.postDelayed({ report(call, CallPhase.ENDED, missedCheck = true) }, LOG_DELAY_MS)
                } else {
                    report(call, CallPhase.ENDED)
                }
            }
        }
    }

    private fun offHook(call: Tracked?, number: String?) {
        when {
            call == null -> {
                // Calling out.
                val now = System.currentTimeMillis()
                val dialed = lastDialed?.takeIf { now - it.second < 15_000L }?.first
                // Android's broadcast never has the number of a call made on
                // the phone: the one dialed from a PC, or Telecom's.
                val outNumber = number ?: dialed ?: CallCompanion.number()
                val tracked = Tracked(
                    id = now.toString(),
                    incoming = false,
                    number = outNumber,
                    name = CallCompanion.name(),
                    answered = true,
                    since = now,
                )
                current = tracked
                report(tracked, CallPhase.ACTIVE)
            }
            !call.answered -> {
                call.fromCompanion = false
                if (call.number == null && number != null) {
                    call.number = number
                }
                call.answered = true
                call.since = System.currentTimeMillis()
                report(call, CallPhase.ACTIVE)
            }
            else -> call.fromCompanion = false
        }
    }

    private fun report(call: Tracked, phase: CallPhase, missedCheck: Boolean = false) {
        // A snapshot: the call may change while this waits its turn.
        val number = call.number
        val fallbackName = call.name
        val incoming = call.incoming
        val since = call.since
        val silenced = call.silenced && phase == CallPhase.RINGING
        worker.execute { send(call.id, phase, incoming, number, fallbackName, since, missedCheck, silenced) }
    }

    private fun send(
        id: String,
        phase: CallPhase,
        incoming: Boolean,
        number: String?,
        fallbackName: String?,
        since: Long?,
        missedCheck: Boolean,
        silenced: Boolean,
    ) {
        // Every report carries the name (an answered call kept it before
        // only on the phone); looked up once per number while the call lasts.
        val (found, photo) = number?.let { contacts.getOrPut(it) { contact(it) } } ?: (null to null)
        val rawName = found ?: fallbackName ?: CallCompanion.name()
        val safeNumber = number?.let { truncateUtf8(it, MAX_NUMBER_BYTES) }?.takeIf { it.isNotEmpty() }
        val safeName = rawName?.let { truncateUtf8(it, MAX_TEXT_BYTES) }?.takeIf { it.isNotEmpty() }
        if (phase == CallPhase.ENDED) contacts.clear()
        val missed = missedCheck && wasMissed(id, number)
        val quiet = when {
            !incoming -> null
            phase == CallPhase.RINGING -> dndQuiet(number).also { rangQuiet = id to it }
            phase == CallPhase.ENDED && missed -> rangQuiet?.takeIf { it.first == id }?.second ?: dndQuiet(number)
            else -> null
        }
        if (phase == CallPhase.ENDED) rangQuiet = null
        onChange(
            Call(
                id = truncateUtf8(id, MAX_ID_BYTES),
                state = phase,
                incoming = incoming,
                number = safeNumber,
                name = safeName,
                photo = photo.takeIf { phase == CallPhase.RINGING || (!incoming && phase == CallPhase.ACTIVE) },
                missed = missed,
                since = since.takeIf { phase == CallPhase.ACTIVE },
                controls = if (phase == CallPhase.ACTIVE) CallCompanion.controls() else null,
                quiet = quiet,
                silenced = silenced,
            ),
        )
    }

    /**
     * Whether Do Not Disturb keeps a call from [number] from ringing, as
     * Android decides it (#1058); null when it can't be told. Off the main
     * thread: Android looks the number up in the contacts.
     */
    @SuppressLint("MissingPermission")
    private fun dndQuiet(number: String?): Boolean? = runCatching<Boolean?> {
        val manager = context.getSystemService(NotificationManager::class.java) ?: return@runCatching null
        val filter = manager.currentInterruptionFilter
        if (filter == NotificationManager.INTERRUPTION_FILTER_ALL) return@runCatching false
        // Android 13+ answers for the number itself, with every rule the
        // user set; it needs notification access or the contacts.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && number != null &&
            (hasNotificationAccess() || granted(context, Manifest.permission.READ_CONTACTS))
        ) {
            return@runCatching !manager.matchesCallFilter(Uri.fromParts(PhoneAccount.SCHEME_TEL, number, null))
        }
        val policy = manager.notificationPolicy
        val (contact, starred) = number?.let(::contactKind) ?: (false to false)
        CallDnd.quietByPolicy(
            filter,
            policy.priorityCategories,
            policy.priorityCallSenders,
            contact = contact,
            starred = starred,
            repeatCaller = number != null && calledRecently(number),
        )
    }.getOrElse {
        Log.i(TAG, "can't tell what Do Not Disturb does with a call: ${it.javaClass.name}")
        null
    }

    /** Whether [number] is a contact, and a starred one. */
    private fun contactKind(number: String): Pair<Boolean, Boolean> {
        if (!granted(context, Manifest.permission.READ_CONTACTS)) return false to false
        val uri = Uri.withAppendedPath(ContactsContract.PhoneLookup.CONTENT_FILTER_URI, Uri.encode(number))
        return context.contentResolver.query(uri, arrayOf(ContactsContract.PhoneLookup.STARRED), null, null, null)
            ?.use { cursor -> if (cursor.moveToFirst()) true to (cursor.getInt(0) == 1) else false to false }
            ?: (false to false)
    }

    /** Whether [number] called in the last 15 minutes: a repeat caller to Do Not Disturb. */
    @SuppressLint("MissingPermission")
    private fun calledRecently(number: String): Boolean {
        if (!granted(context, Manifest.permission.READ_CALL_LOG)) return false
        val since = System.currentTimeMillis() - CallDnd.REPEAT_CALLER_MS
        return context.contentResolver.query(
            CallLog.Calls.CONTENT_URI,
            arrayOf(CallLog.Calls.NUMBER),
            "${CallLog.Calls.DATE} > ? AND ${CallLog.Calls.TYPE} != ?",
            arrayOf(since.toString(), CallLog.Calls.OUTGOING_TYPE.toString()),
            "${CallLog.Calls.DATE} DESC",
        )?.use { cursor ->
            var found = false
            while (!found && cursor.moveToNext()) {
                found = cursor.getString(0)?.takeIf { it.isNotBlank() }?.let { sameNumber(number, it) } == true
            }
            found
        } ?: false
    }

    private fun hasNotificationAccess(): Boolean =
        androidx.core.app.NotificationManagerCompat.getEnabledListenerPackages(context).contains(context.packageName)

    /** The companion's mute, speaker or hold changed: PCs hear of it. */
    private fun resendActive() {
        main.post {
            current?.takeIf { it.answered }?.let { report(it, CallPhase.ACTIVE) }
        }
    }

    /** The companion observed a call state, number or caller display name change. */
    private fun onCompanionUpdate(state: Int?, number: String?, name: String?) {
        main.post {
            val call = current
            if (call != null) {
                if (call.fromCompanion && (state == null || state == android.telecom.Call.STATE_DISCONNECTED)) {
                    stateChanged(TelephonyManager.EXTRA_STATE_IDLE, null)
                    return@post
                }
                val updated = call.updateCaller(number, name)
                if (call.fromCompanion && !call.answered &&
                    (state == android.telecom.Call.STATE_ACTIVE || state == android.telecom.Call.STATE_HOLDING)
                ) {
                    call.answered = true
                    call.since = System.currentTimeMillis()
                    ringSilence.stop()
                    report(call, CallPhase.ACTIVE)
                    return@post
                }
                if (updated) {
                    report(call, if (call.answered) CallPhase.ACTIVE else CallPhase.RINGING)
                }
            } else {
                when (state) {
                    android.telecom.Call.STATE_RINGING -> {
                        val tracked = Tracked(
                            id = System.currentTimeMillis().toString(),
                            incoming = true,
                            number = number,
                            name = name,
                            fromCompanion = true,
                        )
                        current = tracked
                        report(tracked, CallPhase.RINGING)
                        ringSilence.start()
                    }
                    android.telecom.Call.STATE_ACTIVE, android.telecom.Call.STATE_HOLDING -> {
                        val now = System.currentTimeMillis()
                        val dialed = lastDialed?.takeIf { now - it.second < 15_000L }?.first
                        val tracked = Tracked(
                            id = now.toString(),
                            incoming = false,
                            number = number ?: dialed,
                            name = name,
                            answered = true,
                            since = now,
                            fromCompanion = true,
                        )
                        current = tracked
                        report(tracked, CallPhase.ACTIVE)
                    }
                }
            }
        }
    }

    /** The contact's name and photo for a number, when allowed and known. */
    private fun contact(number: String): Pair<String?, ByteArray?> {
        if (!granted(context, Manifest.permission.READ_CONTACTS)) return null to null
        return runCatching {
            val uri = Uri.withAppendedPath(ContactsContract.PhoneLookup.CONTENT_FILTER_URI, Uri.encode(number))
            val columns = arrayOf(ContactsContract.PhoneLookup.DISPLAY_NAME, ContactsContract.PhoneLookup.PHOTO_THUMBNAIL_URI)
            context.contentResolver.query(uri, columns, null, null, null)?.use { cursor ->
                if (!cursor.moveToFirst()) return@use null to null
                val photo = cursor.getString(1)?.let { photoBytes(Uri.parse(it)) }
                cursor.getString(0) to photo
            } ?: (null to null)
        }.getOrElse {
            Log.i(TAG, "no contact for a call: ${it.javaClass.name}")
            null to null
        }
    }

    /** A JPEG of at most 64 KB. */
    private fun photoBytes(uri: Uri): ByteArray? {
        val bitmap = app.nectarlink.android.contacts.ContactPhotoDecode.decode(
            context.contentResolver,
            uri,
            CALL_PHOTO_EDGE,
        ) ?: return null
        return try {
            generateSequence(90) { it - 15 }.takeWhile { it >= 45 }
                .map { quality -> ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.JPEG, quality, it) }.toByteArray() }
                .firstOrNull { it.size <= MAX_PHOTO_BYTES }
        } finally {
            bitmap.recycle()
        }
    }

    /** Whether the call that just ended is in the log as a missed one (not turned down or blocked). */
    @SuppressLint("MissingPermission")
    private fun wasMissed(id: String, number: String?): Boolean {
        if (!granted(context, Manifest.permission.READ_CALL_LOG)) return true
        val started = id.toLongOrNull() ?: 0L
        return runCatching {
            context.contentResolver.query(
                CallLog.Calls.CONTENT_URI.buildUpon().appendQueryParameter(CallLog.Calls.LIMIT_PARAM_KEY, "1").build(),
                arrayOf(CallLog.Calls.TYPE, CallLog.Calls.DATE, CallLog.Calls.NUMBER),
                null,
                null,
                "${CallLog.Calls.DATE} DESC",
            )?.use { cursor ->
                if (!cursor.moveToFirst()) return@use true
                val date = cursor.getLong(1)
                val loggedNumber = cursor.getString(2)
                if (started > 0L && date < started - 10_000L) return@use true
                if (number != null && !loggedNumber.isNullOrBlank() && !sameNumber(number, loggedNumber)) {
                    return@use true
                }
                cursor.getInt(0) == CallLog.Calls.MISSED_TYPE
            } ?: true
        }.getOrDefault(true)
    }

    private fun sameNumber(a: String, b: String): Boolean {
        val da = a.filter { it.isDigit() }.takeLast(9)
        val db = b.filter { it.isDigit() }.takeLast(9)
        return da.isNotEmpty() && da == db
    }

    /** Recover a missed IDLE without letting a slow system query end a newer call. */
    @SuppressLint("MissingPermission")
    @Suppress("DEPRECATION") // Aggregate call state, not just the default SIM.
    fun endCallIfIdle(id: String): Boolean {
        val call = current?.takeIf { it.id == id } ?: return false
        if (!canFollow(context)) return false
        val state = runCatching { context.getSystemService(TelephonyManager::class.java)?.callState }.getOrNull()
        val inCall = runCatching { context.getSystemService(TelecomManager::class.java)?.isInCall }.getOrNull()
        if (!phoneIdle(state, inCall)) return false
        return main.post {
            if (current === call) stateChanged(TelephonyManager.EXTRA_STATE_IDLE, null)
        }
    }

    /**
     * Runs what a PC asked; false if the phone couldn't. The companion
     * (when Telecom has bound it) controls the call itself; otherwise
     * Telecom answers and ends it, and in-call controls aren't there.
     */
    @SuppressLint("MissingPermission")
    fun command(id: String, command: CallCommand): Boolean {
        val call = current?.takeIf { it.id == id } ?: return false
        val done = runCatching {
            when (command) {
                CallCommand.Answer -> CallCompanion.answer() || telecom()?.let {
                    // Deprecated for dialer apps, which get the call directly;
                    // still how any other app answers one.
                    @Suppress("DEPRECATION")
                    it.acceptRingingCall()
                    true
                } == true
                CallCommand.Decline -> call.decline {
                    CallCompanion.hangUp() || hangUpWithTelecom()
                }
                CallCommand.Silence -> !call.answered && silenceRinger().also { silenced -> if (silenced) main.post(::ringSilenced) }
                is CallCommand.Mute -> CallCompanion.mute(command.on)
                is CallCommand.Speaker -> CallCompanion.speaker(command.on)
                is CallCommand.Hold -> CallCompanion.hold(command.on)
                is CallCommand.Dtmf -> command.digit.singleOrNull()?.let(CallCompanion::dtmf) ?: false
                is CallCommand.Volume -> {
                    context.getSystemService(AudioManager::class.java).adjustStreamVolume(
                        AudioManager.STREAM_VOICE_CALL,
                        if (command.up) AudioManager.ADJUST_RAISE else AudioManager.ADJUST_LOWER,
                        0,
                    )
                    true
                }
            }
        }.onFailure { Log.w(TAG, "a call action failed: ${it.javaClass.name}") }.getOrDefault(false)
        return done || (command == CallCommand.Decline && endCallIfIdle(id))
    }

    /**
     * Recent calls from the phone's call history (`call.log`). Throws [ReadFailure] when it can't
     * be read: an empty list would say there are none.
     */
    @SuppressLint("MissingPermission")
    fun callLog(before: Long?, limit: Int): List<CallLogEntry> {
        if (!canReadLog(context)) return emptyList()
        return try {
            val resolver = context.contentResolver
            val contactsAllowed = granted(context, Manifest.permission.READ_CONTACTS)
            val contactCache = HashMap<String, Pair<String?, ByteArray?>>()
            fun lookupContact(number: String, cachedName: String?, cachedPhotoUri: String?): Pair<String?, ByteArray?> =
                contactCache.getOrPut(number) {
                    var name = cachedName?.trim()?.takeIf { it.isNotEmpty() }
                    var photoUri = cachedPhotoUri?.trim()?.takeIf { it.isNotEmpty() }
                    if ((name == null || photoUri == null) && contactsAllowed) {
                        runCatching {
                            val uri = Uri.withAppendedPath(ContactsContract.PhoneLookup.CONTENT_FILTER_URI, Uri.encode(number))
                            val cols = arrayOf(
                                ContactsContract.PhoneLookup.DISPLAY_NAME,
                                ContactsContract.PhoneLookup.PHOTO_THUMBNAIL_URI,
                            )
                            resolver.query(uri, cols, null, null, null)?.use { c: Cursor ->
                                if (c.moveToFirst()) {
                                    if (name == null) name = c.getString(0)?.trim()?.takeIf { it.isNotEmpty() }
                                    if (photoUri == null) photoUri = c.getString(1)?.trim()?.takeIf { it.isNotEmpty() }
                                }
                            }
                        }
                    }
                    val photo = photoUri?.let(Uri::parse)?.let { PhoneContacts.smallPhoto(resolver, it) }
                    name to photo
                }

            val columns = arrayOf(
                CallLog.Calls._ID,
                CallLog.Calls.NUMBER,
                CallLog.Calls.CACHED_NAME,
                CallLog.Calls.TYPE,
                CallLog.Calls.DATE,
                CallLog.Calls.DURATION,
                CallLog.Calls.CACHED_PHOTO_URI,
            )
            val (selection, args) = if (before == null) {
                null to null
            } else {
                "${CallLog.Calls.DATE} < ?" to arrayOf(before.toString())
            }
            val max = limit.coerceIn(1, MAX_LOG_PAGE)
            val found = resolver.query(CallLog.Calls.CONTENT_URI, columns, selection, args, "${CallLog.Calls.DATE} DESC")
            (found ?: throw ReadFailure.Failed("no answer")).use { c ->
                buildList {
                    while (size < max && c.moveToNext()) {
                        // Withheld numbers come through empty, and the protocol carries them
                        // that way: they're still calls in the log.
                        val number = c.getString(1)?.trim().orEmpty()
                        val direction = when (c.getInt(3)) {
                            CallLog.Calls.OUTGOING_TYPE -> "outgoing"
                            CallLog.Calls.MISSED_TYPE -> "missed"
                            CallLog.Calls.REJECTED_TYPE, CallLog.Calls.BLOCKED_TYPE -> "rejected"
                            else -> "incoming"
                        }
                        val (name, photo) = lookupContact(number, c.getString(2), c.getString(6))
                        add(
                            CallLogEntry(
                                id = c.getLong(0).toString(),
                                number = number,
                                name = name,
                                direction = direction,
                                date = c.getLong(4),
                                duration = c.getLong(5).coerceIn(0L, UInt.MAX_VALUE.toLong()).toUInt(),
                                photo = photo,
                            ),
                        )
                    }
                }
            }
        } catch (e: Exception) {
            Log.w(TAG, "can't read call log: ${e.javaClass.name}")
            throw e as? ReadFailure ?: ReadFailure.Failed(e.javaClass.name)
        }
    }

    /**
     * Places a call (`TelecomManager.placeCall` / `Intent.ACTION_CALL` when
     * `CALL_PHONE` is granted), or falls back to opening the dialer with the
     * number pre-filled (`Intent.ACTION_DIAL`).
     */
    @SuppressLint("MissingPermission")
    fun dial(number: String): Boolean = dial(number, null)

    /**
     * The SIMs (and calling apps) this phone calls with (#112), so a PC can
     * pick one rather than leave Android asking on the phone. Each is named
     * by its slot and carrier where Android says ("SIM 1 · Airtel").
     */
    @SuppressLint("MissingPermission")
    fun sims(): List<CallSim> {
        if (!canListSims(context)) return emptyList()
        return runCatching {
            val tm = context.getSystemService(TelecomManager::class.java) ?: return emptyList()
            val default = tm.getDefaultOutgoingPhoneAccount(PhoneAccount.SCHEME_TEL)
            tm.callCapablePhoneAccounts.mapNotNull { handle ->
                val rawId = handle.id?.trim().orEmpty()
                if (rawId.isEmpty()) return@mapNotNull null
                CallSim(id = simProtocolId(rawId), label = simLabel(tm, handle), isDefault = handle == default)
            }.let { sims ->
                // The calling apps fit within what a PC takes, after the SIMs.
                val apps = AppDial.choices(context)
                sims.take(MAX_SIMS - apps.size) + apps
            }
        }.getOrElse {
            Log.w(TAG, "can't list the SIMs: ${it.javaClass.name}")
            emptyList()
        }
    }

    /** Places a call to [number] on the SIM [sim] (an id from [sims]), or on the default when it's gone. */
    @SuppressLint("MissingPermission")
    fun dialOn(number: String, sim: String): Boolean {
        // A calling app the PC picked (#434), not a SIM; the default SIM
        // once that app is gone, as for a SIM that's gone.
        if (sim.startsWith(AppDial.PREFIX)) {
            return if (AppDial.available(context, sim)) AppDial.dial(context, number, sim) else dial(number, null)
        }
        val handle = if (canListSims(context)) {
            runCatching {
                context.getSystemService(TelecomManager::class.java)?.callCapablePhoneAccounts?.firstOrNull {
                    val rawId = it.id?.trim().orEmpty()
                    rawId == sim || simProtocolId(rawId) == sim
                }
            }.getOrNull()
        } else {
            null
        }
        return dial(number, handle)
    }

    /**
     * "SIM 1 · Orange": the slot, and the name the SIM has in the phone's
     * settings. That comes from the SIM's subscription, not its phone account:
     * reading an account needs Read phone numbers on newer Android (#334),
     * which the app doesn't ask for, so it's only a fallback for accounts
     * without a SIM, like a calling app's.
     */
    @SuppressLint("MissingPermission")
    private fun simLabel(tm: TelecomManager, handle: PhoneAccountHandle): String {
        val info = runCatching {
            val subId = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                context.getSystemService(TelephonyManager::class.java)?.getSubscriptionId(handle)
            } else {
                handle.id.toIntOrNull()
            } ?: return@runCatching null
            context.getSystemService(SubscriptionManager::class.java)?.getActiveSubscriptionInfo(subId)
        }.getOrNull()
        val slot = info?.simSlotIndex?.takeIf { it >= 0 }?.plus(1)
        val account = if (info == null) {
            runCatching { tm.getPhoneAccount(handle)?.label?.toString() }.getOrNull()
        } else {
            null
        }
        val label = simLabelOf(
            slot,
            info?.displayName?.toString(),
            info?.carrierName?.toString() ?: account,
            handle.id?.trim().orEmpty(),
        ).take(MAX_SIM_LABEL)
        return truncateUtf8(label, MAX_TEXT_BYTES)
    }

    @SuppressLint("MissingPermission")
    private fun dial(number: String, account: PhoneAccountHandle?): Boolean {
        val trimmed = number.trim()
        if (trimmed.isEmpty()) return false
        lastDialed = trimmed to System.currentTimeMillis()
        val uri = Uri.fromParts("tel", trimmed, null)
        // A code with * or # (call forwarding, USSD) runs the moment it's
        // dialled: it only goes into the dialer, for the phone's user to press.
        val code = trimmed.any { it == '*' || it == '#' }
        return runCatching {
            if (!code && granted(context, Manifest.permission.CALL_PHONE)) {
                val tm = context.getSystemService(TelecomManager::class.java)
                if (tm != null) {
                    try {
                        val extras = android.os.Bundle()
                        if (account != null) extras.putParcelable(TelecomManager.EXTRA_PHONE_ACCOUNT_HANDLE, account)
                        tm.placeCall(uri, extras)
                        return@runCatching true
                    } catch (_: SecurityException) {
                        // Fall back to the intents below if Telecom refused.
                    }
                }
                try {
                    val call = Intent(Intent.ACTION_CALL, uri).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    if (account != null) call.putExtra(TelecomManager.EXTRA_PHONE_ACCOUNT_HANDLE, account)
                    context.startActivity(call)
                    return@runCatching true
                } catch (_: SecurityException) {
                    // Fall back to the dialer below if the OS blocked direct calling.
                }
            }
            context.startActivity(Intent(Intent.ACTION_DIAL, uri).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            true
        }.getOrElse {
            Log.w(TAG, "couldn't dial a call: ${it.javaClass.name}")
            false
        }
    }

    /** Telecom, when the app may answer and end calls. */
    private fun telecom(): TelecomManager? =
        context.getSystemService(TelecomManager::class.java)?.takeIf { granted(context, Manifest.permission.ANSWER_PHONE_CALLS) }

    @SuppressLint("MissingPermission")
    private fun hangUpWithTelecom(): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.P) return false
        @Suppress("DEPRECATION")
        return telecom()?.endCall() == true
    }

    /**
     * Whether the ring stream is muted to silence a call. Kept on disk: if the
     * app is stopped before the call ends, the next start unmutes it instead
     * of leaving the phone silent for every call after.
     */
    private val prefs = context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
    private var mutedRinger: Boolean
        get() = prefs.getBoolean(MUTED_RINGER, false)
        set(value) = prefs.edit { putBoolean(MUTED_RINGER, value) }

    init {
        restoreRinger()
    }

    /**
     * Silences the ringing call's ringer for a PC, however this phone allows it:
     * Telecom's own silencing (for the phone app, or with the system's permission);
     * with Elevated, the volume key as if pressed on the phone, which Android takes
     * as "silence" while a call rings; else the ring stream muted for this call
     * (unmuted when it ends), which some phones allow only with Do Not Disturb access.
     */
    @SuppressLint("MissingPermission")
    private fun silenceRinger(): Boolean {
        val telecom = telecom()
        if (telecom != null) {
            try {
                telecom.silenceRinger()
                return true
            } catch (_: SecurityException) {
                // Only the phone app or the system may: the next way.
            }
        }
        if (Elevated.hasCapability(NectarlinkServiceContract.CAP_INPUT_INJECTION) &&
            Elevated.keyCode(KeyEvent.KEYCODE_VOLUME_DOWN, 0)
        ) {
            return true
        }
        return try {
            context.getSystemService(AudioManager::class.java).adjustStreamVolume(AudioManager.STREAM_RING, AudioManager.ADJUST_MUTE, 0)
            mutedRinger = true
            true
        } catch (e: SecurityException) {
            Log.i(TAG, "can't silence the ringer here: ${e.javaClass.name}")
            false
        }
    }

    private fun restoreRinger() {
        if (!mutedRinger) return
        mutedRinger = false
        runCatching {
            context.getSystemService(AudioManager::class.java).adjustStreamVolume(AudioManager.STREAM_RING, AudioManager.ADJUST_UNMUTE, 0)
        }
    }

    companion object {
        private const val PREFS = "phone_calls"
        private const val MUTED_RINGER = "muted_ringer"
        private const val TAG = "PhoneCalls"
        /** The protocol's limit for a label (`calls::MAX_TEXT_BYTES`), in characters to be safe. */
        private const val MAX_SIM_LABEL = 64
        internal const val MAX_ID_BYTES = 64
        /** SIMs and calling apps a PC takes in `call.sims`, at most (protocol `calls::MAX_SIMS`). */
        internal const val MAX_SIMS = 8
        internal const val MAX_NUMBER_BYTES = 256
        internal const val MAX_TEXT_BYTES = 256

        @Volatile private var instance: PhoneCalls? = null

        /** Telecom silenced the ringing call's ringer (the volume key, seen by the companion). */
        internal fun ringerSilenced() {
            instance?.let { calls -> calls.main.post(calls::ringSilenced) }
        }

        /** The companion's view of the call changed (mute, speaker, hold). */
        internal fun controlsChanged() {
            instance?.resendActive()
        }

        /** The companion observed a call state, number, or caller display name change. */
        internal fun companionUpdate(state: Int?, number: String?, name: String?) {
            instance?.onCompanionUpdate(state, number, name)
        }

        /** Truncates [text] on a code-point boundary so its UTF-8 encoding is at most [maxBytes]. */
        internal fun truncateUtf8(text: String, maxBytes: Int): String {
            if (text.toByteArray(Charsets.UTF_8).size <= maxBytes) return text
            var used = 0
            var i = 0
            while (i < text.length) {
                val cp = text.codePointAt(i)
                val bytes = when {
                    cp <= 0x7F -> 1
                    cp <= 0x7FF -> 2
                    cp <= 0xFFFF -> 3
                    else -> 4
                }
                if (used + bytes > maxBytes) break
                used += bytes
                i += Character.charCount(cp)
            }
            return text.substring(0, i)
        }
        private const val MAX_PHOTO_BYTES = 64 * 1024
        /** A caller photo is decoded near this many pixels, plenty for a call banner. */
        private const val CALL_PHOTO_EDGE = 512
        private const val MAX_LOG_PAGE = 100
        /** How long the call log takes to have the call that just ended. */
        private const val LOG_DELAY_MS = 1500L
        private const val LOG_SETTLE_MS = 500L

        /** Following calls, with numbers, contact names, answering, and calling. */
        private val required = arrayOf(
            Manifest.permission.READ_PHONE_STATE,
            Manifest.permission.READ_CALL_LOG,
            Manifest.permission.ANSWER_PHONE_CALLS,
            Manifest.permission.CALL_PHONE,
        )
        val permissions get() = required.copyOf()

        private fun granted(context: Context, permission: String) =
            ContextCompat.checkSelfPermission(context, permission) == PackageManager.PERMISSION_GRANTED

        /** Whether the app can follow calls at all. */
        fun canFollow(context: Context) = granted(context, Manifest.permission.READ_PHONE_STATE)

        /** Whether it can answer and decline them (declining needs Android 9). */
        fun canControl(context: Context) =
            canFollow(context) && granted(context, Manifest.permission.ANSWER_PHONE_CALLS)

        /** Whether it can read the phone's call history (`call.log`). */
        fun canReadLog(context: Context) = granted(context, Manifest.permission.READ_CALL_LOG)

        /** Whether it can place calls from a PC (`call.dial`). */
        fun canDial(context: Context) =
            context.packageManager.hasSystemFeature(PackageManager.FEATURE_TELEPHONY) &&
                (granted(context, Manifest.permission.CALL_PHONE) || canFollow(context))

        /**
         * "SIM 1 · Airtel": the slot, then the SIM's name, or the carrier's when
         * the SIM still has its default name ("SIM 1"), so the slot isn't said twice.
         */
        fun simLabelOf(slot: Int?, name: String?, carrier: String?, fallback: String): String {
            fun meaningful(text: String?) = text?.trim()?.takeIf {
                it.isNotEmpty() && !Regex("(?i)(sim|slot)\\s*\\d*").matches(it)
            }
            val shown = meaningful(name) ?: meaningful(carrier)
            return when {
                slot != null && shown != null -> "SIM $slot · $shown"
                slot != null -> "SIM $slot"
                shown != null -> shown
                else -> fallback
            }
        }

        /** Whether it can list its SIMs and call on the one a PC picks (`call.sims`). */
        fun canListSims(context: Context) =
            context.packageManager.hasSystemFeature(PackageManager.FEATURE_TELEPHONY) &&
                granted(context, Manifest.permission.CALL_PHONE) &&
                granted(context, Manifest.permission.READ_PHONE_STATE)

        /** Contact names are optional. */
        fun hasAll(context: Context) = required.all { granted(context, it) }
    }
}
