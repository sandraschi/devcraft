# Spec: NSSM services and the Lunch page

Status: asked for by Sandra on 2026-12-03 ("build it"). Author: Claude.

## NSSM services

Intent: see every NSSM service on the machine, know whether it really
works, and change it without a terminal.

- List: services whose program is `nssm.exe`, from one PowerShell call
  (`Win32_Service`, the NSSM keys under
  `HKLM\SYSTEM\CurrentControlSet\Services\<name>\Parameters`, the process
  tree, `Get-NetTCPConnection`). No administrator needed. About 3 s for 17
  services on Goliath.
- Ports: the ports the service's processes listen on, and the ports named
  in its parameters (`--port 10705`, `--rest-port=10732`, `localhost:9000`)
  or environment (`PORT=10756`, `SPEECH_MCP_PORT=10909`).
- Test: TCP connect and `GET /` on each port, log tails. Healthy when
  running and answering; degraded when the application is not running under
  nssm.exe, a named port does not listen, a listening port refuses, or HTTP
  answers 5xx; down when stopped; disabled when stopped and disabled.
- Secrets: environment entries whose names contain PASS, SECRET, TOKEN, KEY,
  CREDENTIAL, PWD or AUTH are shown and returned as `KEY=***`. An edit only
  writes the environment when asked to, and refuses a value that still
  reads `***`.
- Changes need an administrator. Each action writes one PowerShell script
  (UTF-8 with BOM, for Windows PowerShell 5.1) and runs it with
  `Start-Process -Verb RunAs`: one UAC prompt. Values go to the registry
  with `Set-ItemProperty` and single-quoted literals (`'` and the
  typographic single quotes doubled); only `nssm install`, `nssm set
  <name> Start`, `nssm start|stop|restart` and `nssm remove <name>
  confirm` run as programs, with arguments that hold no quotes. The script
  logs to a temp file that DevCraft reads back.
- Start, stop, restart: `sc.exe` as the user first (a service can grant
  that; on Goliath sandr may start and stop speech-mcp), elevated NSSM only
  on access denied and only when allowed.
- Guards: writes need `confirm=true`; remove needs the service name as
  confirm. Names: letters, digits, `-`, `_`, `.`. Paths must be absolute,
  without quotes or line breaks.

Not built: renaming a service (remove and create), other NSSM settings
(rotation, throttle, priority, dependencies), non-NSSM service creation.

## Lunch

Intent: one glance at today's set lunches nearby, starting with Gasthaus
Orlik and The Golden Harp in Alsergrund; more restaurants configurable.

- Config: `{workspace}/.devcraft/lunch.json`: `enabled` (the page in the
  sidebar) and `sources` (id, name, kind, fetch URL, page, address,
  enabled).
- Text pages (`html_days`): the page text is split into lines; German
  weekday headings start a day (`Montag 30.November`, `Dienstag, 01.12.`,
  Austrian `Jänner` and `Feber` too); lines before `***` are soups;
  numbered lines are dishes, following lines continue them; price lines
  (`Menü 1 11,90€ Menü 2 11,40€`, `Menü 1 + Menü 2 11,90€`) set the prices;
  `Preise inkl.` or `Impressum` end the week. Today is picked by date when
  the headings carry dates, else by weekday.
- Pictures (`image`): the file is cached and shown as published. Its text
  is not read; a local vision model could do that later.
- Fetching: curl, 25 s timeout, cached for three hours and per day, never
  while the page is off.

Gasthaus Orlik publishes its week as text at
`https://www.gasthaus-orlik.at/mittagmenues.html`. The Golden Harp
Alsergrund publishes a JPEG at
`https://www.goldenharp1090.at/images/menu1090.jpg`, linked from
`wochenempfehlung.html`.
