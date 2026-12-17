# Architecture

How one TETRA Voxcaster process is built, as of **v0.8.1** (`BOST_VERSION` in
`crates/tetra-core/src/lib.rs`). The Cargo workspace version stays **0.4.0**: that is the
upstream FlowStation package version the UI reports as “based on”, not this fork’s release.

Operator setup stays in the [README](../README.md). This page is the map of the running
process. Design notes that predate a feature are listed at the end and are not the status.

## Names

| Name | What it is |
|---|---|
| TETRA Voxcaster | Display name (`PRODUCT_NAME`): dashboard, login, Telegram footer, WAP status page |
| `bluestation-bs` | Binary, Cargo package and systemd unit that the installer puts on the Pi |
| `flowstation` | Config directory `/etc/flowstation`, Debian package name, `FLOWSTATION_*` environment variables |
| bost-flowstation | Git repository and the install checkout `/opt/bost-flowstation` |
| FlowStation | Upstream project and copyright |

`PRODUCT_NAME_NEXT` in `tetra-core` is **PTBS** (“Personal Tetra Base Station”). OTA already
accepts the checkout `/opt/ptbs` and the repo slug `Aitorrio/ptbs`. The installer does not
create either. The service, the binary and the repository name in this tree are unchanged.

## Crates

```mermaid
flowchart LR
  bs["bins/bluestation-bs"]
  ent["tetra-entities"]
  core["tetra-core"]
  cfg["tetra-config"]
  pdus["tetra-pdus"]
  saps["tetra-saps"]
  sec["tetra-security"]
  bs --> ent
  ent --> core
  ent --> cfg
  ent --> pdus
  ent --> saps
  ent --> sec
```

| Crate | Owns |
|---|---|
| `tetra-core` | Addresses, `CellId`, bits, TDMA time, entity ids, version constants. No protocol state. |
| `tetra-config` | `config.toml`: `StackConfig`, `[[cells]]`, `[networks]`, Brew, security, dashboard. |
| `tetra-pdus` | On-air PDU codecs (PHY, MAC, LLC, MLE, MM, CMCE). |
| `tetra-saps` | Messages between layers (`SapMsg`). |
| `tetra-security` | TAA1, TEA1–TEA7, AIE helpers, OTAR sealing, SDS E2EE primitives. No I/O. |
| `tetra-entities` | The running stack, the site switch, and every side service including the dashboard. |
| `bins/bluestation-bs` | Process entry. Loads the config, starts one thread per cell, then the side workers. |

`bins/bluestation-telemetry`, `bins/bluestation-control` and `bins/pdu-tool` are in the tree
and are not workspace members. The only Cargo feature is `asterisk`, off by default: the SIP
bridge does not compile in a normal `cargo build --workspace`.

Traffic inside one cell is a `SapMsg` on that cell’s `MessageRouter`
(`crates/tetra-entities/src/messagerouter.rs`). Cells do not share the router.

## One cell

`bins/bluestation-bs/src/main.rs` builds the primary in `build_bs_stack` and each extra cell
in `spawn_cell` → `build_cell_router`. An extra cell’s config is `StackConfig::for_extra_cell`.
PHY is attached after the router exists. If an extra cell’s SDR fails to open, that thread
stops and the primary still runs, so the dashboard comes up.

The router registers the entities in this order. PHY is last because it paces the loop.

```mermaid
flowchart TB
  phy["PHY · phy/phy_bs.rs"]
  lmac["LMAC · lmac/lmac_bs.rs"]
  umac["UMAC · umac/umac_bs.rs"]
  llc["LLC · llc/llc_bs_ms.rs"]
  mle["MLE · mle/mle_bs.rs"]
  mm["MM · mm/mm_bs.rs"]
  cmce["CMCE · cmce/cmce_bs.rs"]
  sndcp["SNDCP · sndcp/sndcp_bs.rs"]
  phy --> lmac --> umac --> llc --> mle
  mle --> mm
  mle --> cmce
  mle --> sndcp
```

MLE fans mobility to MM, calls and SDS to CMCE, and packet data to SNDCP. Each cell has its
own TDMA clock. Only one SDR is opened or closed at a time (`SDR_OPEN_CLOSE`): concurrent
Pluto `closeStream` segfaults.

Cells that name the same `soapysdr.device` share one SDR (`phy/components/sdr_hub.rs`). Each
keeps its own carrier, colour code, location area, network and neighbours. They run on that
SDR’s one sample clock. This is the Cells page mode *multi-cell*, distinct from *multi-carrier*
(one cell, `secondary_carrier`).

## Several cells, one station

A network is **site-linked** when it has two or more cells (a switched-off sibling still
counts) and any of these is true: the network has a Brew link, LST Dispatch is enabled on
the primary’s network, or `[networks]` is present (a network with no core is then switched
inside the station). One cell is never site-linked. Without a link, each cell runs alone,
and Asterisk stays on the primary.

```mermaid
flowchart TB
  subgraph home ["Home cell of the network"]
    stack["PHY to SNDCP"]
    sw["SiteSwitch in the Brew slot"]
    stack --> sw
  end
  subgraph other ["Each other cell of that network"]
    ostack["PHY to SNDCP"]
    link["CellLink in the Brew slot"]
    ostack --> link
  end
  link -->|"carrier, session UUID, ISSI"| sw
  sw --> core["Brew, LST, or LocalNetwork"]
  sw --> relay["SiteRelay, when Asterisk is on"]
  relay --> sip["Asterisk SIP bridge"]
```

The home cell is the primary for the primary’s network. A `[networks]` entry whose cells do
not include the primary keeps its `SiteSwitch` on that network’s own home cell
(`NetworkHome` in `main.rs`). Brew and LST share the Brew slot and are mutually exclusive.

`SiteSwitch` (`net_site/switch.rs`) routes on three keys, then falls back to the home cell:

1. **Carrier** — unique per cell (`carrier_cell`).
2. **Session UUID** — group calls and individual network calls.
3. **Radio location** — `SiteDirectory`: last cell that registered the ISSI, and the groups
   attached there. A group call also fans out to other cells of the same location area,
   because a radio can reselect inside an area without registering.

The switch renumbers per-cell call identifiers, keeps one talker per group, and copies voice
through a playout buffer per cell. `SiteRelay` (`net_site/relay.rs`) does the same job for
the Asterisk bridge. Brew’s own allow and block rules run again before the core sees a call
or an SDS.

Announced reselection, in short: the serving cell’s MLE takes U-PREPARE, the switch prepares
the target cell (forwarded registration, group legs), and the serving cell answers
D-NEW-CELL. The radio restores the call on the target with U-RESTORE. Between stations the
same PDUs go through Brew (`handover-v1`), and the switch sends each one to the cell of the
target carrier. Security class 3 does not offer that: the derived key stays on the cell that
authenticated the radio (`net_brew/worker.rs`, `handles_handover`).

## Beside the stack

These are not extra Cargo features, except Asterisk. Several workers start even when their
section is off, so a live reload can turn them on.

| Piece | Module | Role |
|---|---|---|
| Brew | `net_brew/` | WebSocket (or the configured transport) to the core. Same slot as LST. |
| LST Dispatch | `net_lst_dispatch/` | Operator console in that slot. Live changes apply only if it was started at boot. |
| Asterisk | `net_asterisk/` | SIP and RTP. Feature `asterisk`, and `[asterisk] enabled`. |
| Dashboard | `net_dashboard/` | One HTTP(S) server. HTML, CSS and JS are the raw string in `html.rs`. |
| Fleet Control | `net_control/` | Command channel from the Brew server. Opt-in. |
| Telemetry | `net_telemetry/` | In-process bus always; the outbound socket follows `[telemetry]`. |
| Telegram | `net_telegram/` | Alerts on the telemetry tee. |
| DAPNET, GeoAlarm, Snom | `net_dapnet/`, `net_geoalarm/`, `net_snom/` | Workers start with the process and idle while off. |
| WAP | `sndcp/` | Packet data and the WAP proxy, one SNDCP entity per cell. |
| WireGuard, Wi-Fi | `wireguard.rs`, `wifi.rs` | Host network, written from the dashboard. Not stack entities. |

Dashboard pages, by their `showPage` id: Home, DGNA, Calls, Last heard, RF, Health, Log, SDS
log, Asterisk, DAPNET, GeoAlarm, Telegram, LST Dispatch, Network, Setup, Security,
Infrastructure (`roaming`), Cells (`sdrs`), Config, System. Fleet Control is a switch on
Infrastructure, not its own page.

## What applies without a restart

`config_reload` (`crates/tetra-entities/src/config_reload.rs`) either swaps the running
config on every cell or returns restart reasons and changes nothing.

Live: most protocol fields; SDR gains, antennas, `ppm_err` and the TX DC offset; a carrier
change on a cell that has its own SDR; colour code and MCC/MNC as a rebuild of that cell
(radios drop and register again); security class and cipher key after D-CK CHANGE DEMAND on
an announced slot; adding or removing a cell of the primary’s network that has its own SDR;
the Brew, telemetry and control sockets; LST and Asterisk settings when that entity existed
at startup.

Restart: `stack_mode` and the SDR device identity; a KSG change while the cell stays
encrypted; dashboard address, ports and `source_dir`; a cell on a shared SDR; a cell of
another network; gaining or losing the link that makes cells site-linked; enabling LST or
Asterisk when it was off at boot. The Cells page says which of these it hit and asks before
restarting.

Fleet Control `SetConfig` uses the same split. The station lists `config-live-v1` and
answers `applied_live` when the file is applied in place. Anything else still restarts
about 3 seconds later. See [Fleet Control](fleet-control.md).

## Security, as wired

| Piece | On the air |
|---|---|
| Class 1 | Clear. |
| Class 2, TEA1–TEA4 | Static cipher key, MAC encryption of signalling and voice. TEA1 is implemented and weak (32 key bits). |
| Class 3 | Per-radio DCK, one CCK, TAA1. The cell must be alone in its network. No GCK, no timed CCK rotation. Marked experimental in `aie/mod.rs`. |
| SCK and CCK OTAR | The base station sends them. The mobile-station stub does not consume them. |
| TEA5–TEA7 | Generators and Rijndael-256 are in `tetra-security` and checked against the specification. The cell refuses them: the 192-bit key, the 80-bit IV and address encryption are not wired. [Set B](aie-set-b-plan.md). |
| SDS end-to-end encryption | `SdsE2ee` can seal a payload. Nothing on the live SDS path calls it. [Setup](e2ee-setup.md). |

Circuit-mode data (TCH/2.4, TCH/4.8, TCH/7.2) is not decoded. The scheduler emits TCH/S.
MAC-U-BLCK reservation is logged and dropped.

## Where the other documents stand

Use these as the current operator text: the README, [install](install-and-setup.md),
[radio presence](radio-presence.md), [cell reselection](cell-reselection.md),
[networks](networks.md), [Fleet Control](fleet-control.md),
[carrier accuracy](carrier-accuracy.md), [RSSI reference](rssi-reference.md),
[native telemetry](native-telemetry.md), [WAP setup](wap-setup.md),
[E2EE setup](e2ee-setup.md), [timers](config-timers.md),
[private HTTP](private-http-access.md). Release notes are `CHANGELOG.md` (Spanish, what the
dashboard OTA shows) and `CHANGELOG_en.md`.

These are design notes or a dated snapshot. Read them for the reasoning, not for what the
tree does today:

| Document | What it is |
|---|---|
| [multi-cell-status.md](multi-cell-status.md) | Status on 2026-11-06, release v0.5.6 |
| [multi-cell-plan.md](multi-cell-plan.md) | Phase design. Phases 1–6 shipped in v0.5.0; phases 7 and 7b shipped later and the v0.6.7 notes still call them provisional on air |
| [sc3-implementation.md](sc3-implementation.md) | Contributor notes, revision sc3-r4 (9 Nov 2026). The English summary at the top is the part to trust for the current rule |
| [aie-class2-plan.md](aie-class2-plan.md) | Class 2 design and as-built |
| [aie-set-b-plan.md](aie-set-b-plan.md) | Why TEA5–TEA7 are not offered |
| [wap-port-spec.md](wap-port-spec.md) | Byte contract, with file:line citations from the port |
| [config-semantic-inventory.md](config-semantic-inventory.md) | Field inventory from FlowStation 0.4. Its restart column predates live apply |
| [config-visual-ux-spec.md](config-visual-ux-spec.md) | Visual-config sketch from v0.4. Apply no longer always restarts |
| `FACCH_CONNECT_FIX_REPORT.md` | One incident write-up against an older tree |
