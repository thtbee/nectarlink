# Unlock a Linux session with your phone

Phone unlock is optional. It requires a paired phone and a direct local NectarLink connection: an Android phone with Android 11 or newer and a strong biometric enrolled, or an iPhone with Face ID or Touch ID. Both apps have to be running. An iPhone stops the app whenever it isn't open, so open NectarLink there to unlock. Use the regular NectarLink app with Linux phone unlock support. Your screen locker must be able to start a separate Linux-PAM authentication transaction as the locked user. The PAM module rejects lockers that call it as root.

It works with [KDE Plasma](#kde-plasma) and with lockers you can configure yourself, such as Quickshell. **It doesn't work with GNOME's lock screen,** on Ubuntu and Fedora Workstation among others: GNOME checks through GDM, which runs as root.

## Install the PAM service

Build the verifier from the same checkout as the desktop app. Install the module and service template from that checkout together.

```sh
cargo build --locked --release -p nectarlink-pam-unlock
```

Configure the dedicated PAM service before installing it. Save the following as `nectarlink-phone-lock` for a Fedora setup where the password service uses `pam_faillock` and the `system-auth` account stack. Copy any pre-auth policy options from the password service, such as a custom tally directory. The pre-auth check must run before the phone request, including with Quickshell, which only calls the `auth` stack.

```text
#%PAM-1.0
auth requisite pam_faillock.so preauth silent
auth required libpam_nectarlink_phone_unlock.so wait_asleep=yes
account requisite libpam_nectarlink_phone_unlock.so
account include system-auth
```

For other PAM configurations, start with the [service template](../../desktop/pam-unlock/nectarlink-phone-lock). Keep NectarLink's `auth` and `account` entries and match the password service's pre-auth lockout policy. The template uses `account required pam_unix.so` to check local account expiry for lockers that call `pam_acct_mgmt`. Replace that line with your distribution's account include when needed to match the password service's account policy.

The module takes these options, each as `name=value` on its `auth` line:

| Option | What it does |
| --- | --- |
| `wait_asleep=yes` | A request also waits, for up to its 30 seconds, for an iPhone whose app is closed. It asks as soon as you open NectarLink there. Without it, such a request fails at once. Android phones aren't affected. |
| `start=phone` | Nothing is asked until you tap **Unlock** for this PC on the iPhone. The module then waits for as long as the screen is locked, so use it only in a PAM service of its own that your locker runs beside the password. **Never put it into the password's own service**: the password would have to wait too. See [Start from the iPhone](#start-from-the-iphone). |
| `allow_service=NAME` | Lets the module run in one more PAM service. See [KDE Plasma](#kde-plasma). |
| `runtime_dir=PATH`, `enrollment_dir=PATH` | Other directories than the usual ones. |

Install the two artifacts and your configured service as root. Fedora uses `/usr/lib64/security`, on x86-64 and 64-bit ARM alike. Debian on x86-64 uses `/usr/lib/x86_64-linux-gnu/security`, and on 64-bit ARM `/usr/lib/aarch64-linux-gnu/security`. Arch, CachyOS and other Arch-based systems use `/usr/lib/security`. On immutable distributions with a read-only module directory, use the distribution's supported image or package layering mechanism to install the PAM module.

```sh
sudo install -m 0755 target/release/libpam_nectarlink_phone_unlock.so /usr/lib64/security/
sudo install -m 0755 target/release/nectarlink-phone-enrollment /usr/local/bin/
sudo install -d -m 0755 /etc/nectarlink /etc/nectarlink/phone-unlock
sudo install -m 0644 nectarlink-phone-lock /etc/pam.d/nectarlink-phone-lock
```

After you replace an installed module with a newer one, restart NectarLink on the PC. A NectarLink that was started before the update doesn't understand the new module's requests, and every phone unlock fails until then. Your password always works.

On SELinux systems, restore the distribution's default file contexts for the installed module and configuration.

The desktop listens in the session's `XDG_RUNTIME_DIR`. The PAM service defaults to `/run/user/<uid>`. If your session uses a different directory, add `runtime_dir=/absolute/path` to the module's `auth` line so both use the same directory. The directory must be owned by the account being unlocked and have mode `0700`. PAM requires each parent directory to be owned by root and writable only by root. Symbolic links are rejected throughout the path.

## Enroll a phone

1. Restart the desktop app after installing the PAM service. Pair the phone. Enable **Unlock this PC with the phone** in the desktop's **Settings › Lock, unlock and wake** and **Unlock this PC with your fingerprint** in **Settings › <PC>** on Android, or the same switch with Face ID on the iPhone. Allow NectarLink notifications on Android so you can open an unlock prompt when the app is in the background.
2. Run `nectarlink-desktop --linux-unlock-devices` as the user whose session you want to unlock. Find the phone's device ID.
3. Run `nectarlink-desktop --linux-unlock-enroll PHONE_DEVICE_ID > enrollment.json`. Verify the displayed PC and account on the phone, then approve with your biometric. If the PC or the phone refuses, the command says which one and what to turn on: one of the two switches from step 1, or a direct connection (the same Wi-Fi or a USB cable, not mobile data or a VPN). `enrollment.json` is empty then, so fix that and run this step again before step 4.
4. Run `sudo nectarlink-phone-enrollment enroll < enrollment.json`. Check that the grouped key fingerprints match on the PC and the phone. Enter the **fingerprint from the phone** at the terminal prompt. Spaces between groups are optional. Delete the candidate file after installation if you no longer need it.

The system stores one enrollment per Linux UID. To replace it, repeat enrollment with the new phone and confirm its key fingerprint. After renaming the PC or Linux account, repeat steps 3 and 4 to confirm the updated names and compare fingerprints again. The phone keeps its existing key if the key is still usable. An iPhone's key stops working when Face ID or Touch ID is set up anew, and an Android phone's when a fingerprint is added: enroll again then, with steps 3 and 4. To remove an enrollment, run `sudo nectarlink-phone-enrollment revoke "$(id -u)"` and turn off the unlock permission on both devices.

## Connect your screen locker

Start a dedicated PAM transaction for `nectarlink-phone-lock` when the user explicitly requests phone unlock. Keep the password action available during the request. Cancel the PAM transaction when the password path starts or the lock session ends. Apply a result only to the active request of the current lock session. Require `PAM_SUCCESS` from `pam_authenticate` and, if the locker calls it, `pam_acct_mgmt` before unlocking.

For Quickshell, copy [PhoneUnlock.qml](examples/PhoneUnlock.qml) into your locker configuration. Bind its `locked` property to the secure lock state, call `start()` from an accessible control and `cancel()` when the user cancels or starts typing a password, and connect `authenticated` to the locker's existing unlock handler.

### Start from the iPhone

You can also start the unlock on the iPhone: open NectarLink and tap **Unlock** for the PC. It's offered there only while the PC's lock screen waits for it, and asks for Face ID like any other unlock.

A lock screen waits by running `nectarlink-desktop --linux-unlock-wait` for as long as the screen is locked. The command prints `start` on a line of its own each time the phone asks. Begin an ordinary PAM transaction then, the same one your button starts, and end the command when the screen is unlocked. It finds NectarLink again by itself if NectarLink restarts, and it ends with the lock screen. `PhoneUnlock.qml` does all of this. A `start` proves nothing, so never unlock because of it: only the PAM transaction decides.

### KDE Plasma

An iPhone has to be open in NectarLink within the 30 seconds of a request here, and an unlock can't be started from it: Plasma asks once and doesn't run a command while it's locked. The options `wait_asleep=yes` and `start=phone` can be set for Plasma too, but haven't been tried with its lock screen, so they aren't recommended there.

KDE's lock screen has no setting for another unlock method. It does start a second PAM transaction beside the password, on the `kde-fingerprint` service, as the locked user. NectarLink can answer in that transaction. When the screen locks while NectarLink runs, the phone asks for your fingerprint, and the PC unlocks when you approve.

This works best when you unlock soon after the PC locks. Some limits come from Plasma's lock screen:

- The phone's request lasts up to 30 seconds. If it times out, Plasma doesn't ask again by itself. Wake the lock screen with a key or the mouse to get a new request. Your password always works.
- If the module answers at once that phone unlock isn't available, because NectarLink isn't running or no phone is enrolled, Plasma can stop using the `kde-fingerprint` service for the rest of that lock. Phone unlock then comes back the next time the PC locks.

Keep the `nectarlink-phone-lock` service installed as above, because NectarLink offers phone unlock only when that service exists. Then add NectarLink to the `kde-fingerprint` service as root, after any pre-auth lockout line and before the fingerprint reader's line.

If `/etc/pam.d/kde-fingerprint` exists, edit it. If your distribution keeps the file in `/usr/lib/pam.d` instead, as Arch, CachyOS and other Arch-based systems do, copy it to `/etc/pam.d` first and edit the copy. A file in `/etc/pam.d` replaces the one in `/usr/lib/pam.d` completely, so starting from the vendor's file keeps its lockout and fingerprint lines. Don't edit the file in `/usr/lib/pam.d`, since updates overwrite it.

```sh
sudo cp /usr/lib/pam.d/kde-fingerprint /etc/pam.d/kde-fingerprint
```

The line to add:

```text
auth sufficient libpam_nectarlink_phone_unlock.so allow_service=kde-fingerprint
```

`allow_service` lets the module run in that one other service. The module still accepts only a local, non-root account in a transaction started by that same account. If no phone is enrolled or NectarLink isn't running, the module reports `PAM_AUTHINFO_UNAVAIL` at once and the stack goes on to the fingerprint reader, if there is one. While the phone's request is open, which can last up to 30 seconds, a fingerprint reader listed after it waits. Type your password at any time.

If your distribution has no `kde-fingerprint` service in either folder, create `/etc/pam.d/kde-fingerprint` with the NectarLink line followed by `auth required pam_deny.so`. To undo it, remove the NectarLink line, or the file in `/etc/pam.d` if you created or copied it.

To remove the integration, remove the locker action or the `kde-fingerprint` line, revoke the enrollment, and remove the dedicated PAM service, module and enrollment command installed above. Restart NectarLink so it refreshes its advertised capabilities.
