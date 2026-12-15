# Wake when PC is nearby

**Wake when PC is nearby (Companion Device)** in the Android app (**Settings › Battery and background**) registers your paired PC with Android's Companion Device Manager so Android wakes NectarLink when your PC comes into Bluetooth range, even if Android put the app to sleep. It is optional and off until you set it up.

## What it does and which apps it wakes

This setting wakes **NectarLink itself**, not other apps on your phone.

- On **Android 12 and newer**, Android watches for your associated PC's Bluetooth Low Energy (BLE) beacon in the background. When the PC comes into range, Android starts NectarLink's background connection service and tells it to reconnect right away, as long as **Run in the background** is on and at least one PC is paired.
- Being associated as a Companion Device also gives NectarLink Android's companion background exemptions and lets it open a few specific screens from the background without needing **Display over other apps**:
  - Starting a **WhatsApp** or **WhatsApp Business** voice call requested from your PC while your phone is unlocked (otherwise, or while the phone is locked, NectarLink shows a notification you can tap instead).
  - Opening NectarLink's own confirmation screens requested from the PC (such as photo trash prompts on the Play build) and, on the Play build, opening the PC fingerprint unlock prompt directly, with a notification as a fallback if Android blocks the start.

## What it needs

**On your phone:**

- Android 8.0 or newer with Android's Companion Device support and Bluetooth turned on.
- **Android 12 or newer** for Bluetooth beacon wakeups. On Android 8 to 11, associating still grants the Companion Device background exemption, but Android doesn't watch for the PC's beacon to wake the app.
- **Run in the background** turned on in **Settings › Battery and background** (when it is off, wakeups are ignored).
- No Location permission is required: Android's system chooser handles the scan itself.

**On your PC:**

- Windows, Linux (with BlueZ and LE advertising support), or macOS.
- A Bluetooth adapter that is turned on and supports BLE advertising (peripheral role on Windows, `LEAdvertisingManager1` in BlueZ on Linux, CoreBluetooth peripheral on macOS).
- NectarLink running on the PC (not quit). While the PC is asleep its Bluetooth radio doesn't advertise; once the PC wakes, NectarLink starts the beacon again automatically.
- On macOS, Bluetooth permission granted to NectarLink when macOS asks the first time a phone needs the beacon.

**Already paired:** the phone and PC must be paired first and have connected at least once so the phone has received the PC's beacon secret.

## Set it up

1. Turn Bluetooth on on both your PC and your phone, and make sure NectarLink is running on the PC and connected to your phone.
2. On your phone, open **Settings › Battery and background**.
3. Next to **Wake when PC is nearby (Companion Device)**, tap **Associate**.
4. Your phone asks your PC to broadcast its beacon for 3 minutes and opens Android's companion device chooser.
5. Pick your PC when it appears and confirm.

If you have several paired PCs, NectarLink looks for the connected PC first (or the first paired PC in your list).

## How to confirm it's working

- In **Settings › Battery and background**, the line under **Wake when PC is nearby (Companion Device)** changes to **Associated · Android wakes NectarLink when your PC is nearby**, and the button changes to **Manage**.
- Your PC also appears as a companion device for NectarLink in Android's system settings (exact menu varies by phone maker, typically under **Connected devices** or **Apps › NectarLink**).

If your phone still drops the connection when the screen is off, also allow **Stay reachable in the background** (`Unrestricted` battery) and follow your phone maker's steps in [Troubleshooting](troubleshooting.md#2-phone-disconnects-when-its-screen-is-off-per-oem-battery-guides).

## Battery and privacy

- **Phone battery:** Android's Companion Device Manager handles the passive BLE presence watch at the system level. NectarLink doesn't run a scan loop or wake the CPU until Android tells it the PC's beacon appeared, so the extra battery draw is minimal. (Unlike the **When you're away** proximity limits, which scan while connected on the same network.)
- **PC battery:** Sending a small non-connectable BLE advertisement uses negligible power and stops automatically whenever no paired phone needs it.
- **Privacy:** Your PC broadcasts its beacon only while at least one paired phone has **Wake when PC is nearby** set up (or is setting it up for 3 minutes), while a connected phone uses the beacon for proximity limits (**When you're away** with **In the same room** or **At the desk**, or a **When phone moves away** rule on the PC), or while a phone on 0.1.5 or older is paired. On Windows and Linux the beacon carries `NCTR\x02` and an 8-byte tag; on macOS it is a 128-bit service UUID. In both forms the tag is a keyed BLAKE3 hash of the current 15-minute window using a random secret shared only with paired phones over the encrypted session, so it changes every 15 minutes and says nothing about your PC to anyone else. Unpairing a phone generates a fresh secret. See [Privacy and Security](privacy-and-security.md#4-network-connections-and-automatic-update-checks) for details.

## How to turn it off

- **Remove the association in Android:** Open Android's system settings and remove NectarLink's companion device association (the exact path depends on your Android version and phone maker, such as **Settings › Connected devices**, **Settings › Apps › NectarLink**, or **Settings › Apps › Special app access**). Once removed, the row in NectarLink switches back to **Associate**, and your phone stops asking the PC for its beacon.
- **Unpair the PC in NectarLink:** Removing a PC in NectarLink automatically stops observing its presence and clears its companion device association (and clears all remaining associations when no paired PCs are left).
- **Pause waking without removing the association:** Turning off **Run in the background** in **Settings › Battery and background** stops NectarLink from starting on wakeups. Turning off Bluetooth on either device also stops beacon detection.

## Troubleshooting

### Android's chooser doesn't find your PC

- Check that Bluetooth is turned on on both your PC and your phone and they are within a few metres of each other.
- Make sure NectarLink is running on the PC and connected to your phone when you tap **Associate**, so the phone can tell the PC to broadcast its beacon for 3 minutes. Wait a few seconds for the beacon to start.
- Check that your PC's Bluetooth adapter supports BLE advertising:
  - **Windows:** Some older USB Bluetooth dongles don't support the Bluetooth LE peripheral role and can't broadcast a beacon.
  - **Linux:** Make sure the BlueZ `bluetooth` service is running and your adapter is powered on.
  - **macOS:** Check **System Settings › Privacy & Security › Bluetooth** and make sure NectarLink is allowed.
- Check that both devices' clocks are within a few minutes of each other. The phone checks the previous, current, and next 15-minute beacon windows, so a clock that is far off won't match.

### NectarLink still doesn't wake when you come near your PC

- Check that your phone runs **Android 12 or newer** (BLE presence wakeups require Android 12+).
- Check that **Run in the background** is turned on in **Settings › Battery and background**.
- Check that your phone maker's battery saver isn't force-stopping NectarLink ([per-OEM battery guides](troubleshooting.md#2-phone-disconnects-when-its-screen-is-off-per-oem-battery-guides)).
