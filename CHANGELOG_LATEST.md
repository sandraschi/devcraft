## 0.6.1 - 2026-12-10

- **Today hero wraps and explains itself** (muse): the Fleet Console hero card is taller now, with two lines saying what DevCraft is and what Today shows. The action buttons (Release stale claims, Processes, Copy Status JSON) sit in their own wrapped row under the title instead of a right-aligned strip, so a squeezed-narrow dashboard no longer pushes them past the card edge. No new tools.

- **Window and exe icon from a checked-in mark** (opencode): original DevCraft mark (deep teal board, cream diamond outline, coral node dot; SVG source plus Pillow generator in `crates/devcraft-app/assets/`). Explorer shows it through `windows/app.ico` linked in `windows/app.rc` (embed-resource); the window and taskbar icon come from `assets/icon-256.png` through a new `SuiteApp::icon_png` hook. New test `bundled_window_icon_decodes` fails if the PNG stops decoding.
