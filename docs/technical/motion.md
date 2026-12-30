# How the Desktop App Moves

Things come from somewhere and go back there; what stays moves, what's new appears; a click is
answered at once and never waits for a movement to end. The numbers are in `docs/design/tokens.json`
(`motion.desktop`) and reach QML through `Theme`. A page never has one of its own.

## The pieces

All in `desktop/app/qml/components`, each with its use in its first comment.

| For | Use |
|---|---|
| A page | Nothing: `PageHost` does it, by the pages' order in the side bar |
| Rows and cards in a `Column`, `Row`, `Flow` or `Grid` that close a gap or make room | `Glides {}` as its first child |
| A row that's dismissed there | `glides.leave(row, () => takeItOutOfTheModel())` |
| Rows in a `ListView` or `GridView` | `Glide { id: glide }` in the delegate, `ListView.onAdd: glide.come(0, Theme.rowTravel)`, and `remove: RowLeaves {}` on the view. With `reuseItems`, also `ListView.onPooled: glide.aside(index < 0)` and `ListView.onReused: glide.anew()`, or rows glide as you scroll and one that went can stay on the screen |
| A card or a dialog that gets taller or shorter | Nothing: `Card` and `Sheet` do it. `Glides` in its column moves the rows below along |
| A `ListView` that's moved by something above it, filled anew, or scrolled by the page to its end | `ListGlides { view: … }` beside it: its rows go along, or are just there |
| Something that opens under its header | `Grow { open: … }` |
| Another content in the same place (a section, a tab's page) | `Glide { id: turn; item: content }` and `turn.come(0, Theme.pageTravel)` from the way you went |
| A chat out of its row, a photo out of its thumbnail | `Opener`, with `carries` for what flies along |
| A menu, a dialog | `ContextMenu`, `Sheet`. Around a `ContextMenu`, follow its `shown`, not its `opened` |
| A menu or panel of another shape, out of its button | `PopOut`. Its `shown` is for what's seen, your own `opened` for keys and clicks |
| The mark of what's picked: tabs, segments, pills, a side list | `Marker` |
| Something on its way out that must not be clicked any more | Nothing for a page, a row, a dialog or a `Grow`: they have a `Shield`. Not `enabled: false`, which turns its buttons grey |
| A press, a check, something small | `Lively on scale {}` |
| A number or a short label that changes | `ChangingText` |
| Anything else that carries text and moves | `Picture`, moved by a `MotionSpring` |

## What to know

- **`Theme.reduceMotion` is the one answer to "may it move?"**: the setting or the system's, battery
  saver, no graphics card, or a remote desktop. Then things only fade, in `Theme.fadeFast`. The pieces
  look at it themselves.
- **The layout is always done at once.** `Glide`, `Grow` and `Card` only draw the way there. So `y` and
  `height` are the final ones from the start: never animate them.
- **Text only sits on whole pixels** and ticks when it's moved bit by bit. What carries text moves as
  one picture (a layer), made in the frame before the movement and gone after it. `Picture` lines it up
  with the screen's pixels: with a solid `background` it's identical to the live page.
- **Without a graphics card a layer is black** behind what's in it once it's fully there. The pieces make
  none then (`Theme.pictures`). The QML tests draw that way too, off screen: a picture of one, taken while
  something moves, shows that black and the app doesn't.
- **Nothing exists at rest**: no running animation, no timer, no layer. The springs are made when
  something moves. `scripts/perf/page-switch.ps1` and `tst_motionpieces.qml` check it.
- **While a page comes in or the window changes size** (`MainWindow.placing`), rows and cards take their
  places at once.
- **Models keep their rows.** A list that's replaced whole has nothing that moved, and all of it comes in
  as new: `SyncModel { rows: … }` turns a plain list into inserts, removes and moves.
- **A list that gets shorter at its end takes its view back with it**, all at once. Tell the rows'
  `Glide` with `shift(0, by)`, as the Shelf does, and they're drawn from where they were.
- **What has to be read at once stands still.** A code to scan or compare has
  `readonly property bool holdsStill: true`, and `Glides` leaves it alone.
- **A changed place is told to every item in it, hidden ones too.** For a page as big as Settings that's
  0.7 ms each time, so don't move or resize what holds a page more than once a frame.
- An item's layer adds a hidden item beside it, so its parent's `children` change while it moves.
  Don't rebuild something for each change of `children`.

How to measure it is in [measuring-smoothness.md](measuring-smoothness.md).
