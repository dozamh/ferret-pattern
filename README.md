<p align="center">
  <img src="assets/icon.png" width="160" alt="Ferret Pattern logo">
</p>

<h1 align="center">Ferret Pattern</h1>

<p align="center">Unfold 3D models into true-size sewing patterns for fabric.</p>

![Ferret Pattern: the model on the left, its pattern laid on the fabric on the right](docs/screenshot.png)

Ferret Pattern takes a 3D model (OBJ, FBX or STL), lets you cut seams on it, and
flattens every piece at its real size so it can be printed or traced and cut from fabric.
Navigation and editing follow Blender's habits, so it should feel familiar if you model there.

## Features

- **Real-size unfolding**: each piece keeps the surface area it covers on the model; a colour
  map shows where the fabric would stretch or squeeze.
- **Seams in 3D**: click, Shift-click a shortest path, Alt-click or triple-click a loop, paint
  with the Seam tool, auto seams by angle, and mirrored cutting across X, Y or Z.
  Live unwrap updates the pattern while you cut.
- **Fabrics**: every fabric has its colour, seam allowance, selvage margin, notes and its own canvas
  in meters, yards, an exact piece of fabric you own, or printer paper.
- **Layout**: automatic packing, drag and rotate pieces by hand, pieces never overlap,
  grain direction per piece, flip (mirror) per piece or automatically per fabric.
- **Printing at home**: lay a pattern on A4 / Letter / A3 / … sheets. Big pieces are split
  across sheets with matching marks so the sheets tape together; export one SVG per sheet.
- **Matching seam letters** on the model and on the pattern, side lengths and piece sizes
  (with and without seam allowance), and a list of the seams to sew.
- **Geometry**: subdivide (smooth or simple) and go back down while keeping seams; set the
  model's size by its bounding box.
- **Export**: SVG (true size), per-sheet SVG for printers, DXF, and OBJ with the pattern as UVs.
- Projects save to `.fpat` files (plain text). 300 undo steps.

![Pieces cut from two fabrics, one of them tiled on printer sheets](docs/screenshot-paper.png)

## Build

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

## Controls

| Where | Action |
| --- | --- |
| 3D view | left drag on empty space: orbit · left drag on the model: box select · right drag: pan · wheel: zoom |
| 3D view | click edge · Shift click: path · Ctrl click: add/remove · Alt click or triple click: loop |
| 3D view | Ctrl E: seam menu · Tab: edges / pieces · U: unwrap menu · numpad 1/3/7: views · Home: frame all |
| 2D view | drag a piece to move it · left drag on empty space: box select · right drag: pan |
| 2D view | G move · R rotate · Ctrl M mirror · Ctrl P pack |
| Pieces | F2 rename · F3 fabric · F4 direction |
| Anywhere | Ctrl Z / Ctrl Shift Z undo/redo · Ctrl S save · N sidebar · T tools |

## Tests

```sh
cargo test
```

## License

[MIT](LICENSE)
