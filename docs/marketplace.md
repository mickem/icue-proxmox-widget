# Marketplace listing

Text for the Elgato Marketplace listing of the widget. Keep it in step with what the widget and
`pvestatus` actually do.

## Name

Free Proxmox Dashboard

## Short description

Your Proxmox homelab at a glance: servers, nodes, guests, storage and backups, with what needs you on top.

## Description

Free Proxmox Dashboard puts your Proxmox homelab on the CORSAIR XENEON EDGE: every server's health, the nodes, your VMs and containers, storage and backups, live beside your main screen.

Built for homelab and personal use, not for production systems: a glance at your own servers, not a monitoring or alerting tool. Provided as is, without warranty.

**The overview**

- **Connections:** each Proxmox VE server or cluster, Backup Server and Datacenter Manager, with a status dot, its host, nodes up, guests running, and CPU and RAM bars.
- **Attention:** what needs you, most urgent first: a connection not answering, no quorum, a node or remote down, a guest in HA error or locked, storage nearly full or filling soon, a failed garbage collection or verify, a guest whose newest backup is over a week old. "All good" when nothing does.
- The fullest storage and the busiest guests as well, where the size allows.

**The pages**

- **Nodes:** CPU, RAM and disk bars, uptime, load, cores and version for every node, with the recent tasks beside them.
- **Guests:** every VM and container, running first, with CPU, RAM, uptime, tags, HA state and locks, a summary and the busiest guests.
- **Storage:** Proxmox VE storage and Backup Server datastores, fullest first, with when they fill, garbage collection and verification.
- **Backups:** every backup group oldest first, coloured by age, the guests with no backup at all, and the Backup Server's tasks.
- **Remotes:** every Datacenter Manager remote, answering or not, with its nodes up and guests running.

**On the Edge**

- Any slot size, across or upright. Show the overview with page tabs, or one page per widget, and place several.
- Three layouts for long lists: **Normal**; **Compact**, the rows in two or more columns with CPU and RAM stacked; **Icons**, one small tile per guest, node or storage with CPU and RAM as coloured dots. **Auto** picks the first that fits everything.
- Show every connection, or one per widget. Filter the guests: running, stopped, VMs or containers.
- Touch: tap a tab to turn the page, tap a long list for its next rows, tap the title bar to switch layout. A dot on a tab says something there needs you.
- A 12- or 24-hour clock, and your own text, accent and background colours.
- It says what is missing instead of going blank: the companion app not running, no server configured, or which connection stopped answering, with the age of its last figures.

**What you need**

- **pvestatus**, the free companion app for Windows, from https://github.com/mickem/icue-proxmox-widget/releases. It reads your servers with your own read-only API tokens and serves the figures to the widget on this PC only (127.0.0.1). Set it up once: `pvestatus init`, add your servers, `pvestatus setup`.
- Proxmox VE 7 or later, Proxmox Backup Server 2 or later and/or Proxmox Datacenter Manager 1.0 or later, reachable from your PC over https.
- iCUE 5.54 or later and a CORSAIR XENEON EDGE, on Windows 10 or 11.

**What it does and does not do**

- The widget only talks to pvestatus on your own PC (127.0.0.1, port 47610). It sends nothing anywhere else.
- Your API tokens stay in pvestatus's configuration on your PC; the widget never sees them, and the figures it receives hold host names and numbers only.
- Read-only: pvestatus only reads from your servers, and the widget cannot start, stop or change anything.

Proxmox is a registered trademark of Proxmox Server Solutions GmbH. This widget is an independent project, not affiliated with or endorsed by Proxmox Server Solutions GmbH or CORSAIR.

## Search tags

proxmox, homelab, server, virtualization, backup, monitoring, dashboard, vm, container

## Images

All 1920×960 PNG (2:1), well under 5 MB, rendered from the real widget running on `pvestatus serve --demo` (made-up host names):

- Thumbnail: `docs/gallery/thumbnail.png`
- Gallery, in order:
  1. `docs/gallery/1-overview-xl.png`: extra large slot, overview
  2. `docs/gallery/2-nodes-large.png`: large slot, Nodes
  3. `docs/gallery/3-guests-xl.png`: extra large slot, Guests
  4. `docs/gallery/4-storage-medium.png`: medium slot, Storage
  5. `docs/gallery/5-backups-large.png`: large slot, Backups
  6. `docs/gallery/6-several.png`: several widgets, one page each
  7. `docs/gallery/7-small.png`: small slots, overview tabs and Remotes
  8. `docs/gallery/8-vertical.png`: the Edge upright

To remake them after a change to the widget: build, then `node docs/gallery/render.mjs` (it starts its own demo server on port 47611; `compose.html` holds the 3D scene).
