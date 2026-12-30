# My Crafts, Storytold Apps and Upstream

## My Crafts

![DevCraft My Crafts overview](../screenshots/my-crafts.png)

Browse your own `*craft` repos grouped by domain, audit binary freshness, `CHANGELOG.md`, `HELP.md` and menu bar compliance (`devcraft_freshness`), run builds or `--smoke` gates (`devcraft_craft_build`, `devcraft_craft_smoke`), and queue SOP workflows (`Workflows` page).

## Storytold Apps and export jobs

![DevCraft Storytold Apps page](../screenshots/storytold-apps.png)

- **Storytold Apps**: lists installed Storytold craft apps by topic, version and MCP state, with one-click **Open**.
- **Cross-app export jobs (`Reports` & `Storytold Apps`)**: run jobs using whichever Storytold apps are installed on your PC - PDF checkout manuals and fleet spreadsheets (WordCraft, PdfCraft, GridCraft), release slides (DeckCraft), compressed screenshots (PhotoCraft), SVG/PNG/FLAC/DXF/STEP conversions, and media library status via MagpieCraft.

## Upstream tracker

The **Upstream** page inspects Storytold reference clones under `_upstream`: recent commits, 24-hour diffs, latest tags and changelog tails. It is strictly read-only and never runs `git fetch` automatically.
