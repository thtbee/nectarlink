# Sharing a Wi-Fi Network

Give a paired phone or PC one Wi-Fi network, so you don't type its password again. It works both ways, and over any connection the two have: the network they share, a USB cable, the phone's hotspot or Bluetooth.

## What You Need

- NectarLink 0.1.8 or later on both devices, paired and connected.
- **Wi-Fi sharing with this PC** on, on the phone's page for that PC, and the switch beside **Share Wi-Fi** on the phone's card in **Settings › Devices** on the PC. Both are on until you turn them off.

## From the PC to the Phone

1. On the PC, open **Settings › Devices** and choose **Share a network** on the phone's card, or type *Share a Wi-Fi network* in the command palette.
2. On Windows, pick one of the networks this PC knows, or **Another network** to type one. On Linux and macOS you type it.
3. Choose **Share**. Windows shows saved passwords only to an administrator, so it asks you first. NectarLink reads only the one you picked. If you say no, or it can't be read, type it instead. When NectarLink is installed in a folder that isn't protected by an administrator, it doesn't ask Windows, and you type the network.
4. On the phone, tap the notification. Android's own window asks whether to save the network, and the phone then connects to it.

## From the Phone to the PC

1. On the phone, open **Settings**, the PC's page, then **Share a Wi-Fi network**. You can also add **Share Wi-Fi** to the **Send** card on Home with **Choose what it shows**.
2. Scan the network's QR code, from a router's label or another phone's Wi-Fi settings, or type its name and password. Android doesn't let apps read the passwords it has saved.
3. Choose **Share**.
4. On the PC, choose **Save and join**, **Only save** or **Not now**.

## Data and Privacy

- **One network at a time, picked by you.** Nothing is synced. Neither device can ask which networks the other one knows.
- **The other device asks before it saves anything,** and the password goes over only after a yes. It's encrypted on the way. If the other device got the password and then didn't save it, or you cancel too late, NectarLink tells you.
- **NectarLink doesn't keep it.** Not in a file, a log, a problem report, the Timeline or the clipboard history. Only the system's own Wi-Fi settings have it.
- **It stays on the other device** until you remove it in that device's Wi-Fi settings, also if you unpair it. Someone who uses that device may be able to look the password up.
- **A network you have is never replaced.**
- AI agents, scripts and automations can't share a network.

## Limits

- Work and school networks, where you sign in with your own account, can't be shared. Neither can networks with WEP.
- **On Android 10 and older**, on a Mac, and on Linux without NetworkManager, NectarLink can't save the network for you. It copies the password and opens the Wi-Fi settings. The password leaves the clipboard after a minute, on a PC also when you quit NectarLink. On a phone without `Elevated` it leaves when you open NectarLink again, because Android hides the clipboard from apps in the background.
- **A hidden network** makes a device look for it by name everywhere, also away from it. The question says so.
- **A network you type** is taken for a visible one with WPA2, or with WPA2 and WPA3 mixed. To share a hidden one or one with only WPA3, scan its QR code on the phone, or pick it from the list on a Windows PC.
- If a network needs WPA3 and the device can't use that, it says so.
- After five networks in ten minutes, or three in a row that weren't accepted, a device has to wait before it can offer another one.
- To take a network from a PC, the phone needs notifications on for NectarLink, or NectarLink open on its screen.
