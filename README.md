# Free Proxmox Dashboard for the Corsair Xeneon Edge

An iCUE widget that puts your Proxmox homelab on the Xeneon Edge: every server's health, the nodes, your VMs and containers, storage and backups, beside your main screen. A small Rust program, `pvestatus`, reads your servers with your own read-only API tokens and serves the figures to the widget on `127.0.0.1`.

Built for homelab and personal use, not for production systems: a glance at your own servers, not a monitoring or alerting tool. Provided as is, without warranty.

![Large slot, overview](docs/large.png)

![Small slot, overview](docs/small.png)

## What it shows

**Overview**
- **Connections:** each Proxmox VE server or cluster, Backup Server and Datacenter Manager, with a status dot, its host, nodes up, guests running, and CPU and RAM bars.
- **Attention:** what needs you, most urgent first. "All good" when nothing does.
  - critical: a connection not answering, no quorum, a node or remote down, a guest in HA error, storage ≥ 95 % full or full within 2 days, a datastore error
  - warning: a locked guest, storage ≥ 85 % full or full within 14 days, a failed garbage collection or verify, a guest whose newest backup is over a week old
- On large slots, the fullest storage and the busiest guests as well.

**Pages** (tabs on the overview, or one page per widget)
- **Nodes:** CPU, RAM and disk bars, uptime, load, cores and version for every node, with the recent tasks beside them.
- **Guests:** every VM and container, running first, with CPU, RAM, uptime, tags, HA state and locks, a summary line and the busiest guests.
- **Storage:** Proxmox VE storage and Backup Server datastores, fullest first, with when they fill, garbage collection and verification.
- **Backups:** every backup group oldest first, coloured by age, the guests with no backup at all, and the Backup Server's tasks.
- **Remotes:** every Datacenter Manager remote, answering or not, with nodes up and guests running.

| | | |
| --- | --- | --- |
| ![Nodes](docs/nodes.png) | ![Backups](docs/backups.png) | ![Vertical](docs/vertical.png) |

**On the Edge**
- Any slot size, across or upright.
- Three layouts for long lists: **Normal**; **Compact**, the rows in two or more columns with CPU and RAM stacked; **Icons**, one small tile per guest, node or storage with CPU and RAM as coloured dots. **Auto** picks the first that fits everything.
- Show every connection, or one per widget; filter the guests (running, stopped, VMs, containers).
- Touch: tap a tab to turn the page, tap a long list for its next rows, tap the title bar to switch layout. A dot on a tab says something there needs you. The overview comes back after two minutes untouched.
- 12- or 24-hour clock, your own text, accent and background colours.
- It says what is missing instead of going blank: `pvestatus` not running, nothing configured, which connection stopped answering and how old its last figures are.

## Quick start

You need Windows 10/11, iCUE 5.54 or newer and a Xeneon Edge, and Proxmox VE 7+, Backup Server 2+ and/or Datacenter Manager 1.0+ reachable from your PC.

1. **Download** `pvestatus-<version>-windows-x64.zip` and `proxmox-dashboard-<version>.icuewidget` from the latest release, or build them (below).
2. **Unzip** `pvestatus.exe` and `pvestatusd.exe` into a folder they can stay in, e.g. `%LOCALAPPDATA%\pvestatus`, and open PowerShell there.
3. **Create an API token** on each server (see [API tokens](#api-tokens)).
4. **Configure:**
   ```powershell
   .\pvestatus.exe init      # writes %APPDATA%\pvestatus\config.toml
   notepad $env:APPDATA\pvestatus\config.toml
   .\pvestatus.exe check     # polls every server once and prints what it found
   ```
5. **Start it** at logon and now:
   ```powershell
   .\pvestatus.exe setup
   ```
6. **Add the widget.** Double-click the `.icuewidget` file, or in iCUE open the Xeneon Edge, **Widgets**, **+**. Drag **Free Proxmox Dashboard** into a slot and allow access to `127.0.0.1:47610` if asked.

To try the widget without a server: `.\pvestatus.exe serve --demo`, then open <http://127.0.0.1:47610/>.

To remove it: `.\pvestatus.exe teardown`, delete the folder (and `%APPDATA%\pvestatus` for the configuration), and remove the widget in iCUE.

## API tokens

Give `pvestatus` a token that can read and nothing else.

**Proxmox VE** (on any node):
```sh
pveum user add monitor@pve
pveum acl modify / --users monitor@pve --roles PVEAuditor
pveum user token add monitor@pve edge --privsep 0     # prints the secret once
```

**Proxmox Backup Server:**
```sh
proxmox-backup-manager user create monitor@pbs
proxmox-backup-manager user generate-token monitor@pbs edge   # prints the secret once
proxmox-backup-manager acl update / Audit --auth-id 'monitor@pbs!edge'
```

**Proxmox Datacenter Manager:** under *Access Control* create a user and an API token, and give the token the *Auditor* role on `/`.

With `--privsep 1` (Proxmox VE) the token needs the role itself: `pveum acl modify / --tokens 'monitor@pve!edge' --roles PVEAuditor`.

## Configuration

`%APPDATA%\pvestatus\config.toml` (another file with `--config`):

```toml
[settings]
interval = 10          # seconds between polls of the live figures
slow_interval = 300    # backup lists, storage history, GC and verify
timeout = 10           # seconds per API request
# status_file = ""     # default %LOCALAPPDATA%\pvestatus\status.json; "" writes none

[settings.attention]
storage_warn_pct = 85
storage_crit_pct = 95
storage_full_days = 14
backup_max_age_days = 7

[[connection]]
name = "homelab"                      # shown on the widget; also what the widget's Connection setting matches
kind = "pve"                          # pve, pbs or pdm
url = "https://pve1.lan:8006, https://pve2.lan:8006"   # tried in order until one answers
token_id = "monitor@pve!edge"
token_file = 'C:\Users\me\pve-token.txt'   # or: token_secret = "..."
fingerprint = "AB:CD:...:EF"          # or: ca = 'C:\path\pve-root-ca.pem', or insecure = true
```

- **Certificates.** A default Proxmox install has a self-signed certificate. Set `fingerprint` to the SHA-256 fingerprint the web GUI shows (*Node → System → Certificates*; Backup Server: *Dashboard → Show Fingerprint*). `pvestatus check` prints the fingerprint a server actually presented when it does not match. Or point `ca` at the cluster CA (`/etc/pve/pve-root-ca.pem`). `insecure = true` accepts any certificate: trusted networks only.
- **https only.** An `http://` url is refused, so a token never crosses the network in cleartext. A bare `host` or `host:port` is https with the product's default port (8006, 8007, 8443).
- **The secret** stays in this file or in `token_file`, which is re-read at every poll. It is never served to the widget nor written to the status file.
- `disabled = true` skips a connection without deleting it.

## How it works

```
Proxmox VE / Backup Server / Datacenter Manager ──(https, API token, read-only GETs)──▶ pvestatus ──(GET /stream, SSE)──▶ widget
                                                                                     127.0.0.1:47610        (Xeneon Edge)
```

`pvestatus` polls each connection on its own:

| Product | Every `interval` | Every `slow_interval` |
| --- | --- | --- |
| Proxmox VE | `/version`, `/cluster/status`, `/cluster/resources`, `/cluster/tasks`, `/nodes/{n}/status` | backup lists of every backup storage, a week of storage history (for "full in") |
| Backup Server | `/version`, `/nodes/localhost/status`, `/status/datastore-usage`, `/nodes/localhost/tasks` | `/admin/datastore/{store}/groups`, `/admin/gc`, `/admin/verify` |
| Datacenter Manager | `/version`, `/remotes/remote`, `/resources/list` | |

It builds one snapshot from the latest answers, decides what needs attention, pushes the snapshot to the widget over server-sent events, and also writes it to `%LOCALAPPDATA%\pvestatus\status.json`. When a connection stops answering, its last figures are kept and marked with their age.

Notes:
- "Full in" for Proxmox VE storage is a straight line through the last week's use; Backup Server provides its own estimate.
- A guest is "without backup" when no backup group anywhere (Proxmox VE backup storage or a Backup Server) has its type and VMID. It is only judged once backup lists have been read, so a token that cannot read them does not turn everything red.
- When a Backup Server is polled directly, Proxmox VE storages of type `pbs` are not listed again.
- A Backup Server keeps the groups of guests you deleted; those are not flagged as old while a Proxmox VE connection says the guest is gone.
- The Datacenter Manager parser is written to its API documentation and tested on canned answers only; please report what a real one returns if counts look wrong (`pvestatus check --json`).

### What it does and does not do

- Read-only: only `GET` requests, and the widget cannot start or stop anything.
- The widget reads only `127.0.0.1:47610`. The server there listens on loopback only, has no write endpoint and no shutdown URL.
- The snapshot holds names, host names and figures; never a token or secret.

## Commands

```powershell
.\pvestatus.exe init                  # write a configuration template
.\pvestatus.exe check [--json]        # poll once and print (does not touch the status file)
.\pvestatus.exe serve [--demo]        # run in this console, Ctrl+C to stop
.\pvestatus.exe start / stop          # windowless daemon in the background
.\pvestatus.exe status                # what the running daemon shows
.\pvestatus.exe autostart install / uninstall
.\pvestatus.exe setup / teardown      # autostart + start / remove + stop
```

| Endpoint | |
| --- | --- |
| `GET /status` | the snapshot as JSON |
| `GET /stream` | server-sent events: the snapshot on connect and after every change, a tick every 2 s |
| `GET /` | the widget page, for a browser or iCUE's iFrame widget |
| `GET /healthz` | `ok` |

## Widget settings

| Setting | Default | |
| --- | --- | --- |
| Show | Overview with page tabs | Or one page: Nodes, Guests, Storage, Backups, Datacenter Manager. |
| Connection | empty | The `name` of one connection, or empty for all. |
| Guests | All | Running, Stopped, VMs or Containers. |
| Clock | 24-hour | 12-hour, 24-hour or off. |
| Text Size, Text / Accent / Background color, Transparency | | |

In a browser the same settings are URL parameters: `http://127.0.0.1:47610/?connection=homelab&tab=storage&clock=12`.

## Build

You need [Rust](https://rustup.rs) (stable) and Node.js 18+.

```powershell
.\build.ps1                 # daemon and widget into dist\  (-SkipDaemon / -SkipWidget)
cargo test --manifest-path daemon\Cargo.toml
```

CI (`.github/workflows/build.yml`) tests, builds and packages on every push; a tag `v<version>` matching `widget/manifest.json` and `daemon/Cargo.toml` publishes a release.

## Repository layout

```
daemon/src/
  config.rs     configuration file, urls, fingerprints, token headers
  client.rs     API client: endpoint failover, TLS (CA, pinned fingerprint), error messages
  pve.rs        Proxmox VE requests and parsers
  pbs.rs        Backup Server requests and parsers
  pdm.rs        Datacenter Manager requests and parsers
  snapshot.rs   one snapshot from every connection, and the attention rules
  poller.rs     one polling loop per connection, status file
  server.rs     HTTP: /status, /stream, the widget page
  fixtures.rs   canned API answers (tests and --demo)
widget/         manifest.json, index.html, icon.svg
docs/           screenshots, marketplace text (marketplace.md)
docs/gallery/   marketplace thumbnail and gallery; render.mjs remakes them
```

The Proxmox VE request set and canned answers come from the CheckProxmox module of NSClient++.
