# Spec: Storytold Apps and My Crafts

Status, 2026-12-22: page 2 (My Crafts) is built, on Sandra's go. Page 1 (Storytold Apps) and the media
tab are a draft and not built, except the Export card on the Reports page (`devcraft_export`).

## Why

About 20 Storytold craft apps are installed and hardly used. The existing Craft apps page lists our
own checkouts as one long table with no way to run anything by topic. Two pages fix that.

## Shared layout

- Horizontal tabs, one per group, plus **All**. Not one tab per app: that would be 20 and 90 tabs.
- One card per app: name, version, one-line purpose, **Open**, and its jobs.
- A job is one click on a real file: it runs the app's command line in the background, writes to
  `.devcraft/exports`, and offers **Open file**. Same worker and errors as the Export card.
- An app that is missing shows as missing with the reason. No dead buttons.

## Page 1: Storytold Apps (new)

| Tab | Apps | First jobs |
|---|---|---|
| Documents | WordCraft, PdfCraft, GridCraft, DeckCraft, NoteCraft | PDF manual (built), fleet spreadsheet (built), release slides from the changelog |
| Images and design | PhotoCraft, LightCraft, VectorCraft, FigCraft, DesignCraft | resize README screenshots, mock up a DevCraft page |
| Video and sound | FilmCraft, EffectCraft, SoundCraft, AniCraft | short release demo video |
| 3D and CAD | CADCraft, SolidCraft, TextureCraft, MaterialCraft | open and convert a model |
| Code and mail | Craft Anything, MailCraft | inspect a built exe before release |
| Media libraries | Calibre, Plex, Immich | through MagpieCraft, see below |

Each card also shows which agents have the app's MCP server switched on. On 2026-12-22 OpenCode had
CADCraft, DeckCraft, EffectCraft, FilmCraft, GridCraft, LightCraft, PhotoCraft, SoundCraft,
VectorCraft and WordCraft configured but off.

Only the manual, the spreadsheet and their three apps have been tried. The other jobs come from the
apps' documentation and need a trial each before they get a button.

## Media libraries: hand over to MagpieCraft

MagpieCraft already reads Plex, Jellyfin, Calibre and Immich read-only, has a search over them and an
MCP server and CLI with `--json`. DevCraft would add only a tab that shows `magpiecraft-mcp status`,
a search box, and **Open MagpieCraft**. No Plex, Calibre or Immich client in DevCraft.

MagpieCraft is not installed as an app on Goliath; `magpiecraft/dist` holds 0.13.1.

## Page 2: My Crafts (reworks the Craft apps page)

The table stays under **All**. Each app has one home tab. Proposed groups, from the
README opening or crate description of each repo. The table in `craft_groups.rs` is the one in force.

| Tab | Apps |
|---|---|
| Business | smbcraft, assetcraft, billcraft, buchcraft, contractcraft, dealcraft, deskcraft, formcraft, gaincraft, helmcraft, hirecraft, setupcraft, spendcraft, stockcraft, taskcraft, teamcraft |
| Shops | shopcraft, amazonshopcraft, digitalshopcraft, rentalshopcraft, subshopcraft, ticketshopcraft, webshopcraft, wholesalecraft |
| Robotics and electronics | robotcraft, boardcraft, logiccraft, sdrcraft, homecraft |
| Maker and 3D | makercraft, modcraft, patterncraft, crochetcraft, splatcraft, shadercraft, xrcraft |
| Media and music | magpiecraft, bookcraft, writercraft, djcraft, synthcraft, organcraft, speechcraft, studiocraft, celcraft, gamecraft |
| AI and agents | aicraft, agtravelcraft, appcraft, auditcraft, codercraft, dshcraft, moltcraft, rsicraft, sanctuarycraft, sleepcraft, springboardcraft |
| Developer and system | devcraft, craft-deck, craft-showcase, craftcraft, ahkcraft, databasecraft, diagramcraft, packetcraft, provisioncraft, regexcraft, reversecraft, craft-sandbox-vbox, tethercraft, vmcraft, wikicraft, wincraft |
| Science and thinking | chronocraft, giscraft, graphcraft, proofcraft, philosophercraft |
| Life and leisure | travelcraft, lenscraft, culturecraft, commscraft, moneycraft, sportscraft, kittycraft, puppycraft, horsecraft, bridgeclubcraft, lifeboatcraft |

Left out of the tabs, still under All: libraries (craft-ai, craft-biz), docs-only repos (musiccraft,
on-metacraft), democraft-mcp, the retired lookcraft, and the archived containercraft, doccraft,
filecraft, gitcraft, revecraft and smallvideocraft. Also mathcraft, which holds only docs. DevCraft does
not list craft-ai, craft-showcase and democraft-mcp as craft apps at all, so they are not on the page.

The group is stored in one table in `devcraft-core`, not guessed from the name at run time. A craft
that is in no group shows under **All** with an "ungrouped" mark, so a new repo is never hidden.

Card jobs: Open (`start.ps1`), smoke check, PDF manual, reveal folder. All four exist as tools today.

## Order of work

1. My Crafts (built): group table, tabs, cards. No new outside program, so it is the safest start.
2. Storytold Apps: detection and versions, Open, the two existing exports, MCP on/off per agent.
3. Media libraries tab through MagpieCraft.
4. More jobs, one at a time, each tried on real files first.

New code goes into its own files; `main.rs` is already far over the size limit.
