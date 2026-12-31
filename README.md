<p align="center">
  <img src="assets/icon.png" width="160" alt="Ferret Pattern logo">
</p>

<h1 align="center">Ferret Pattern</h1>

<p align="center">Unfold 3D models into true-size sewing patterns for fabric.</p>

![Ferret Pattern: a fursuit on the left, its pattern packed on the fabrics on the right](docs/ferret-pattern.png)

Ferret Pattern takes a 3D model (OBJ, FBX or STL), lets you cut seams on it, and
flattens every piece at its real size so it can be printed or traced and cut from fabric.
Navigation and editing follow Blender's habits, so it should feel familiar if you model there.

## Download

**[Download Ferret Pattern for Windows](https://github.com/dozamh/ferret-pattern/releases/latest/download/Ferret-Pattern-Windows.zip)** (64-bit, nothing to install or build)

1. Right click the zip, choose **Extract All…**, and keep the files of the folder together.
2. Open **ferret-pattern.exe**, then **File ▸ Open** a model, or drop a file on the window.

Ferret Fit and Ferret Capture are included: open them from the **Avatar** and **Capture** menus.
The programs are not signed, so Windows may show "Windows protected your PC" the first time.

## Features

- **Real-size unfolding**: each piece keeps the surface area it covers on the model; a colour
  map shows where the fabric would stretch or squeeze.
- **Seams drawn on the surface**: draw a seam exactly where you want it, freehand or point by
  point. It lies on the surface, not on the mesh edges, so the topology of the model does not
  matter. Drag a line, its points or its handles afterwards and the pattern follows. *Ring*
  cuts all the way around a part with one stroke, and
  Mirror cuts both sides at once. A line that starts or ends on the end of another one becomes
  part of it. The center line of the model shows when the mouse is near it, and lines snap to it. *Suggest seams* gives a starting point to edit.
- **Marking and relief seams**: tag a seam as *Marking* (eyes, patches, colour changes) or as
  *Relief* (a cut that only lets the piece lie flat, with its own seam allowance). They still
  cut like any seam. The *Seams* button over the 3D view hides the rest, so only the markings
  show. Lines drawn while the stretch colours are on become relief seams.
- **Parts of a line**: click a picked line again to pick only the stretch between two of its points
  or crossings (Shift click adds more), then tag or delete just that part. Right click a line to
  split it into two lines at a point, at a crossing or anywhere else.
- **Mirror**: one button at the bottom of the tool shelf. While it is on, lines, fabrics and
  grain change on both sides of the model; turn it off to work on one side only.
- **Point tool**: point at the model and see the same place on the flat pieces, or the other way
  around. Click to leave the point there.
- **Overlap warning**: where a flat piece would cover itself the part turns red, with a warning.
- **Only your lines cut**: a model is unwrapped as it is, and every line you draw cuts it. Switch
  on *Add opening seams where a piece can't lie flat* (Unwrap menu) if you want help with that.
  *Don't cut here* keeps a line as a guide on the pieces and in the exports.
- **Pieces from photos**: photograph paper patterns next to a size reference and send them, at
  true size and with their arrows and match marks, straight to the 2D view to plan how much
  fabric they need. No 3D model needed. Go back to the photos and change them at any time, and
  your work here is kept (Windows; see below).
- **Garments from measurements**: dress a client's avatar in Ferret Fit and send the garment and
  its filling here, already cut into pieces. Change it there later, and your work here is kept.
- **Fabrics**: every fabric has its colour, seam allowance, selvage margin, notes and its own canvas
  in meters, yards, an exact piece of fabric you own, or printer paper.
- **Layout**: tight packing (all fabrics, or one with its *Pack* button): pieces lie in each
  other's curves, notches and holes and may touch. It looks for a few seconds in the background
  and never makes your own layout longer; *Best fit* lets pieces without a set grain turn. Also pins for pieces that
  must stay where they are, drag and rotate pieces by hand, pieces never overlap,
  grain direction per piece (type it, or drag across the piece on the model with the Grain
  tool). Grain lines show only on the pieces where you set the grain. A piece cut in two passes
  its grain on to both parts. Flip (mirror) per piece or automatically per fabric.
- **Fur preview**: give a fabric a pile (Bare, 1.5, 4, 6 cm or your own length, density,
  structure and bend) and see the strands on the model, lying along each piece's grain, in soft
  ambient light.
- **Fabric colours in the tool shelf**: select a piece and click a colour to cut it from that
  fabric; *+* adds a fabric from a colour.
- **Printing at home**: lay a pattern on A4 / Letter / A3 / … sheets. Big pieces are split
  across sheets with matching marks so the sheets tape together. Set your printer's safe zone
  and calibration (print the test page and measure it), check the print preview, and export
  every sheet in one PDF (crosshair corners, 50 mm scale check bar) or one SVG per sheet.
- **Matching seam letters** on the model and on the pattern, side lengths and piece sizes
  (with and without seam allowance), and a list of the seams to sew.
- **Geometry**: subdivide (smooth or simple) and go back down while keeping seams; set the
  model's size by its bounding box.
- **Export**: SVG (true size), one PDF or one SVG per sheet for printers, DXF, and OBJ with the pattern as UVs.
- The app asks before it closes or opens something else over work that is not saved.
- Projects save to `.fpat` files (plain text). 300 undo steps.

## Controls

| Where | Action |
| --- | --- |
| 3D view | left drag on empty space or Alt drag anywhere: orbit · right drag: pan · wheel: zoom |
| 3D view | always on the left, and K: *Draw*: drag to draw freehand (Shift: straight line), or click points (Shift click: corner) · *Line*: drag a straight line, or straight between clicks · *Ring*: drag across a part to cut all the way around (Shift: straight) |
| 3D view | start on the open end of a line to go on with it · drag an end onto another end to join them |
| 3D view | while drawing: click the first point to close · Enter or double click: finish · Backspace: undo a point · Esc: cancel · Ctrl: no snapping |
| 3D view | **Select (V)**: drag a line, its points or its blue handles (Shift: the handle snaps to the center line or another line) · double click: add a point · Delete: remove · right click: more |
| 3D view | Grain tool: drag across a piece to set its grain and fur direction (snaps to the center line, Ctrl: no snapping) · ≋ Fur: fur preview |
| Both views | Point tool (P): the same place in both views · click: leave the point · Esc: remove it |
| 3D view | U: unwrap menu · numpad 1/3/7: views · Home: frame all |
| 2D view | drag a piece to move it · left drag on empty space: box select · right drag: pan |
| 2D view | G move · R rotate · Ctrl M mirror · Ctrl P pack |
| 2D view | right click, or the pin on a piece's card: pin it, so packing leaves it where it is |
| 2D view | Delete removes picked photo pieces · right click: copy them, or copy them mirrored |
| Pieces | F2 rename · F3 fabric · F4 direction |
| Anywhere | Ctrl N new project · Ctrl O open · Ctrl Z / Ctrl Shift Z undo/redo · Ctrl S save · N sidebar · T tools |

## Pieces from photos

![Ferret Capture: pattern pieces found in a photo, with their fur arrows](docs/ferret-capture.png)

**Capture ▸ From photos…** opens Ferret Capture in its own window. Open or drop your photos,
calibrate them (it explains how), check the outlines and the arrows and ticks it found, then
press **Send to Ferret Pattern**. Every arrow and tick it found goes along, so remove wrong ones
there. The pieces are packed on the fabric, each turned so that its arrow runs up the fabric.

To change something later, choose **Capture ▸ Change the photo…**, **Change in Capture…** in the
Pieces tab, or right click a piece. The photos open in Ferret Capture as you left them, also from
a saved project. Send again, and the pieces are updated here: they keep their place, name,
fabric, colour, pin and a direction you set by hand. Pieces you removed here stay away
(**Capture ▸ Bring back** returns them), and Ctrl Z undoes an update. For this a project file
holds a copy of its photos: it is larger, and whoever gets the file can see them.

If the paper outline already has its seam allowance, tick **Outline is the cut
line** in the Pieces tab.

Closing Ferret Pattern closes Ferret Capture too. If it has work that you did not send or save,
it asks first: send it, save it as a session, or let it go.

A JSON exported from Capture opens with **File ▸ Open** too, but without
the photos. Ferret Capture started on its own opens Ferret Pattern when you send.

## Garments from measurements

![Ferret Fit: a fursuit fitted on an avatar made from measurements](docs/ferret-fit.png)

**Avatar ▸ From measurements…** opens Ferret Fit in its own window. Type a client's measurements,
dress the avatar, and send the outfit from the **Export** tab (**Send to Ferret Pattern…**). The
garment and its filling come in as 3D models, cut into named pieces that lie on new fabrics with
the colors they have in Ferret Fit. Parts of the filling that are made to be 3D printed come as
3D shapes only.

**Hand paws**, **feet paws**, a **tail** and **padding** are ticked on the **Outfit** tab. Each has a
tab of its own while it is on. What you take off or change for another style comes back the way you
left it, also from a saved project. Paws are made to the client's own hands and feet:

- Hands with 4 or 5 fingers, or hooves. The opening is as big as the wrist, without a zip; the hand
  can come out at the fingers or at the wrist, where the cloth is only cut open. The paw follows the
  shape of the hand, with the client's fingers in the middle of its own, and there is no stuffing in
  it until you add some. Every finger is a round lobe of its own: the pattern is cut for a wide open
  hand, and when the hand closes the fingers lie over each other. **Open the hand**, under **Pose**,
  closes or spreads them in the view, to see where they join.
- Feet as low paws, digitigrade high paws, hooves or socks, with a bottom of fur or of foam. The
  front is one big round piece, cartoon style, with 3 to 5 toes as soft lines on it, or a hoof with
  one straight cleft; how high they are, how big the front is and how deep the lines are can be set.
  Heel and instep always pass through them. Socks have paw prints below.
- Digitigrade feet have the filling of the calf and the hock in them, and the suit has none there.
  It is behind the leg; in front there is only a thin wall that holds the shape. Hooves and socks
  can have it too. Low paws have only a height.
- Claws of 1 to 10 cm, from blunt to as pointed as a needle, sewn or 3D printed. A printed claw is
  on a round plate with holes: the plate stays inside, is sewn on through the holes, and the fur
  lies in the groove above it.
- On top of the suit or sewn into it, with a lining, stuffed toes and pads, and hooves of cloth or
  3D printed. The right paw can have other colors than the left one. The legs of a suit end where
  the feet paws that are sewn to them begin.

**Filling**, **Fur** and **See-through** are switched in the bar at the top; all else that can be
shown or hidden is under **Visibility**.

**Avatar ▸ Change …'s outfit…** opens the same outfit in Ferret Fit again, also from a saved
project. Change it there and send it again:

- What you did not touch follows Ferret Fit: shapes, colors, new and removed pieces, the layout.
- What you changed stays: names, fabrics and allowances, grain, flipped, pinned and moved pieces,
  relief and marking seams, seams you took out.
- Lines you drew or reshaped are moved onto the new shape, to the same place of the same piece.
  When that piece is gone, the line goes too, and a message says how many.
- Pieces that changed shape and no longer fit where they lay move to the nearest free spot.
- Subdividing and resizing of the model start over: the outfit comes in as Ferret Fit made it.

Ctrl Z takes the whole update back. The project file then also holds the client's measurements,
so that it can be opened in Ferret Fit again. Keep that in mind before you pass the file on.

With another model open it asks first: add the outfit behind it, open it as a new project, or not
now. Closing Ferret Pattern closes Ferret Fit too, after asking about work you did not send.

## Build it yourself

Only needed to change the programs, or to run Ferret Pattern on Linux.

You need [Rust](https://www.rust-lang.org/tools/install) (stable).

```sh
cargo build --release
```

The program is `target/release/ferret-pattern` (`ferret-pattern.exe` on Windows, with its
icon built in). Run it and open a model with **File ▸ Open**, or drop a file on the window.

Linux needs the usual window and file-dialog libraries (for example on Debian/Ubuntu:
`libgtk-3-dev libxkbcommon-dev libwayland-dev`).

Try it without a model of your own:

```sh
cargo run --release -- --sample tote      # also: beanie, sleeve, pillow
```

The two other windows are programs of their own, in [avatar](avatar) and [capture](capture)
(Windows, 64-bit Python 3.12):

```powershell
avatar/build.ps1
python -m pip install -r capture/requirements.txt
capture/build.ps1
```

Pushing a version tag such as `v0.1.0` builds the download on GitHub.

## Tests

```sh
cargo test
```

In `avatar`: `cargo test` too. With `FIT_SENDS=folder` its tests write real outfits there, and the
tests here try them when the same variable is set.

In `capture`: `python tests.py`, `test_auto.py`, `test_batch.py`, `test_marks.py`, `test_link.py`.

## License

[MIT](LICENSE)
