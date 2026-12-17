# UX spec — visual configurator and profiles

> Sketch for FlowStation v0.4. Apply no longer always restarts: a save that
> the station can take in place does. Current behaviour is in the README
> (Config, live settings) and [`architecture.md`](architecture.md).

Inspired by `BTS Mia/bts-web/static/settings.html`, built into the FlowStation v0.4 dashboard (`page-config`).

## Goals

1. Operate RF / the TETRA network / Brew **without hand-editing TOML**.
2. Orthogonal catalogues: **Cell profiles** × **Brew profiles**.
3. Explicit apply → materialises `config.toml` → restart.
4. Keep the raw TOML editor as an escape hatch (collapsed).

## Config screen (order)

```
[Profiles]     Cell profile ▾   Brew profile ▾   [Apply & Restart]  [Save as…]
[RF]           TX/RX Hz, PPM, device, antennas, gains, Auto carrier
[Network]      MCC/MNC, LA, colour, duplex, services, hangtime, T351…
[Brew]         enable, host, port, tls, user, password, reconnect…
[Access…]      whitelist / existing integrations (unchanged)
[Advanced]     <details> raw TOML editor
```

## Catalogues

### Cell profile (`profiles/cell/<name>.json`)

JSON with subtrees:

```json
{
  "phy_io": { "backend": "SoapySdr", "soapysdr": { "tx_freq": …, "rx_freq": …, … } },
  "net_info": { "mcc": …, "mnc": … },
  "cell_info": { "freq_band": 4, "main_carrier": …, "duplex_spacing": …, … }
}
```

No `brew` section. Station/Integrations fields are not stored here.

### Brew profile (`profiles/brew/<name>.json`)

```json
{
  "host": "core.example",
  "port": 3003,
  "tls": true,
  "username": 28924,
  "password": "…",
  "reconnect_delay_secs": 15,
  "feature_sds_enabled": true,
  "feature_rssi_export": false,
  "whitelisted_ssis": null,
  "pbx_gateway_issis": null,
  "jitter_initial_latency_frames": 0
}
```

Special selection **No Brew / Offline** → on apply, `[brew]` is removed from the TOML.

### Active (`profiles/active.json`)

```json
{ "cell": "Default", "brew": "MNO-LAN" }
```

`brew: null` = offline.

## Flows

### Edit the live form

1. `GET /api/visual-config` → fills the forms from the current TOML (password masked).
2. `POST /api/visual-config` → merge fields into the TOML → validate → `.bak` → write.
3. Banner: "Restart to apply RF/network/Brew".

### Save as a profile

- **Save Cell profile**: captures the RF+Network forms → `POST /api/profiles/cell`.
- **Save Brew profile**: captures the Brew form → `POST /api/profiles/brew`.

### Apply & Restart

1. The user picks Cell + Brew (or Offline).
2. `POST /api/profiles/apply` `{ "cell": "Lab", "brew": "MNO-LAN"|null, "restart": true }`.
3. Backend: merge into the live TOML (keeps dashboard/security/integrations) → validate → write → optional `restart` through the existing control channel (the frontend already uses `wsSend({type:'restart'})`).

### First run

If there are no profiles: import the Cell from the current TOML (without brew) as `"Default"`; if `[brew]` is present, create a brew profile `"Default Brew"` and mark it active.

## Auto (RF)

Button next to `main_carrier` / `rx_freq`:

- Requires `freq_band == 4`, `reverse_operation == false`, TX Hz and duplex (table or custom).
- `main_carrier = (tx - 400_000_000 - offset) / 25_000` (integer).
- `rx_freq = tx - duplex_hz`.

## APIs

| Method | Path | Role |
|---|---|---|
| GET | `/api/visual-config` | Current typed form |
| POST | `/api/visual-config` | Save form → TOML |
| GET | `/api/profiles/cell` | List |
| GET/POST/PUT/DELETE | `/api/profiles/cell/<name>` | CRUD |
| POST | `/api/profiles/cell/<name>/duplicate` | Duplicate |
| GET | `/api/profiles/brew` | List |
| GET/POST/PUT/DELETE | `/api/profiles/brew/<name>` | CRUD |
| GET | `/api/profiles/active` | Active selection |
| POST | `/api/profiles/apply` | Combine + write TOML |

## Persistence

Directory next to `config.toml`:

```
<config_dir>/profiles/cell/*.json
<config_dir>/profiles/brew/*.json
<config_dir>/profiles/active.json
```

No SQLite (native Rust, portable to the `.deb`).

## i18n

Minimum EN/ES keys in the dashboard dictionary (`cfg_visual_*`, `profiles_*`).

## Out of scope for v1

- **Separate** RF and Network profiles (v1 = one combined Cell profile, as in BTS Mia).
- Typed editor for CA neighbours / SDS command control / Asterisk (they stay in TOML or the existing cards).
- Hot apply without a restart.
