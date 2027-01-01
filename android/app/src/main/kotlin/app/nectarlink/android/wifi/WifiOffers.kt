// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.wifi

import android.Manifest
import android.app.AlertDialog
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Bundle
import android.provider.Settings
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import androidx.core.text.BidiFormatter
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import androidx.lifecycle.lifecycleScope
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.clipboard.PhoneClipboard
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.mirror.PcInput
import app.nectarlink.android.notifications.ownGroup
import app.nectarlink.android.ui.finishOverlay
import app.nectarlink.android.ui.systemDialog
import app.nectarlink.core.WifiNetwork
import app.nectarlink.core.WifiOffer
import app.nectarlink.core.WifiOutcome
import app.nectarlink.core.WifiSecurity
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** A name in a sentence, keeping its own direction, so it can't move the words around it. */
internal fun apart(name: String): String = BidiFormatter.getInstance().unicodeWrap(name)

/**
 * A PC shares a Wi-Fi network (#1781): a notification to tap, and then Android's own window
 * to save it. The password is fetched only after the tap.
 */
internal object WifiOffers {
    private const val CHANNEL = "wifi_share"
    private const val TAG = "wifi_offer"
    private const val ANSWER_WITHIN_MS = 5 * 60 * 1000L
    const val EXTRA_PC = "wifi_pc"
    const val EXTRA_OFFER = "wifi_offer"

    /** The PC's name, when the screen opens by itself and asks first ([ask]). */
    const val EXTRA_FROM = "wifi_from"

    /** Shows [offer]; false if notifications are off. */
    fun show(context: Context, pcId: String, pcName: String, offer: WifiOffer): Boolean {
        val manager = context.getSystemService(NotificationManager::class.java) ?: return false
        manager.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.channel_wifi_share), NotificationManager.IMPORTANCE_HIGH),
        )
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED ||
            !manager.areNotificationsEnabled() ||
            manager.getNotificationChannel(CHANNEL)?.importance == NotificationManager.IMPORTANCE_NONE
        ) {
            return false
        }
        val from = from(context, pcName)
        fun builder(title: String) = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
        val save = PendingIntent.getActivity(
            context,
            pcId.hashCode(),
            about(context, WifiSaveActivity::class.java, pcId, offer.id).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val no = PendingIntent.getBroadcast(
            context,
            pcId.hashCode(),
            about(context, WifiNoReceiver::class.java, pcId, offer.id),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val text = listOfNotNull(
            context.getString(R.string.wifi_offer_text),
            context.getString(R.string.wifi_hidden).takeIf { offer.hidden },
        ).joinToString(" ")
        val notification = builder(context.getString(R.string.wifi_offer_title, from, apart(offer.name)))
            .setContentText(text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(text))
            .setContentIntent(save)
            .addAction(0, context.getString(R.string.wifi_save), save)
            .addAction(0, context.getString(R.string.wifi_not_now), no)
            .setDeleteIntent(no)
            // It goes once the offer is taken ([WifiSaveActivity]): a PC's own tap leaves it here to answer.
            .setAutoCancel(false)
            .setTimeoutAfter(ANSWER_WITHIN_MS)
            // The network's name tells where someone is: not on the lock screen.
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .setPublicVersion(builder(context.getString(R.string.wifi_offer_title_locked, from)).build())
            .setGroup(ownGroup(TAG, pcId))
            .build()
        return runCatching { NotificationManagerCompat.from(context).notify(TAG, pcId.hashCode(), notification) }.isSuccess
    }

    /** Asks about [offer] on the screen instead, with NectarLink open there; false when it isn't. */
    fun ask(context: Context, pcId: String, pcName: String, offer: WifiOffer): Boolean =
        ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED) &&
            openQuestion(context, pcId, pcName, offer)

    /** The last question on the screen for each PC, to ask it again. */
    private val asked = ConcurrentHashMap<String, Intent>()

    internal fun openQuestion(context: Context, pcId: String, pcName: String, offer: WifiOffer): Boolean {
        val question = about(context, WifiSaveActivity::class.java, pcId, offer.id)
            .putExtra(EXTRA_FROM, from(context, pcName))
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        asked[pcId] = question
        return runCatching { context.startActivity(question) }.isSuccess
    }

    /** NectarLink is on the screen again: what was left there without an answer is asked again. */
    fun askAgain(context: Context) {
        for ((pcId, question) in asked) {
            if (WifiSharing.waiting(pcId, question.getStringExtra(EXTRA_OFFER).orEmpty()) == null) {
                asked.remove(pcId, question)
            } else {
                runCatching { context.startActivity(question) }
            }
        }
    }

    private fun from(context: Context, pcName: String) = apart(pcName.ifEmpty { context.getString(R.string.your_pc) })

    /** An answer to [offer] alone: with it as the action, the next offer's answers are other ones to Android. */
    private fun about(context: Context, target: Class<*>, pcId: String, offer: String) =
        Intent(context, target).setAction(offer).putExtra(EXTRA_PC, pcId).putExtra(EXTRA_OFFER, offer)

    fun dismiss(context: Context, pcId: String) {
        runCatching { NotificationManagerCompat.from(context).cancel(TAG, pcId.hashCode()) }
    }
}

/** Not now on a PC's Wi-Fi network, or its notification swiped away. */
class WifiNoReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val pc = intent.getStringExtra(WifiOffers.EXTRA_PC) ?: return
        val offer = WifiSharing.takeOffer(pc, intent.getStringExtra(WifiOffers.EXTRA_OFFER).orEmpty()) ?: return
        WifiOffers.dismiss(context, pc)
        (context.applicationContext as NectarlinkApplication).core.finishWifi(pc, offer.id, WifiOutcome.DECLINED)
    }
}

/**
 * Saves a network a PC shares, once its notification was tapped, or its question here answered
 * where there's no notification ([WifiOffers.ask]). It has no look of its own:
 * Android's window for the network, or a plain question where Android has none.
 */
class WifiSaveActivity : ComponentActivity() {
    private val core get() = (application as NectarlinkApplication).core
    private var pc = ""
    private var offer: WifiOffer? = null

    /** Watches for the end of an offer this screen asks about, until it's answered. */
    private var asking: Job? = null
    private var question: AlertDialog? = null

    private val saving = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        val outcome = WifiSaving.outcome(result.resultCode, result.data)
        val name = offer?.name.orEmpty()
        done(
            outcome,
            when (outcome) {
                WifiOutcome.SAVED -> getString(R.string.wifi_saved_here, apart(name))
                WifiOutcome.EXISTS -> getString(R.string.wifi_already_here, apart(name))
                WifiOutcome.DECLINED -> null
                else -> getString(R.string.wifi_not_saved_here, apart(name))
            },
        )
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        pc = intent.getStringExtra(WifiOffers.EXTRA_PC).orEmpty()
        val id = intent.getStringExtra(WifiOffers.EXTRA_OFFER).orEmpty()
        // Set when nobody tapped anything yet.
        val from = intent.getStringExtra(WifiOffers.EXTRA_FROM)
        if (from != null) {
            // Made anew, it asks again, unless it was answered.
            val waiting = WifiSharing.waiting(pc, id) ?: return finishOverlay()
            return askFirst(from, waiting)
        }
        // Not a PC's own tap in its window with this phone's screen.
        if (savedInstanceState != null || PcInput.answeredByPc(this)) return finishOverlay()
        val taken = WifiSharing.takeOffer(pc, id)
        if (taken == null) {
            // Unless it's another offer's by now.
            if (!WifiSharing.waits(pc)) WifiOffers.dismiss(this, pc)
            return over(R.string.wifi_offer_over)
        }
        WifiOffers.dismiss(this, pc)
        offer = taken
        save(taken)
    }

    /**
     * Asks about an offer nobody tapped. It's taken only with the answer: until then it goes when
     * the offer is over, and one that's left is asked again ([WifiOffers.askAgain]).
     */
    private fun askFirst(from: String, waiting: WifiOffer) {
        asking = lifecycleScope.launch {
            WifiSharing.untilOver(pc, waiting.id)
            finishOverlay()
        }
        fun answer(then: (WifiOffer) -> Unit) {
            asking?.cancel()
            asking = null
            val taken = WifiSharing.takeOffer(pc, waiting.id) ?: return over(R.string.wifi_offer_over)
            offer = taken
            then(taken)
        }
        ask(
            getString(R.string.wifi_offer_title, from, apart(waiting.name)),
            getString(R.string.wifi_hidden).takeIf { waiting.hidden },
            R.string.wifi_save,
            byPc = {
                asking?.cancel()
                askFirst(from, waiting)
            },
            onNo = { answer { done(WifiOutcome.DECLINED, null) } },
        ) { answer(::save) }
    }

    override fun onStop() {
        super.onStop()
        // Left with Home, or the screen went off: that's no answer.
        if (asking != null && !isChangingConfigurations && !isFinishing) finishOverlay()
    }

    /** The user said yes to [taken]. */
    private fun save(taken: WifiOffer) {
        when {
            !WifiSaving.canJoin(this, taken.security) ->
                done(WifiOutcome.FAILED, getString(R.string.wifi_needs_wpa3, apart(taken.name)))
            // Anyone can give theirs the same name, and Android may join it by itself later.
            taken.security == WifiSecurity.OPEN || taken.security == WifiSecurity.OWE -> ask(
                getString(R.string.wifi_open_title, apart(taken.name)),
                getString(R.string.wifi_open_text),
                R.string.wifi_save,
            ) { fetch(taken) }
            else -> fetch(taken)
        }
    }

    private fun fetch(taken: WifiOffer) {
        lifecycleScope.launch {
            val network = core.acceptWifi(pc, taken.id)
            if (network == null) {
                // The core told the PC already.
                offer = null
                return@launch over(R.string.wifi_offer_over)
            }
            // Only the one the question was about.
            if (network.name != taken.name || network.security != taken.security) {
                return@launch done(WifiOutcome.FAILED, getString(R.string.wifi_not_saved_here, apart(taken.name)))
            }
            val window = WifiSaving.intent(this@WifiSaveActivity, network)
            if (window == null || runCatching { saving.launch(window) }.isFailure) copy(network)
        }
    }

    /** Android has no window for it: the user picks the network in Wi-Fi settings. */
    private fun copy(network: WifiNetwork) {
        val password = network.password
        if (password == null) {
            done(WifiOutcome.SHOWN, getString(R.string.wifi_pick_it, apart(network.name)))
            return openWifiSettings()
        }
        ask(
            getString(R.string.wifi_copy_title, apart(network.name)),
            getString(R.string.wifi_copy_text),
            R.string.wifi_copy_button,
        ) {
            val copied = PhoneClipboard.writeSensitive(this, password)
            if (copied) core.clearCopiedLater(password)
            done(
                if (copied) WifiOutcome.SHOWN else WifiOutcome.FAILED,
                getString(
                    when {
                        !copied -> R.string.wifi_not_copied
                        // Only Elevated can clear it while another app is in front.
                        Elevated.running -> R.string.wifi_copied
                        else -> R.string.wifi_copied_back
                    },
                ),
            )
            if (copied) openWifiSettings()
        }
    }

    private fun openWifiSettings() {
        runCatching { startActivity(Intent(Settings.ACTION_WIFI_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
    }

    /** Only a button or Back answers, not a touch beside it. [byPc] is for a yes that a PC tapped. */
    private fun ask(
        title: String,
        text: String?,
        yes: Int,
        onNo: () -> Unit = { done(WifiOutcome.DECLINED, null) },
        byPc: () -> Unit = onNo,
        onYes: () -> Unit,
    ) {
        question = systemDialog()
            .setTitle(title)
            .setMessage(text)
            .setPositiveButton(yes) { _, _ ->
                if (PcInput.answeredByPc(this)) byPc() else onYes()
            }
            .setNegativeButton(R.string.wifi_not_now) { _, _ -> onNo() }
            .setOnCancelListener { onNo() }
            .show()
            .apply { setCanceledOnTouchOutside(false) }
    }

    private fun over(text: Int) {
        Toast.makeText(applicationContext, text, Toast.LENGTH_LONG).show()
        finishOverlay()
    }

    private fun done(outcome: WifiOutcome, words: String?) {
        offer?.let { tellPc(this, pc, it.id, outcome) }
        offer = null
        if (words != null) Toast.makeText(applicationContext, words, Toast.LENGTH_LONG).show()
        finishOverlay()
    }

    override fun onDestroy() {
        question?.dismiss()
        super.onDestroy()
        // Left without an answer: a no, rather than a PC that waits.
        if (isFinishing) offer?.let { tellPc(this, pc, it.id, WifiOutcome.DECLINED) }
    }

    internal companion object {
        /** Tells a PC what became of its offer. Tests put their own here. */
        internal var tellPc: (Context, String, String, WifiOutcome) -> Unit = { context, pc, offer, outcome ->
            (context.applicationContext as NectarlinkApplication).core.finishWifi(pc, offer, outcome)
        }
    }
}
