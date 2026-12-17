# Semantic inventory of `config.toml` (FlowStation 0.4 / schema 0.6)

> The restart column is the v0.4 boot behaviour. Since v0.6.9 many of those
> fields apply live (`ppm_err`, gains, antennas, Brew, and others). What
> applies live now: [`architecture.md`](architecture.md). This inventory is
> kept as the field list from schema 0.6.

Field → meaning → profile group → restart. Source: `crates/tetra-config` + `example_config/config.toml`.

## Profile model (BTS Mia → FlowStation)

| Catalogue | Contains | Orthogonal to |
|---|---|---|
| **Cell** (RF + Network/Cell) | `phy_io`, `net_info`, `cell_info` (operational) | Brew |
| **Brew** | `[brew]`, or absent (= offline) | Cell |
| **Station / Integrations** | dashboard, security, telegram, dapnet, … | Stay in the live TOML; a profile apply does not overwrite them |

Apply = combine Cell × optional Brew → merge into `config.toml` → validate → `.bak` backup → restart.

## Restart convention

- **Yes**: read only at stack boot.
- **No**: dashboard runtime override (`SharedConfig::effective_*`).

---

## RF (`phy_io` + carrier in `cell_info`)

| Path | Type | Default | Meaning | Restart |
|---|---|---|---|---|
| `phy_io.backend` | enum | req | `SoapySdr` | Yes |
| `phy_io.soapysdr.tx_freq` | f64 | req | DL Hz | Yes |
| `phy_io.soapysdr.rx_freq` | f64 | req | UL Hz | Yes |
| `phy_io.soapysdr.ppm_err` | f64 | 0 | PPM correction | Yes |
| `phy_io.soapysdr.device` | str? | — | Soapy args | Yes |
| `phy_io.soapysdr.rx_antenna` / `tx_antenna` | str? | — | Antennas | Yes |
| `phy_io.soapysdr.sample_rate` | f64? | — | Fs (required for dual-carrier) | Yes |
| `phy_io.soapysdr.rx_gain_*` / `tx_gain_*` | map | — | Gains per element | Yes |
| `phy_io.soapysdr.rx/tx_center_freq` | f64? | — | Multi-carrier SDR centre | Yes |
| `phy_io.*_file` | path? | — | Debug capture/replay | Yes |
| `cell_info.freq_band` | u8 | req | SYSINFO band (4 = 400 MHz) | Yes |
| `cell_info.main_carrier` | u16 | req | Main carrier | Yes |
| `cell_info.secondary_carrier` | u16? | — | Dual-carrier | Yes |
| `cell_info.dual_carrier_enabled` | bool | true if absent | Dual-carrier switch | Yes |
| `cell_info.duplex_spacing` | u8 | req | Duplex table index | Yes |
| `cell_info.custom_duplex_spacing` | u32? | — | Custom duplex Hz | Yes |
| `cell_info.freq_offset` | i16 | req | 0 / ±6250 / 12500 | Yes |
| `cell_info.reverse_operation` | bool | req | UL above DL | Yes |
| `cell_info.ms_txpwr_max_cell` | u8 | 4 | Max MS power 0–7 | Yes |
| `cell_info.rxlev_access_min_dbm` | i16 | -110 | RXLEV_ACCESS_MIN (dBm, table 21.65) −125…−50 in steps of 5 | Yes |
| `cell_info.colour_code` | u8 | 0 | SYNC colour code | Yes |

**Key check:** `tx_freq`/`rx_freq` must match the DL/UL derived from `FreqInfo` (band + carrier + duplex ± reverse).

**Auto (UX):** band 4, no reverse: `main_carrier = (tx_freq - 400e6 - offset) / 25000`; `rx_freq = tx_freq - duplex_hz`.

---

## NetworkCell (`net_info` + the rest of operational `cell_info`)

| Path | Type | Default | Meaning | Restart |
|---|---|---|---|---|
| `net_info.mcc` | u16 | req | MCC | Yes |
| `net_info.mnc` | u16 | req | MNC | Yes |
| `cell_info.location_area` | u16 | req | LA | Yes |
| `cell_info.system_wide_services` | bool | false | System-wide (fallback without Brew) | Yes |
| `cell_info.voice_service` | bool | true | Voice | Yes |
| `cell_info.local_ssi_ranges` | [[u32;2]] | [[0,90]] | Local SSIs (end inclusive) | Yes |
| `cell_info.timezone` | str? | — | IANA → D-NWRK-BROADCAST | Yes |
| `cell_info.hangtime_secs` | u32 | 5 | Group hangtime 0–300 | Yes |
| `cell_info.individual_hangtime_secs` | u32 | 15 | Local simplex private-call hangtime; 0=off, 5–300 | Yes |
| `cell_info.call_timeout_secs` | u32 | 120 | T310; 0=∞ | Yes |
| `cell_info.ul_inactivity_secs` | u32 | 3 | UL silence → TX-CEASED | Yes |
| `cell_info.periodic_registration_secs` | u32 | 3600 | T351; 0=off | Yes |
| `cell_info.presence_check_secs` | u32 | 0 (off) | Idle-radio challenge; 0=off, otherwise 5–3600 s | Config (cell timers) and Infrastructure |
| `cell_info.presence_response_secs` | u32 | 30 | Response grace; 10–300 s | No (TOML/JSON) |
| `cell_info.home_mode_display.*` | block? | — | Callsign SDS PID 220 | Yes |
| `cell_info.sds_broadcast.*` | block? | — | Extra periodic SDS | Yes |
| `cell_info.neighbor_cells_ca[]` | ≤7 | — | CA neighbours | Yes |
| `cell_info.dgna_*` | various | — | DGNA OTA | Yes |
| service flags (registration, sndcp, …) | bool | various | SYSINFO announcement | Yes |

---

## Brew

| Path | Type | Default | Meaning | Restart |
|---|---|---|---|---|
| `[brew]` absent | — | offline | No backhaul | Yes |
| `brew.host` | str | req | Host | Yes |
| `brew.port` | u16 | 443 | Port (a Pi uses 3003 in TetraPack deployments) | Yes |
| `brew.tls` | bool | req | WSS/HTTPS | Yes |
| `brew.username` | u32 | req | Digest SSID | Yes |
| `brew.password` | secret | req | Password | Yes |
| `brew.reconnect_delay_secs` | u64 | 15 | Reconnect | Yes |
| `brew.jitter_initial_latency_frames` | u8 | 0 | Jitter playout | Yes |
| `brew.feature_sds_enabled` | bool | true | SDS↔Brew | Yes |
| `brew.feature_rssi_export` | bool | false | RSSI 0xf4 | Yes |
| `brew.whitelisted_ssis` | [u32]? | — | Outbound filter | Yes |
| `brew.pbx_gateway_issis` | [u32]? | — | PBX gateways | Yes |

---

## Station (not stored in Cell/Brew profiles)

`config_version` (must be `"0.6"`), `stack_mode`, `debug_log`, `service_name`, `[dashboard]`, `[health]`, `[recovery]`, `[emergency]`, `[wx_service]` (runtime No).

## Security

`issi_whitelist` (**No** restart for the list), `whitelist_mode` (Yes), rate limits / max clients (Yes).

## Integrations (existing forms, except Asterisk)

| Section | Restart |
|---|---|
| `telegram_alerts` | No (except `alert_health`) |
| `dapnet`, `geoalarm`, `snom_notify` | No |
| `tpg2200_action`, `asterisk`, `telemetry`, `command` | Yes |

## Advanced

`cell_info.sds_command_control` (U-STATUS → restart/shutdown/kick_all) — Yes.

---

## Global checks (`StackConfig::validate`)

1. Soapy backend is consistent.
2. `secondary_carrier ≠ main_carrier`.
3. Soapy frequencies ↔ `FreqInfo`; dual-carrier passband + sample_rate.
4. `ms_txpwr_max_cell` 0–7; `rxlev_access_min_dbm` −125…−50 in steps of 5; IANA timezone; ≤7 unique neighbours.
5. Unknown keys → rejected while parsing.
