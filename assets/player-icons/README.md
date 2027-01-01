# Player icons

The icons in the corner of the Discord status, one for each player in
`desktop/app/src/discord_presence/players.rs`. They aren't part of the app:
Discord fetches them from this folder on `main`, at
`https://raw.githubusercontent.com/offhive/nectarlink/main/assets/player-icons/<name>.png`.

- **Never rename or delete one.** Versions already out still point at it.
- A better picture under the same name needs no app update; it shows once
  Discord fetches it again.
- A new player needs its file here and a line in `players.rs`. A test checks
  that the two lists are the same.

## Format

256 × 256 PNG. Discord crops it to a circle, so the mark sits in the middle on
a full square of the brand's color, black or white, whichever reads better.

## Where they come from

The marks and colors are from [Simple Icons](https://simpleicons.org) 16.41.0,
which is under [CC0 1.0](../../LICENSES/CC0-1.0.txt). It lists one of them under
a license of its own: Vivaldi's, by Vivaldi Technologies, is
[CC BY 4.0](../../LICENSES/CC-BY-4.0.txt), from <https://vivaldi.com/press>,
drawn here in white on a square.

CC0 covers the drawings, not the brands. The names and marks are their owners'
trademarks. They're here only to say which player is playing, and don't mean
that anyone endorses NectarLink. An owner who wants theirs changed or gone can
open an issue; put NectarLink's own icon under that name rather than leave a
hole.

Players whose mark Simple Icons doesn't have, such as Microsoft Edge and Amazon
Music, have no icon here and show NectarLink's.
