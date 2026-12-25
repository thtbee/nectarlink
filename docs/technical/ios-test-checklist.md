# Trying the iPhone app on a real iPhone

The simulator proves the app's logic and pages. It has no Bluetooth, no camera, no Face ID, and it gives no app time in
the background. This list is for what's left. The most important comes first: if a step in part 1 fails, stop there and
report it, as most of the rest builds on it.

**You need:** an iPhone with iOS 26 or later and a passcode, a Windows or Linux PC with NectarLink of the same day, both on
one Wi-Fi. How the app gets onto the iPhone is in [Releasing the iPhone app](releasing-ios.md). Parts 1 to 4 take about an
hour, without the waits.

**For each step,** note: right, wrong or not tried, with the iPhone's model and its iOS version. For a wrong one take a
screenshot on both sides, and send a report from **Settings › Report a problem** right after: it has the last minutes in it.

## 1. Pair, send, come back (20 minutes)

| | Do this | What you should see |
|---|---|---|
| 1.1 | Open NectarLink for the first time and go through the welcome pages | iOS asks about the local network once, when it's needed, with our sentence about your PC. Nothing else is asked yet |
| 1.2 | On the PC, choose **Pair a phone**. On the iPhone, scan the code | "… is paired." within 10 seconds. The PC shows the iPhone by its name |
| 1.3 | On the PC, send a text and a photo to the iPhone | Both arrive in a few seconds and show under **Lately** and in **Received files** |
| 1.4 | Copy something on the iPhone, open NectarLink and tap **Paste** on Home | It's on the PC's clipboard. iOS doesn't ask whether NectarLink may paste |
| 1.5 | Send ten photos and one video over 1 GB from the iPhone | The bar moves, the count is right, and the files open on the PC |
| 1.6 | Leave the app for 5 seconds, then for 10 minutes. Open it again each time | **Connected** within 2 seconds. In between the PC says **Asleep**, not offline, and shows no alert |
| 1.7 | Send a file from the PC while the app is closed. Then open the app | The PC says that it waits. It arrives as soon as the app is open |
| 1.8 | Turn off Wi-Fi so that the iPhone uses mobile data, then turn it on again | It connects again by itself both times, or says why not |
| 1.9 | Leave it overnight. Open it in the morning | Connected within 5 seconds, without a restart of anything |
| 1.10 | With **Optimize iPhone Storage** on, send some old photos and a Live Photo | "Getting ready" while iCloud fetches them. The originals arrive, in full size, with the date they were taken |
| 1.11 | Send a 1 GB file each way and turn off Wi-Fi in the middle. Turn it on again | It goes on where it was, not from the start, and the file opens |
| 1.12 | In **Received files**, open something, share it, save a photo to Photos, delete one | Each does what it says. The Files app shows the same files under On My iPhone, NectarLink |
| 1.13 | **Scan** three pages and send them | One PDF with three upright pages, a few megabytes at most |

## 2. When something's refused or missing (10 minutes)

| | Do this | What you should see |
|---|---|---|
| 2.1 | In iPhone Settings, turn off **Local Network** for NectarLink. Open the app | "NectarLink can't see your network", with a button that leads to the right page |
| 2.2 | Unpair. Pair again with the camera refused | The camera's place says so, and the PC can be picked from the list under it |
| 2.3 | Scan the PC's code with Apple's Camera app instead | NectarLink opens, and both screens show the same six digits |
| 2.4 | Start the pairing on the PC, with the pairing page open on the iPhone | "… wants to pair with this iPhone." |
| 2.5 | Restart the iPhone. Before the first unlock, send something from the PC | Nothing is lost. After the unlock and opening the app everything's there: PCs, notes, received files |
| 2.6 | Fill the iPhone until less than 1 GB is free. Send a larger file to it | It says that there isn't enough space, before it begins |
| 2.7 | During a photo backup or a large send, share a file to NectarLink and lock the iPhone at once. Unlock it a minute later | The file arrives, once. It may never vanish |

## 3. Outside the app (15 minutes)

| | Do this | What you should see |
|---|---|---|
| 3.1 | Close NectarLink. Share from Photos, Files and Safari to NectarLink | The sheet comes up within a second and says what happens next. After opening the app it's sent, once |
| 3.2 | Add NectarLink's Controls to Control Center. Use Lock, with the iPhone locked and unlocked | The PC locks. If iOS wants the iPhone unlocked first, it says so |
| 3.3 | Put both widgets on the Home Screen and one on the Lock Screen | They show the PC and when it was last connected. A Deck tile works from there |
| 3.4 | Say or run "Lock my PC" in Shortcuts | It does it, or answers in a sentence |
| 3.5 | Start sending a 5 GB file. If it says "You can leave the app.", leave it and lock the iPhone. Then the same from the PC to the iPhone, after a tap on **Keep receiving** | iOS shows how far it is, and it finishes. If iOS stops it, a notification says so, and it goes on from there when the app opens. It may never say that you can leave and then stop without a word |
| 3.6 | Turn on photo backup and leave the iPhone charging overnight | **Last time while charging** has a time. No photo is there twice, none is missing |
| 3.7 | Share a 2 GB video, then fifty photos at once, from Photos to NectarLink | The sheet doesn't close by itself. All of it arrives after opening the app |
| 3.8 | Debug builds on both sides only: turn on **Send straight from the share sheet**, close NectarLink, and repeat 3.7. Close the sheet once in the middle | It arrives without opening the app. After closing the sheet, opening the app sends the rest, and nothing comes twice. Note whether iOS asks about the local network again |

## 4. Control, unlock, screen (15 minutes)

| | Do this | What you should see |
|---|---|---|
| 4.1 | Use the touchpad for five minutes: move, scroll, two fingers, three fingers | It feels as direct as the Android app beside it |
| 4.2 | Run a Deck tile. Turn the iPhone on its side | The page turns and comes to rest |
| 4.3 | Turn on **Unlock it with Face ID** on both sides. Lock the PC, tap **Unlock** | Face ID asks once and the PC opens. Cancel leaves it locked |
| 4.4 | Set up Face ID anew in iPhone Settings. Try to unlock again | It's refused: "Face ID or Touch ID changed. Turn on Unlock again on …" |
| 4.5 | Open **PC screen** and use the PC with it for five minutes | A sharp picture that follows without a wait you notice |
| 4.6 | iOS 27: **Show my screen** | Apple's own question, then the picture on the PC. It ends when you stop it in iOS's display |
| 4.7 | Start the webcam, also from a question on the PC with the iPhone on its side | A picture in a call on the PC. The page turns with the iPhone. No heat warning in the first 10 minutes |
| 4.8 | Use the microphone, then a recording, and lock the iPhone meanwhile | Both go on. The lock screen shows them, with a way to stop |
| 4.9 | On the PC choose **Take photo**, then **Scan document**, with NectarLink open, and once with a page of it open that would be closed | The camera opens within 2 seconds, or a line asks first. The picture is upright and pasted on the PC. Cancel tells the PC |
| 4.10 | Open **PC files**, look at a photo and a video, download a large file | Without the PC's switches it says which two to turn on. The video plays, and the download is in Received files |
| 4.11 | On the PC's page on the iPhone turn on **Folders on this iPhone**. Under Files and history share a folder of iCloud Drive. Open both in the PC's Files view: open, save, rename, delete | It all happens on the iPhone too. What's deleted is under Recently Deleted in the Files app, or the PC asked first. After restarting the iPhone the folder is still shared. After you stop sharing it, the PC can't open it any more |
| 4.12 | Lock the rotation in Control Center. Lay the iPhone on its side and open the webcam, Deck and the desk clock | They stay upright. Without the lock they lie as the iPhone does, also when they are what the app opens with |

## 5. Over Bluetooth (an evening)

Notifications, calls, music and texts on the PC, and the PC waking the app, have their own lists, because each row says which
part of the code it decides: [iPhone over Bluetooth](iphone-bluetooth.md) and [Waking an iPhone](iphone-doorbell.md). Start
with the small test program `iphone-test.exe`: it tells in five minutes whether the PC's Bluetooth can do it at all.

## 6. Over days

| | Do this | What you should see |
|---|---|---|
| 6.1 | Use it for a day as you would. Look at Settings › Battery | NectarLink is far down the list, and has hardly any background activity |
| 6.2 | Go through Home, Received files and Settings with VoiceOver | Every button has a name, in an order that makes sense |
| 6.3 | The same at the largest text size, and in Arabic or Persian | Nothing is cut off, and it reads from the right |
| 6.4 | Restore the iPhone's backup to another iPhone and open NectarLink there | It says that it has to be paired again, and pairs |
| 6.5 | Two hours of the PC's sound on the locked iPhone, with a phone call in between | It pauses for the call and goes on after it |
