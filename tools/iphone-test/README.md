# iPhone test

A small Windows program that shows whether an iPhone's notifications reach a PC over
Bluetooth: once at the desk, over a normal day, and over a night. It's for people who
aren't developers.

## What it sees and keeps

- While it runs, it reads **every** notification of the iPhone: names, messages and
  sign-in codes. Tell the people who write to you.
- It never uses the internet or the network, and keeps nothing until you click
  **Save results**.
- Then it writes two files into a folder you choose:
  - `counts-….csv` has times, app names and yes or no. Nothing of what was said. This is
    the one to send.
  - `raw-….txt` has everything the iPhone sent, for a test later. **Keep it on this PC**,
    never put it on the internet, and delete it when it isn't needed any more.

## You need

An iPhone, a Windows 11 PC with Bluetooth, someone who can write to you and call you,
about an hour, then a normal day and a night.

## 1. Set up (15 minutes)

1. If Phone Link is set up with this iPhone, stop here and tell us first. Otherwise close
   it: right-click its icon by the clock, **Exit**.
2. On the PC: **Settings › Bluetooth & devices › Add device › Bluetooth**. On the iPhone:
   **Settings › Bluetooth**, and leave that page open.
3. Pick the iPhone on the PC. Check that both show the same number, and accept on both.
4. On the iPhone tap the **ⓘ** next to the PC's name and turn on **Share System
   Notifications**. If the switch isn't there, wait a minute and look again.
5. On the iPhone: **Settings › Notifications › Show Previews › Always**.
6. Start `iphone-test.exe`. Windows may warn about an unknown program: **More info › Run
   anyway**. It should say **Connected** within a minute.

If it doesn't: remove the iPhone on the PC **and** the PC on the iPhone, and repeat from 2,
once. Still not? Write "no connection" and stop. That's a result too.

## 2. At the desk (30 minutes)

Write yes or no, once with the iPhone unlocked and once locked. "Arrives" means within
about 3 seconds.

- A text message arrives, with its words
- A WhatsApp or similar message arrives
- An email arrives
- A sign-in code sent by text arrives, with the number readable
- Someone calls: their name shows on the PC
- **Decline** on the PC ends the ringing
- **Answer** on the PC takes the call (you talk on the iPhone)
- During a call: is there an **End** button, and does it work?
- Clear a notification on the PC: it goes on the iPhone
- Clear one on the iPhone: it says "(gone)" on the PC

Click a line first; the two buttons below then say what the iPhone offers for it.

Then set Show Previews to **When Unlocked**, lock the iPhone, and have one message sent. Does
the PC show its words? Set it back to **Always**.

## 3. A normal day (8 hours)

Leave the program running and use both as usual. Your helper sends 20 messages spread over
the day, numbered 1 to 20, while you're near the PC. Leave the room with the iPhone ten
times, for at least 5 minutes. When you're back, note whether it says **Connected** within a
minute without you touching anything. Let the PC sleep once and wake it.

## 4. The night

Leave both on, in the same room. In the morning have one more message sent. Does it arrive?

## 5. Phone Link (15 minutes)

Open Phone Link but don't set it up. Have 3 messages sent. Do all 3 arrive, and does the
program stay Connected?

## 6. Texts, contacts and calls (15 minutes)

NectarLink may show these too one day. This finds out whether an iPhone gives them to a PC.

1. On the iPhone: **Settings › Bluetooth**, the **ⓘ** next to the PC. Write down which switches
   are there, word for word, and turn all of them on.
2. Click **Test texts**. The iPhone may ask something: write down what, and allow it. After
   at most a minute the program says yes or no for texts, contacts and recent calls.
3. Within ten minutes have someone send you two texts. The program notes by itself whether the
   iPhone said so.
4. Click **Answer newest**, and say yes if it's the right person. Does the text arrive there?
   Is it in Messages on the iPhone?
5. One text was unread before and got marked: does the iPhone still show it as unread?
6. Did sound move from the iPhone to the PC, or anything else change that you didn't want?

## The end

Click **Save results** and send us `counts` and what you wrote down. To undo everything:
delete the program and, if you like, both files; remove the iPhone in Windows and the PC on
the iPhone; put Show Previews back as it was.
