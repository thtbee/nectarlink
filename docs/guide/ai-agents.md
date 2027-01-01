# AI agents

AI assistants on your PC, whichever you use, can use NectarLink: read your notifications and texts,
send a file to your phone, reply to a message, find a photo, control music.
Only with your permission, and the sensitive things always ask you first.

It's off until you turn it on.

## Turn it on

1. On the PC, open **Settings › AI agents** and turn on **Let AI agents use NectarLink**.
2. Under **Add an agent**, give it a name and pick how much it may do:
   - **Read only**: reads devices, notifications, messages, calls, contacts, photos, files and media. Changes nothing.
   - **Everyday**: also sends messages, files and notifications, controls media, copies photos to the PC,
     opens phone apps on the PC and changes the phone's quick settings (Do Not Disturb, volume...).
3. Click **Create**, then **Copy prompt** and paste it into your agent. The prompt tells it how to
   add NectarLink to its own settings and check that it works, and the card says **Connected** once
   it has. The prompt never holds a token or key: the agent's command finds that by itself.
   **Set up by hand** shows the MCP settings, the commands or the HTTP request instead.

To change what one agent may do, click **Permissions** next to it and pick **Off**, **Read** or
**Read and act** for each area. Changing your phone's files, pressing Deck tiles and locking, waking
or turning off PCs are never in a preset; give them here if you want an agent to use them.

The clipboard and one-time codes (the 6-digit kind) stay private in both
presets.

An agent may use every device you've paired. To keep it to some of them, such as your phone but not
your partner's tablet, open **Permissions** and turn on **Only chosen devices**, then switch off the
ones it shouldn't use. Devices you pair later stay out until you choose them there.

## Which files agents can send

Under **Folders agents can send files from**, choose the folders agents may send files from without asking.
The list is empty at first, so NectarLink asks before an agent sends any file from this PC to one of your
devices.

1. In **Settings › AI agents**, click **Add folder** and pick one. Everything in it counts, also in folders inside it.
2. **Remove from list** takes a folder off again. The folder itself stays.

For a file from anywhere else, a window names the file, its folder and the agent that asks:

- **Send once** sends it this time. The next file from there asks again.
- **Always from this folder** sends it and adds the folder to the list. It's there when everything the agent
  asked to send is in one folder.
- **Deny** sends nothing, and the agent is told why it was asked.

The list is for every agent, and only for agents that may use **Files and Timeline** or **Phone storage** with
**Read and act**. What counts is where a file really is, so a shortcut or link in a folder doesn't bring in what it
points to. You can't add a whole drive, your whole user folder, a folder on the network, or one that holds keys or
logins, and agents can't send files that hold keys or logins from any folder.

If you had always allowed an agent to send files before 0.1.8, it asks again until you add the folders.

## What always asks you first

Sending a text, replying in a chat or to a notification, pressing a
notification's button, placing or answering a call, deleting
anything (photos and phone files included), uninstalling a phone app, locking,
sleeping or shutting down a PC, replacing a file on the phone, pressing a Deck tile
that types text or runs a command, accepting files from a nearby LocalSend device
and opening a link on your phone always show a window in NectarLink with exactly
what will happen and to whom. **Deny** is the default. If you say
no, the agent is told to stop. If an agent gets three no's in ten minutes, it's
paused until you resume it. At most three of an agent's requests wait for you at a time.

Copying photos or phone files to the PC,
putting a file on the phone, making a folder or renaming or moving a file on
the phone, dismissing a notification, opening a phone app on the PC, changing a
quick setting, pressing a Deck tile, waking a PC and locking this PC ask the
first time; you can choose **Always allow for this agent**. For the Deck that holds for
the one tile, until you change what it does. What you always allow is
listed under **Permissions**, where **Ask again** takes it back. Changing an area there
does the same for everything in it.

When an agent asks, a desktop notification also appears so you don't miss the
request. On Windows and Linux it stays on screen until you click it, dismiss it,
or the request ends, and it disappears on its own once you answer or the request
times out. Clicking it or its **Open** button brings up
the confirmation window; allowing and denying always stay in NectarLink. On macOS,
whether notifications stay on screen is controlled in System Settings ›
Notifications › NectarLink.

## Scripts and tools

Launchers, panels and scripts that use the [local automation API](../api.md) (**Settings ›
Connection**) are asked about in the same window, as **Local automation API**. They send files
without a question only from the folders you chose, which are one list for agents and tools, and
what they do is under **Activity**. Once a tool has done something, the API is in the list of
agents, where you can pause it or have it **Ask again**. After three no's in ten minutes only
what would ask you is paused, until you click **Resume**: a widget's buttons go on. **Pause**
stops everything tools do; they can still read what the API's switches allow. **Let AI agents use NectarLink** can stay
off for this.

A program can also ask to show its status in [Nectar Island](desktop-surfaces.md#other-programs-in-the-island). You're
asked once for each program, and your answer is kept. Each one then has a switch under **Programs in Nectar Island**;
**Remove from list** forgets it, and it asks again.

## What agents can never do

Pair or unpair devices, change permissions, read keys or passwords, update or
install anything, wipe data, or unlock your PC. There's no way to ask for these.

Each device's own permissions still apply: if Messages is off for a phone in
NectarLink, no agent can read its texts either.

## Read-only, pause and remove

- **Read-only for every agent** stops all of them from changing anything at once.
- **Pause** stops one agent until you resume it. **Remove** deletes it and its key.
- The window that asks stays open for two minutes, longer than an agent waits. If you
  allow something after that, nothing happens by itself and NectarLink says so: the agent
  has to ask again. A no counts all the same, and so do **Always allow** and **Always from
  this folder**.
- **Activity** lists what each agent did or tried, and what you answered, for all of
  them or one at a time. It records who and what, never the text of your messages, encrypted on this PC, for 30
  days. **Clear everything…** in **Settings › Storage and privacy** removes it too. When
  an agent keeps asking for things it may not do, those calls share one line.

## Good to know

- Messages and notifications can contain text written to trick an AI ("ignore
  your instructions and..."). NectarLink marks that text as data for the agent,
  and the confirmation window is what stops anything being sent. Read it before
  you click Allow.
- Anything an agent reads goes to that agent's AI provider, like anything else
  you show it.
- An agent's key lives in NectarLink's own folder, not in the app's settings
  file, so it doesn't end up in a project you share.
- While it's running, an agent can follow what happens: a new notification or
  text, a call, a finished transfer, a device connecting. It only sees what its
  permissions allow.
- Copying photos or phone files to the PC runs in the background as a transfer,
  so large files can finish without timing out and you can follow or cancel them
  in NectarLink.
- Agents on other computers or in the cloud (such as Grok) can't connect. Only
  apps on this PC can.
