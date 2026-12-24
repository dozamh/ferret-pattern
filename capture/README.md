# Ferret Capture 0.9 | Windows

Opened from Ferret Pattern (**Capture ▸ From photos…**) it has a **Send to Ferret Pattern** button: every outline goes to the 2D view with all its arrows and ticks, and sending again updates the pieces there. **Capture ▸ Change the photo…** in Ferret Pattern opens sent photos here again, with their calibration, outlines and marks. It closes together with Ferret Pattern. Before closing, it asks about photo work that is neither sent nor saved: **Send to Ferret Pattern**, **Save session**, **Don't save** or **Cancel**. Started on its own, it opens Ferret Pattern when you send.

Run FerretCapture.exe. No installer, network service or Ferret Pattern installation is required. The app starts empty. Keep the executable alongside its _internal folder. To move it, copy the whole Ferret Capture directory.

## Multiple photos

1. Click Open and select one or more photos with Ctrl or Shift. You can also drop several files on the window. Opening more photos adds them to the current session. You may pass several photo paths at launch.
2. Each image is calibrated independently with its own reference. Select a photo from the top dropdown, or press Ctrl+Page Up or Ctrl+Page Down. A photo marked Calibrate needs a reference. Finish or cancel an open trace before switching.
3. Inspect the current image, fine-tune its outlines and check a known length. Changing settings, detecting again, applying calibration and undoing edits affect only the active photo. The × beside the selector removes that photo from the session after confirmation. The source stays on disk.
4. Save session stores all photos and their individual calibration, pending points, detection settings, geometry and names. Open a single .fscan separately to restore the session. The new format reads earlier single-photo sessions. Keep a separate copy if you need to use an earlier app version.
5. Export all writes one SVG, DXF or JSON. If a photo has pending calibration or no pieces, the app opens it for review. Finish calibration or remove the photo before exporting. Every outline counts, so remove duplicate pieces if you photographed them more than once. Use fully visible pieces in each shot. The app does not stitch partial photos together.

Multi-photo exports preserve scale, orientation and the layout within each photo. The app aligns photo groups along the top with 20 mm of clear space between adjacent groups. It does not nest or rotate pieces. SVG uses a group per photo, DXF uses a separate layer per photo, and JSON includes the photo number and source filename. Single-photo exports retain their original coordinate convention.

## Review fur direction and matching marks

After checking the outlines, open **3 Marks** for each photo. Capture looks for arrows and short ticks near the edges as soon as it has the outlines. All of them are sent and exported, also those you did not check, so remove wrong ones. It finds no other pen lines and no writing. Zoom in with the wheel. Dark pen on light tape works best. Folds, shadows and printed lines can look like marks. Check for missed faint strokes and reversed arrows.

1. Click a mark in the photo or list. The selected mark is orange. A dashed line and a question mark in the list mean that you did not check it yet. Choose **Accept** to mark it OK, **Unaccept** to return it to review, or **Remove** to discard it.
2. Drag either endpoint to adjust length and direction, or drag the line to move it. **Reverse** flips a fur arrow. Edits are accepted automatically. Ctrl+Z undoes an edit and Ctrl+Y redoes it.
3. For a missing mark choose **Draw arrow** and drag from tail to tip in the direction the fur lies. For **Draw tick**, drag from the edge inwards. Give matching ticks the same optional code, such as A1. Capture finds individual strokes and leaves pairing to you.
4. **Accept photo** accepts all remaining suggestions on this photo after confirmation. **Re-scan ink** keeps accepted marks and replaces pending ones. It may suggest deleted marks again. Calibrating or detecting outlines again keeps the names and the accepted marks of pieces that are still in the same place.

**Save session** keeps both pending and accepted marks with the original photos. **Export all** and **Send to Ferret Pattern** include both. Check each photo before exporting. Ticks are drawn as annotations and leave the cutting outline intact.

SVG stores marks as separate paths. DXF uses FUR_DIRECTION and MATCH_MARKS layers with lines and optional text labels. JSON keeps marks with each piece. Each mark has a kind (fur or tick) and two points in millimetres, with X right and Y down. Fur points run from tail to tip. For multiple photos, marks move with their pieces.

## Automatic calibration

Open the original JPEG or drop it into the window. When a reliable reference is found, Capture goes directly to editable outlines. Select Calibrate to inspect the detected reference. Existing .fscan files retain their saved geometry. To rescan a session, choose Calibrate > Auto-detect references and then Calibrate + detect after checking the proposed points.

- Ferret markers take priority when IDs 0–3 form the expected board. The automatic preset assumes 800 × 600 mm between centres and checks the observed marker edges against 60 mm. For a custom setup, verify centre spacing and enter the actual measurements. If the board is incomplete, the app will look for cards.
- Cards use the dimensions of standard ID-1 cards, 85.60 × 53.98 mm. Lay two or more flat cards far apart with full edges visible. Three or four around the pieces are a good starting point. Plain contrasting cards avoid exposing personal information. Card orientation can vary.
- The detector fits straight lines along card edges and checks which rectangles agree under one perspective transform. All matching cards contribute to the final fit. Calibration masks those cards from outline detection. A lookalike rectangle may be selected if it agrees with the others. Check the highlighted cards before relying on measurements.
- Drag any card corner to adjust it. Right-click inside a card to remove that card. Click four new corners clockwise, starting along the long edge, to add another card. Applying changes regenerates the outlines. Save edited work first.
- If fewer than two consistent cards are found or the references disagree, choose a manual reference. A single card cannot be distinguished from another rectangle by its physical size in an uncalibrated image.
- Test with the original resolution. Downsampling, reflections, hidden edges and patterned backgrounds can make detection unreliable.

## Photo test

Opening the original IMG_5243.jpeg automatically located both references and detected eight exterior contours. IMG_5243-review.fscan includes five arrow suggestions and 28 possible matching ticks, none checked yet. In this example, Background contrast uses threshold 46, minimum area 8 cm² and simplification 1.8 mm. Click Detect outlines after changing settings. Undo restores the previous geometry.

- Check the protruding paper around the tape, particularly pieces 01 and 08. The detector follows the visible silhouette. It cannot decide which layer is the intended edge.
- Open darts can be captured. Check narrow slits and the two deep notches of piece 02 by zooming in. Touching pieces may appear as one. Trace replacements before removing the original.
- Use Measure on a physical span other than the reference cards. Try the bottom straight edge of piece 06. Verify with a real ruler before trusting the scale or cutting material.
- The session includes a PNG copy of the input photo including the cards. Keep it private. The shape exports do not include pixels. For future work use plain printed rectangles or blank cards.

## Capture your own

Lay flat pieces apart, fill the frame, use the main lens, avoid glare, and take a near-overhead photo. Use JPEG, PNG, BMP, WebP or TIFF. Convert HEIC before opening. Very large photos are resized to a maximum side of 6000 pixels. Pick one reference method.

1. Ferret markers. Use the matching printable sheet and all four black markers in the specified positions. Check the actual centre spacing. Outlines must stay within the rectangle and clear of each marker by 47 mm along at least one axis.
2. Frame. Click the corners of a measured rectangle around the pieces clockwise from top left. This crops to that rectangle.
3. Reference beside pieces. Click a known rectangle from top left clockwise, entering its width and height in the orientation shown. Use a large reference. Small ones give poor accuracy far from their edges.
4. Overhead. Mark the ends of a known span and set the distance. This only scales the image.
5. Cards. Place at least two rectangles of the same known dimensions in opposite areas of the image. For each one click four corners clockwise, starting along a long edge. For portrait cards start at the top right and move down. For landscape start at the top left and move right. Estimate square corners at the intersection of straight edges. Zoom, drag to adjust and right-click to undo a point. Cards are masked in the corrected view. The model fits the edges and diagonals jointly. It does not correct lens distortion or pieces lifting off the floor.

Calibrate + detect opens a perspective-corrected view in millimetres. Check the scale against a separate ruler or known dimension. The field readout is for the image, not selected material.

## Inspect and edit

- Wheel zooms at the pointer. Middle drag or Alt + left drag pans. F fits the view.
- If detection fails, pick empty background, click Detect outlines, then adjust threshold. In Background contrast mode raising threshold excludes weaker differences. In Neutral pieces on colour increasing threshold admits more saturated material. Light and dark modes use a grayscale cutoff. Larger simplification means fewer vertices.
- Select an outline. Drag a vertex, click an edge to insert a vertex, or right-click a vertex to remove it. Type a name and press Enter. Remove or Delete discards the selected shape. Ctrl+Z and Ctrl+Y undo and redo outline edits.
- Trace adds a closed polygon. Click around the edge, right-click to back up and press Enter to close. Esc cancels. Measure uses two clicks. Turn Photo off to inspect only geometry.
- Outlines touching the field boundary or reference mask can be skipped. Outer loops only. Internal cuts, holes, handwriting transcription and seam allowances are outside this prototype.
- Ctrl+S saves a local .fscan session. Ctrl+E exports all outlines without adding allowance. Sessions include copies of all photos. Keep them private. Undo history and unfinished traces are temporary.

## Output and integration

SVG has explicit millimetre dimensions and a 2 mm artboard margin. Print at actual size. DXF uses closed lightweight polylines with millimetre units and Y up. JSON contains named closed loops in mm with X right, Y down. The first point is implicitly connected to the last. The app checks for crossed or collapsed polygons before exporting.

Ferret Pattern and this window share a private folder in the temporary files (`link.py`, and `link.rs` and `capture.rs` in Ferret Pattern). `send-*.json` is a JSON export with an entry for each photo (`session`), so that it can be opened here again, and the ids of photos that were removed (`dropped_ids`). The pictures lie beside it as `photo-<id>.img`. Ferret Pattern deletes the file once it took the pieces; `no` holds the reason if it did not. `open.json` names photos to open here and the piece to show. Pieces keep their id through every change: by it Ferret Pattern knows which piece to update.

## Build and test

Tested with 64-bit Python 3.12 on Windows. From this source directory in a clean environment run

    python -m pip install -r requirements.txt
    python tests.py
    python test_auto.py
    python test_batch.py
    python test_marks.py
    python test_link.py
    python capture.py
    python -m PyInstaller FerretCapture.spec

The executable supports an offscreen smoke test with --self-test. An optional second argument gives the path of the original IMG_5243.jpeg for a regression check of both auto-detected cards, eight outlines and all three export formats. The source archive omits personal photos and sessions.
