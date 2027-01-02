# Calls

The **Calls** page on your PC lets you see incoming phone calls with caller ID, answer or decline them from your desk, dial numbers from a keypad, browse your recent call history and contacts, and control active calls.

<p align="center">
  <img src="images/calls-page.png" alt="Calls page on Windows showing recent call history, contacts, and dialer keypad" width="760">
</p>

## What You Need

| Requirement | Details |
| :--- | :--- |
| **Android Permissions** | **Calls on your PC** (`READ_PHONE_STATE`, `READ_CALL_LOG`, `ANSWER_PHONE_CALLS`, `CALL_PHONE`) and **Contacts on your PC** (`READ_CONTACTS`) in **Settings › Calls and messages**. |
| **Android Power Level** | `Standard` for incoming call alerts, caller ID, answer, decline, hang up, call log, dialer, and volume control. `Elevated` (on Android 12+) enables in-call **Mute**, **Speakerphone**, **Hold**, and **Keypad (DTMF)** controls from the PC, and (on Android 13+, Windows) talking through your PC. |
| **Per-Device Toggles** | **Calls** and **Contacts** (both enabled by default in **Settings › Calls** on the PC). |
| **Network** | Local network, USB cable, or **Connect over mobile data**. |

## Step-by-Step Use

### Handling Incoming Calls on Your PC

1. When your phone rings, NectarLink displays an incoming call banner on your PC (and expands `Nectar Island` if enabled) showing the caller's name, phone number, and contact photo.
2. **Media during calls** in **Settings › Calls** says what music or video playing on your PC does while the phone is ringing or in a call: it pauses (the default) and plays again when the call ends, its volume goes down and back, or nothing happens. A call your phone keeps quiet, because Do Not Disturb holds it back or the ringer is on vibrate or silent, leaves it playing until you answer.
3. From the incoming call banner on your PC, or the call card on **Home** and **Calls**, you can:
   - Click **Answer** to pick up the call on your phone.
   - Click **Decline** to send the caller to voicemail.
   - Click **Silence** (also on `Nectar Island`, beside **Answer**) to stop the ringing without declining the call. The PC stops ringing at once and the phone's ringer stops too: through Android itself where NectarLink may, at `Elevated` as a press of the phone's volume key, and otherwise by muting the ring for that call, which some phones allow only once NectarLink has Do Not Disturb access. Other PCs connected to the phone stop ringing as well.
   - Pressing the phone's volume key to silence a call stops the PC ringing too, and the call stays on the PC to answer or decline. A phone on vibrate or silent can only tell the PC this at `Elevated` (Android 12 and newer), where NectarLink follows the call itself.

   On a Mac these are on the call's notification too (hover it; macOS may put them under **Options**). While `Nectar Island` shows the call where you can see it, its card under the menu bar icon or the floating pill, there's no notification as well; in full screen, or with the menu bar icon out of sight, the notification rings.

   The phone app's own notification of a call doesn't pop up on the PC while NectarLink shows that call. It stays in the list, and missed calls and voicemail pop up as before.

### Controlling an Active Call

While a call is active on your phone, the call bar on your PC shows the live call timer and provides controls based on your phone's power level:

- **At `Standard` or `Assist`**: You can see the active call duration, adjust the call volume, and click **Hang up** to end the call.
- **At `Elevated` (Android 12 and newer)**: Additional in-call controls appear on the PC card, allowing you to toggle **Mute**, switch the phone to **Speaker** (speakerphone), place the call on **Hold**, or open the in-call **Keypad** to send DTMF tones for automated phone menus.

### Placing a Call from Your PC

1. Open **Calls** in the left navigation bar on your PC.
2. You can start a call in these ways:
   - **From the Keypad**: Type or paste a phone number into the dialer keypad (or press number keys on your keyboard) and click **Call**.
   - **From Contacts**: Search your synced phone contacts (favorites appear at the top) and click the call button next to any number. Chinese names match their pinyin too.
   - **From Recent Calls**: Click any entry in your recent call history to call back or open a text conversation with that person.
3. Your phone places the call. With two SIMs, pick one under **Call with** next to the keypad: the PC remembers it for that phone and uses it for every call it starts, so the phone doesn't ask.

### Browsing Call History

The **Calls** page groups your phone's recent incoming, outgoing, and missed calls by day. Missed calls are highlighted in red and summarized on your PC's Home screen until viewed. The **Calls** item in the left rail shows a badge with the number of missed calls you haven't looked at, and it goes away when you open the page. A voicemail notification from your phone appears in the notification feed like any other notification.

### Talking Through Your PC (Windows and Mac)

With `Elevated` on Android 13 or newer, the call in progress can move to your PC: click **On PC** on the call card or in Nectar Island. You hear the other person from your PC's speakers or headphones and talk into its microphone, over NectarLink's own encrypted connection, without Bluetooth. Your phone shows a notification that the call's sound is on your PC; tap **Back to phone** there, or click **On PC** again on the PC, to move it back. A call you answer or dial from the PC moves there on its own. When the call ends, everything goes back on its own. So does a lost connection: the phone takes the call back as soon as it sees the PC is gone, or after 3 seconds without the PC's microphone, instead of leaving the call silent for the 15 seconds the connection takes to time out.

Use headphones if you can: on speakers, your PC's microphone also picks up the other person.

On Windows, calls use Windows' default communications microphone, and on a Mac the system's default microphone. To pick another one, go to **Settings › Calls › Microphone for calls**; a change applies to a call that's already on the PC too.

To hear calls on a device of their own, such as a headset, choose it under **Settings › Calls › Speaker for calls**: the system's default, on Windows also the device Windows uses for calls, or one of the outputs on your PC. Only a call's sound (and a voice chat you move to the PC) plays there; the phone's media, mirroring and everything else on the PC stay where they are. NectarLink remembers the device while it's unplugged, and a change applies to a call that's already on the PC too.

A call never moves to your loudspeakers by itself when the device you chose isn't there. If it's missing when a call would move to the PC, the call stays on your phone. If it goes away during the call, the sound goes back to your phone. The call card and Nectar Island then say **Your headset isn't there**: click **Play here** on the card, or in Nectar Island's right-click menu, to hear this call on the system's default output anyway. Once the device is back, click **On PC** to move the call to it. With the system's default or Windows' device for calls, a call follows whichever device the system uses, loudspeakers included.

If Windows' default communications microphone is off or missing, NectarLink uses the default microphone instead. If NectarLink says Windows keeps it off the microphone, turn on **Settings › Privacy & security › Microphone › Let desktop apps access your microphone** in Windows.

Whether your phone allows this is up to its maker: the phone's audio system must let apps reach the call (Android calls this call audio interception). It works on Google Pixel phones. NectarLink checks this when Elevated starts; on a phone that doesn't allow it, the PC shows no **On PC** button and the call card says why. Some phones say they allow it but cut the sound off once a real call runs; NectarLink then tries the other ways Android has to reach the call, and if none keeps working, the call's sound goes back to the phone and the PC tells you why. Details are in [`docs/research/hfp.md`](../research/hfp.md).

A voice chat in another app (a game party or a chat app) can move to your PC too, on Windows and macOS: on the **Calls** page, under **Voice chats**, click **Find voice chats** and then **On PC** beside the app. The sound goes back to the phone when you leave the chat or click **Back to phone**. This needs `Elevated` on Android 13 or newer.

On Linux, call audio goes to the PC over Bluetooth instead, as for a headset.

### Testing the sound without a call

If the other person says they can't hear you well (or at all), try **Settings › Calls › Calls through this PC › Test call audio** on Windows or macOS. It opens a fake call, marked as a test, and works with no call going on.

- **With your phone connected** (and an up-to-date NectarLink on it), your voice goes to your phone, plays on its speaker and comes back to this PC's speakers or headphones, the way a call's sound travels. You hear what the phone received.
- **Without it** (the phone is off, away, or has an older NectarLink), the test records 5 seconds from this PC's microphone and plays them back, and says that it ran on this PC alone.

It shows the microphone it records from (its name, and on a Mac its own sample rate and channels, which NectarLink converts to the 16 kHz mono a call carries), where the sound plays, a live level meter (loudness and peak in dBFS; speaking normally reads about -30 to -12), whether the sound is cut off, how many pieces of sound were sent, dropped, late or never came back, and the round trip in milliseconds. It points out the usual causes of a call that sounds wrong: a silent or muted microphone, a low system input volume, a clipped signal, a Bluetooth headset's low-quality microphone, and a slow connection. Use headphones for the test, as for a call.

## What the Options Do

- **Calls toggle** (`Settings › Calls` on PC, **On** by default): Enables caller ID, call log sync, incoming call alerts, and call control for that phone.
- **Contacts toggle** (`Settings › Calls` on PC, **On** by default): Syncs your phone's contacts so caller ID and the dialer show names and photos.
- **Also use the Mac's Contacts** (`Settings › Calls` on a Mac, **Off** by default): Adds the people only the Mac's Contacts app knows (macOS asks once): a caller the phone has no name for gets their name and picture, in the call notification, on Home and in `Nectar Island`, and the dialer and the new-message box list them with the phone's. A person both have is one contact, with the phone's name. Numbers match however they're written, so `+33 6 12 34 56 78` and `06 12 34 56 78` are one number. These contacts never leave the Mac, and turning this off removes their pictures from NectarLink's cache.
- **Media during calls** (`Settings › Calls` on PC, **Pause** by default): What PC media does when a call rings or connects on your phone.
  - **Pause**: pauses what plays on the PC (Windows and Linux) and plays it again when the call finishes, unless you changed playback in the meantime.
  - **Lower the volume**: turns this PC's volume down to a quarter and puts it back where it was when the call finishes, when NectarLink quits, or at the next start if it stopped during the call. If you change the volume during the call, your level is kept. If the call's sound moves to this PC, the volume comes back and the media pauses instead, so you hear the call.
  - **Nothing**: media keeps playing.
- **Not for calls my phone keeps quiet** (`Settings › Calls` on PC, **On** by default, shown unless **Media during calls** is **Nothing**): A call that doesn't ring on the phone leaves PC media alone until you answer it. That's a call Do Not Disturb holds back (the phone says so for each call, so a starred contact or repeat caller still counts as ringing), or any call while the ringer is on vibrate or silent, when the PC knows the ringer mode from **Phone controls**. Answering it pauses or lowers the media as usual.
- **Island triggers › Calls** (`Settings › General` on PC, **On** by default when `Nectar Island` is enabled): Shows incoming and active phone calls inside the `Nectar Island` pill.

## Data and Privacy

- **Where data travels**: Call state changes, caller ID metadata, recent call log entries, and contact records travel directly between your phone and PC over your end-to-end encrypted QUIC connection.
- **Where data stays**: Recent call logs and contacts are read live from your phone and held in memory on the PC during your session. NectarLink never records call audio: when a call sounds on your PC, its sound only passes through while the call goes on.

## Limits

- **Talking through your PC**: Needs `Elevated` on Android 13 or newer, and a phone whose audio system lets apps reach the call (Pixel phones do; others may not). On Windows and macOS, for now. On a Mac, the first time macOS asks to let NectarLink use the microphone; if you said no, turn it on in **System Settings › Privacy & Security › Microphone**. The other party plays on the Mac's current sound output, so AirPods or wired headphones work as they do for any app. There's no echo cancelling yet, so headphones work best.
- **In-Call Mute, Hold, Speaker, and DTMF Keypad**: Standard Android permissions allow third-party apps to answer and end calls (`TelecomManager`), but muting the microphone, toggling speakerphone, holding a call, and sending DTMF tones during a cellular call require `Elevated` on Android 12 or newer unless the app replaces your default phone dialer.
