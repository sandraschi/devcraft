# Services (NSSM), Ports, Sandbox and PC Health

## Windows NSSM Services (`Services` page)

- **List (`devcraft_nssm_list`)**: inspects every NSSM-managed service (state, start mode, executable, arguments, working folder, logs, child PIDs and listening ports) without administrator rights.
- **Health test (`devcraft_nssm_health`)**: probes each service's listening ports (`GET /`) and tails stdout/stderr logs to report healthy, degraded, down or disabled with reasons.
- **Safe Start / Stop / Restart (`devcraft_nssm_control`)**: always uses Windows Service Control Manager or NSSM (elevated with one UAC prompt when needed) - DevCraft never kills NSSM child processes directly.
- **Create / Edit / Remove**: one UAC prompt per action; secret environment values are masked as `***` and never overwritten unless you explicitly opt in and replace the placeholders.

## Port Registry Sentinel (`Ports` page)

Reconciles `mcp-central-docs/operations/WEBAPP_PORTS.md` and per-repo `fleet-start.config.ps1` files against live `127.0.0.1` TCP listeners so port collisions surface immediately.

## Sandbox (`Sandbox` page)

Runs commands inside Docker containers or isolated local subprocesses with explicit confirmation before execution.

## Windows PC Health (`Telemetry` page & `devcraft_doctor`)

Read-only check run at startup and every 30 minutes (warnings also appear on **Today**):
- **PATH health**: detects when Windows Explorer drops the user PATH or approaches the ~4095-character limit, and lists dead PATH entries you can remove.
- **Disks & disk errors**: flags low free space (ignore archive drives with **Full on purpose** or `health_drives`) and surfaces Windows System log disk errors from the last 7 days.
- **Memory**: warns under 10% available RAM or above 90% commit charge.
