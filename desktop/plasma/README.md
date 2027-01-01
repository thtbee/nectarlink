# NectarLink for KDE Plasma

A widget for Plasma 6: the phone and its battery in a panel or on the desktop. Clicked open, it shows each
paired device, rings it, lists and clears its notifications, and sends it the clipboard and files. Drop files on it, or paste them, to send them. How to use it is
in the [guide](../../docs/guide/desktop-surfaces.md#on-kde-plasma).

| Path | What it is |
|---|---|
| `package/` | The widget, as Plasma installs it |
| `package/contents/ui/Agent.qml` | The only place that runs a command: `nectarlink-agent widget` ([docs/api.md](../../docs/api.md#widgets-level-3)) |
| `package/contents/code/agent.sh` | Finds `nectarlink-agent`, however NectarLink was installed |
| `pack.py` | Checks the package and packs it into a `.plasmoid` |
| `messages.sh`, `po/` | Its texts, in every language of the app |
| `tests/` | Its tests |

```sh
python3 desktop/plasma/pack.py                                  # dist/Nectarlink-<version>-plasma.plasmoid
kpackagetool6 --type Plasma/Applet --install dist/Nectarlink-*.plasmoid
kpackagetool6 --type Plasma/Applet --upgrade dist/Nectarlink-*.plasmoid   # a newer one
systemctl --user restart plasma-plasmashell                     # Plasma keeps the old one loaded

python3 -m unittest discover -s desktop/plasma/tests
qmltestrunner -import desktop/plasma/tests/stubs -input desktop/plasma/tests
```

What to know before changing it:

- **Names, titles and paths are other people's text.** Every label is `Text.PlainText` (`pack.py --check`
  looks), and every word of a command goes through `quote()` in `widget.js`.
- **A new or changed text needs all its languages.** Run `messages.sh` (it needs gettext), then fill each
  `po/<language>.po`, in the app's own words where it has them. `pack.py --check` names what's missing. Its
  description in Plasma's list of widgets is in `metadata.json`. `pack.py` compiles the catalogues into
  `contents/locale/`, where Plasma looks for a widget's own.
- **It doesn't poll.** `--since` waits for a change, up to 20 seconds, and is run again. Plasma gives a widget a
  command's output only once the command has ended, so `--follow` can't work here.
- **The packages carry it** (`desktop/packaging/linux/install-plasma-widget.sh`), and the `.plasmoid` is a release
  file for the AppImage. Its version is the app's; `.github/scripts/set-version.sh` sets both.
- **`executable` is on its way out.** Plasma keeps it in Plasma5Support, for widgets that come from Plasma 5,
  but has no other way to run a command from QML (looked at in 6.8). A D-Bus interface in NectarLink would
  replace it, since Plasma's `org.kde.plasma.workspace.dbus` can talk to one.
