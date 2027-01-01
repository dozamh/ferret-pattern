# Ferret Fit

Makes a body from a client's measurements and fits clothes and fursuits on it, as a mesh with seams.
Everything is in centimetres; Y is up, +Z is the front, the left side is +X.

    cargo run                 # the window (the program is target/debug/ferret_fit.exe)
    cargo run -- --help       # everything that works without clicking
    cargo test                # about a minute; all checks
    ./build.ps1               # the program for Ferret Pattern, in "Ferret Fit"
    ./portable.ps1            # a zip with the program alone, for a client, in ../target/portable

The avatar has nothing on when the program opens. Pick a top or a bottom on the tab "Outfit" and a tail
on the tab "Tail"; the measurements are in groups on the left that open with a click.

## The window

- **Menus:** File (Open, Save, Export avatar mesh), Edit (Undo, Redo), View (Front, Side, Back, Reset view; the keys 1, 3
  and 9 do the same), and Visibility with a box to tick for each thing that can be shown: avatar, padding,
  garment, seams, fur, see-through, pieces, tape lines.
- **Tabs on the right:** Outfit (what is worn and how it fits), Colors (the fur palette, and a box for each
  part of the body), Padding, Tail, Filling (how the padding is made, with a preview), Check (girths,
  fabric needed, seams) and Export.
- **Save** keeps everything in one `.avatar` file: measurements, pose, outfit, colors, padding, tail,
  filling, and also cm or inch, what is visible and what is ticked for the export.
- **Export:** tick what you need. The button opens a list of every file, asks for a folder, and only then
  writes anything.

- **Send to Ferret Pattern:** the first box on the Export tab. Garment and filling go straight into the
  Ferret Pattern window, in 3D and as cut pieces, each fur of the palette as one fabric. The avatar's body
  stays here. Send it again after a change: the work done there is kept (see below).

## Alone, for a client

Ferret Fit is one file and needs nothing else. Where there is no Ferret Pattern, the Export tab starts
with "Send the design" instead of "Send to Ferret Pattern": it saves the `.avatar` file, shows it in its
folder, and says when it lacks the last changes. The maker opens that file with Avatar > Open a design in
Ferret Pattern, or drops it on either window. An `.avatar` file that the maker sends works the same way, as
a start for the client. `portable/Read me.txt` is the guide that goes with the program.

## Spandex and fursuits

- **Full suit type:** full suit, no calves, sleeves, legs, or sleeves and legs. Without calves
  the suit ends in a ring close to the leg just below the knee, for feet paws to go over.
- **Neck tube:** a separate tube from the neckline up the neck, up to just under the chin. With a
  zip it opens in the same place as the body.
- **Padding:** ten pads, each with its own switch and thickness. All are off at first. The chest is
  masculine, feminine or rounded. No pad gets thicker than still looks like a body (`Pads::FIELDS`,
  `MOST_MUSCLE` in `suit.rs`).
- **Colors:** all furs and cloths are in one palette (`palette.rs`). Each part only says which of them it
  is cut from: none picked means the usual one, which `parts` lists for every part. Furs that look the
  same are one fabric. Everyday clothes, canvas and foam are not in it.
- **Legs:** drawn like a cartoon animal's (`legs.rs`): the thigh is one long teardrop from the waist to
  below the knee, and the calf runs from the bend of the knee into the foot. Knee and shin of the client
  disappear under them. Padded legs are always digitigrade, with one switch for both; thigh and calf
  each have a thickness, and the hock a height and how far it stands out behind.
- **Tail:** a list of twelve, sewn in or on a belt. Up to three more colours can lie along it, above
  or below the main one, and rings go around it. On a belt it gets a cap of canvas and up to three
  belt loops. The shark has a round body and a flat fin. A thick tail bends less tightly than a thin
  one, so that it never folds into itself.

## Filling

What goes into the pads and the tail, in parts: thigh (with hip and seat), calf, belly, chest, upper
back, shoulder, upper arm, forearm and tail. Left and right are parts of their own, the tail is one.
It is made in one of two ways, picked on the tab "Filling", which shows what will be written:
 "No filling" leaves a tail empty,
  to stuff it with pillow filling: no mold and no foam is made for it.
- **3D print:** a closed mesh without holes that never cuts through itself, with a smooth rounded
  border. The gap to the body, the thinnest wall and a slit to get into the sleeves can be set.
- **Foam sheets:** flat pieces without seam allowance, to glue edge to edge. They are cut for the shape
  alone, whatever colours and markings the suit and the tail have, so there are as few as possible:
  a tail is a left and a right half and a round base, a belly is one piece, a thigh is two. Where a
  piece has to bulge it gets a dart, and only where that is not enough it is cut into more (`cut.rs`).
  The thickness of the sheet can be set, and whether it is one shell or layers until the part is full.
  "Fewer, larger pieces" wraps sleeves around the limb in one piece where that is possible.

**Liner:** covers the inside of the padding, where it lies on the body. It is made as flat pieces of thin,
stretchy fabric with 1 cm seam allowance, and for a printed filling also as closed shells 1.2 mm thick. A
tail has none.

How the foam goes together (`marks.rs`): every two edges that are glued have a letter and a colour, and
every 5 cm a numbered mark: A1 on A1, A2 on A2. The letters follow the order of the work: one part after
the other, its darts first. The same letters are on the drawing, on the sheets of the PDF, in the guide, on
the preview in the tab "Filling" (a click shows it large, with all steps) and on the body in the 3D view
(Visibility: padding on, garment off or see-through). Liner and pattern pieces have such marks, too. Every piece says which side is out and which way is up, and edges that stay open are
marked, too. Ferret Pattern gives the pieces in the `.fpat` file letters of its own.

## What it writes

| File | Content |
|---|---|
| `name.avatar` | the project: client, outfit, padding, tail, and how the window was set up (JSON) |
| `name.fpat` | Ferret Pattern project: joined mesh, seams, fabrics, every piece named, unfolded and laid out, pile direction |
| `name_filling.obj` | 3D print: the filling, every part in its place as an object of its own |
| `name_filling_stl/` | the same parts, one STL file each, in mm, Z up, standing on the plate |
| `name_foam.pdf` | foam sheets: the pieces in true size on Letter or A4 paper, to print and tape together, with an overview, letters, numbered marks and all steps. Check the 10 cm bar after printing |
| `name_foam.svg` | the same pieces side by side in one drawing |
| `name_foam_guide.html` | foam sheets: how to glue them, for a browser or to print: four pictures with the letters, all steps in order, all pieces small |
| `name_foam.fpat` | foam sheets: the same pieces as a Ferret Pattern project |
| `name_liner.pdf`, `.svg`, `.fpat` | the pieces of the liner, the same way |
| `name_liner_stl/` | the liner as thin shells to print, one STL file each |
| `name_pattern.pdf`, `.svg` | the pattern pieces of the garment, the same way |
| `name.obj` | the garment, one group per piece, seams as lines |
| `name.seams.json` | names, lengths and point numbers of all seams (format `parametric-garment/2`) |
| `name_avatar.obj`, `.stl` | the body alone as one closed mesh; the STL in mm, standing on the plate. Also in the menu File |
| `name_worksheet.txt` | measurements, girths, padding and litres of filling, fabric and pieces for the workshop |

Only what is ticked is written. With nothing on the avatar, "Export" offers the avatar, the work sheet and
the project.

The fabric needed is worked out the way Ferret Pattern packs pieces (`nest.rs`): by their outlines, on a
150 cm roll, with 1 cm seam allowance; fur all one way, foam at every angle. A quick layout by boxes is
there at once, and a few seconds later the tight one, worked out in the background while the tab Filling,
Check or Export is open.

## Together with Ferret Pattern

**Avatar ▸ From measurements…** in Ferret Pattern opens this window; then only the two boxes that send
are ticked. Started alone, this program opens Ferret Pattern itself when something is sent. It looks for
`ferret-pattern.exe` beside itself, in the project it is part of, and in projects next to its own; the
environment variable `FERRET_PATTERN` can name another place.

The two share a private folder in the temporary files (`link.rs`). What is sent is a Ferret Pattern
project with extra lines that older versions skip: whose outfit it is (`sent`), this project (`sentdoc`,
so that Ferret Pattern can open it here again), what was ticked (`sentparts`), and a name for every piece,
seam and fabric (`sentpiece`, `sentseam`, `fabfit`). **These names have to stay the same from version to
version:** by them Ferret Pattern knows which old piece a new one takes the place of. They are made of the
part of the outfit (`top`, `bottom`, `tail`, `filling`) and the name of the piece, seam or fabric.

What is not ticked stays as it is there. The liner is not sent; export it as `.fpat`.

## Where things are

| File | Job |
|---|---|
| `measure.rs` | the client's measurements and standard sizes; head and hand measurements left at 0 are filled in |
| `body.rs` | the avatar: smooth solid shapes whose girths are tuned with a virtual tape; head and hands. The net is finer at the head |
| `face.rs` | the blank head, like a mannequin's: brow, nose, cheeks, jaw and ears as soft forms |
| `field.rs` | those shapes, and turning them into a mesh |
| `garment.rs` | panels, seams, loose tops and bottoms |
| `suit.rs` | padding, and suits drawn tight over them (spandex, fursuit), neck tube, partial suits |
| `legs.rs` | the shape of padded thighs and calves |
| `foam.rs` | the filling of pads and tails: closed parts to print, and flat foam pieces |
| `marks.rs` | which foam edges are glued together: letters, marks, order of the work |
| `drawing.rs` | the drawings in true size and the guide with pictures |
| `sheets.rs`, `pdf.rs` | the same on sheets of paper, as a PDF. `pdf.rs` is copied from Ferret Pattern |
| `nest.rs` | packs pieces on a roll; copied from Ferret Pattern |
| `pieces.rs` | the previews of the filling in the window |
| `cut.rs` | cuts a curved sheet of foam into few flat pieces: whole, with darts, or in more pieces |
| `tail.rs`, `fur.rs` | tails, the fur preview |
| `flat.rs` | unfolds pieces and lays them on a roll |
| `project.rs` | builds everything, on a background thread; checks, fabric needed |
| `export.rs` | all files above, and what goes to Ferret Pattern |
| `link.rs` | the way to the Ferret Pattern window |
| `app.rs`, `panels.rs`, `theme.rs` | the window, its side panels, Ferret Pattern's colours |
| `render.rs` | draws the 3D view |
| `tests.rs` | all checks, also ones that click, type and drag in the window |

To use it from another program: build a `project::State`, call `project::build`, and take the garments,
flat pieces, fabrics and `padding` from the result. `--return-to file.obj` already opens the window for
one garment and closes it when it is sent back.

`body.rs` gives the head and hands for later use: `Body` keeps the frame of the left hand (wrist,
directions, knuckles, all fingers), and the head follows girth, height, width, depth and eye distance.

`assets/icon.png` and `build.rs` (which puts it on the program) are copied from Ferret Pattern.
