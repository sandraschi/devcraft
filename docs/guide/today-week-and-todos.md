# Today, Week, Todos and skins

## Today dashboard

- **Collapsible cards**: click any card title to fold or unfold it, or use **Collapse all** / **Expand all**. Fold state persists in `{workspace}/.devcraft/ui.json`.
- **Personal Todos card**: a focused todo list stored in `{workspace}/.devcraft/todos.json` with a title, optional due date (`today`, `tomorrow`, `in a week`, a specific date, or none), optional note, **Done** and **Move**.
- **Week (7-day Gantt)**: view dated todos across the next 7 days, drag a diamond to reschedule, double-click to tick off, and assign dates to backlog items.

## Optional Quality-of-Life pages (off by default)

Both QoL pages stay completely off (zero network fetches) until you enable them in **LLM & Settings**:
- **Lunch page**: parses today's set lunch menus (text pages and cached picture sheets) from `{workspace}/.devcraft/lunch.json`.
- **Blogs page**: morning reading from RSS/Atom AI-blogger feeds stored in `{workspace}/.devcraft/devcraft.db`, with a "Morning reading" card on Today.

## Skins and visuals

Switch palettes live from the top bar (`Skin` cycler + Sun/Moon toggle) or **LLM & Settings**:
- **9 palettes**: `Battle Console`, `Cockpit Dark`, `Club Midnight`, `Carbon Deck`, `Shocking Pink Club`, `Synthwave Outrun`, `Starship Console`, `Baroque Velvet & Gold`, and high-contrast `Daylight Studio` (`>= 7:1` contrast).
- **5 card frame styles** and **6 animated backdrops** with intensity control, saved in `%LOCALAPPDATA%\devcraft\skin.json`.
