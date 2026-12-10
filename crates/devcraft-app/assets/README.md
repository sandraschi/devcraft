# devcraft-app icon

Original DevCraft mark: deep teal board, cream diamond outline, coral
node dot. Drawn for this repo, no third-party artwork.

| File | Role | How it is made |
|---|---|---|
| `devcraft-icon.svg` | Source of truth | Hand-written, edit this to change the mark |
| `icon-256.png` | Runtime window/taskbar icon | `python gen-devcraft-icon.py`, served via `SuiteApp::icon_png` in `src/main.rs` |
| `../windows/app.ico` | Explorer exe icon (16/32/48/256) | `python gen-devcraft-icon.py`, linked via `../windows/app.rc` |

After editing the SVG, re-run `gen-devcraft-icon.py` from this directory and move
the fresh `app.ico` into `../windows/` (the script writes both files beside
itself; the `.ico` lives in `windows/` so the `.rc` reference stays short).
`bundled_window_icon_decodes` in `src/main.rs` fails CI if the PNG stops decoding.
