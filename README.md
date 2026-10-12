# procreate-toolbox

![](assets/app-icon/icon-256.png)

View, convert and inspect Procreate (`.procreate`) files on macOS and Linux.

- **convert** a drawing to PNG, JPEG, a layered PSD, or the recorded timelapse as MP4
- **info** prints document metadata and the layer tree, as text or JSON
- **view** opens a viewer with zoom, pan, rotation, layer toggles and export

## Install

Binaries are compiled by CI and available from releases. The project can be build from source with a recent stable Rust toolchain (1.99 or newer):

```sh
cargo install --path crates/cli
# command line only, without the GUI and its dependencies:
cargo install --path crates/cli --no-default-features
```

On Linux the GUI needs the usual windowing libraries: on Debian or Ubuntu,
`libxkbcommon-dev libwayland-dev libx11-dev libxrandr-dev libxi-dev libgl1-mesa-dev libgtk-3-dev`.

## Usage

### convert

```sh
procreate-toolbox convert drawing.procreate drawing.png
procreate-toolbox convert drawing.psd drawing.procreate      # either order works
procreate-toolbox convert drawing.procreate out.bin --format jpg --quality 85
procreate-toolbox convert drawing.procreate drawing.png --transparent
procreate-toolbox convert drawing.procreate drawing.mp4
procreate-toolbox convert drawing.mp4 drawing.procreate --force
procreate-toolbox convert drawing.procreate out.bin --format mp4
```

Whichever path is the `.procreate` file is the input. Files without that extension are detected
by their contents. The output format comes from the other path's extension (`png`, `jpg` or
`jpeg`, `psd`, `mp4`) unless `--format` is given. Existing files are only replaced with `--force`.

MP4 exports the complete recorded timelapse at its original quality and speed, without
re-encoding or applying canvas, layer, or viewer edits. `--quality` and `--transparent`
are rejected for MP4. Compatible H.264 and HEVC segments may change decoder configuration;
codec family, timescales, display dimensions, and embedded transforms must agree.
Composition-time origins and edit media times are rebased together to preserve presentation
timing at segment boundaries. Corrupt or incompatible segments are reported by name. Files without a recording report an error.
MP4 exports validate ZIP integrity and publish atomically, preserving an existing output on failure.
The viewer offers **Export Timelapse as MP4…** in the File menu and export dropdown.

The default `timelapse` feature is forwarded explicitly by the CLI and viewer. No FFmpeg
installation is required for exports or release packages. For a CLI with timelapse but no GUI:
`cargo build -p procreate-toolbox --no-default-features --features timelapse --locked`.
Use `--no-default-features --features gui` for a viewer without timelapse, or
`--no-default-features` for image-only CLI builds. These builds report that MP4 requires
`timelapse`; segment-count metadata remains available.

Optional independent real-file validation (requires FFmpeg and ffprobe):
`python3 scripts/verify_timelapse.py target/debug/procreate-toolbox samples`.
It checks encoded packet hashes, timing, keyframes, segment boundaries, presentation duration,
and full decoding of the four reference drawings. Keep real drawings in ignored `samples/`.

### info

```text
$ procreate-toolbox info IMG_1552.procreate
Name:          IMG_1552
Author:        (none)
Canvas:        2088 x 3000 px at 72 dpi
Orientation:   0°
Flipped:       no
Background:    #e1a52aff
Color profile: sRGB IEC61966-2.1
Strokes:       3400
Time spent:    8h 22m
...

Layers, top to bottom:
  [x] Foreground     Normal    100%              1359x2183 at (0, 817)
  [x] Shadows        Hard Mix  20%   clipped     385x959 at (0, 1828)
  [x] Highlights     Normal    100%  alpha-lock  1066x1146 at (0, 1581)
  ...
```

`--json` prints the same information as JSON, including layer UUIDs and content bounds.

### view

```sh
procreate-toolbox view drawing.procreate other.procreate
```

Opens each file in a tab. You can also drop files onto the window, or launch the macOS app
from Finder.

| Action              | Shortcut                                     |
| ------------------- | -------------------------------------------- |
| Open, export        | ⌘O, ⌘E (Ctrl-O, Ctrl-E on Linux)             |
| Close tab, next tab | ⌘W, Ctrl-Tab                                 |
| Zoom                | Pinch, ⌘ and scroll, or the `=` and `-` keys |
| Pan                 | Drag, or scroll                              |
| Fit, actual pixels  | `0` or double-click, `1`                     |
| Rotate view         | `R`, Shift-R                                 |

The layers panel toggles visibility and edits opacity and blend modes; the canvas and any export
from the viewer reflect those changes. Nothing is ever written back to the `.procreate` file.

## Library

`crates/core` (`procreate-toolbox-core`, imported as `procreate`) reads documents, composites
them on the CPU and writes the export formats:

```rust
use procreate::{Document, CompositeOptions, export::{ExportOptions, Format}};

let mut doc = Document::open("drawing.procreate")?;
println!("{:?}", doc.info()?);
let image = doc.composite(&CompositeOptions::default())?; // image::RgbaImage
doc.layers.retain(|node| !node.hidden());
doc.export("drawing.psd", Format::Psd, &ExportOptions::default())?;
```

## Development

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

To QA against your own files, put copies in `samples/` (ignored by git) and run:

```sh
PROCREATE_SAMPLES=samples cargo test -p procreate-toolbox-core -- --ignored
```

This compares every composite with the thumbnail Procreate stores in the file and exports each
format. To render the viewer UI to PNGs without a display:

```sh
PROCREATE_TOOLBOX_UI_SHOTS=/tmp/shots PROCREATE_SAMPLES=$PWD/samples \
  cargo test -p procreate-toolbox-viewer render_screenshots -- --ignored
```
