# WAP packet data (SNDCP) — setup guide

TETRA Voxcaster can serve **WAP** to a packet-data-capable TETRA radio (e.g. a
Motorola MXP600 with the Openwave browser). Once configured, a radio can:

- activate a **PDP context** (packet-data session), authenticated with CHAP,
- be granted a dedicated **PDCH** (packet data channel),
- **browse a live base-station status page** over WAP — registered radios,
  uptime, SDS activity and station health, and
- with `[cell_info.wap_proxy]` enabled, open `http` and `https` pages, which the
  station fetches and converts into small WML decks.

Under the hood this is the TETRA SNDCP service (ETSI EN 300 392-2 clause 28)
plus an IPv4/UDP stack and a WTP/WSP/WAE gateway on the base station. The gateway
and its live status page were contributed by **David Harcus, MM7FDM**, on the
FlowStation stack.

---

## The feature is OFF until you configure it

There is **no WAP service unless you add the `[cell_info.wap_ip]` section** to
your `config.toml` with `enabled = true`. If the section is absent (or
`enabled = false`), the base station does not advertise or answer packet data
at all — that is by design, not a bug.

## Requirements

There is **one switch**: `[cell_info.wap_ip].enabled = true`. When set, the cell
runs the gateway and advertises `sndcp_service` + `advanced_link` in SYSINFO for
you — you do **not** need to set those flags by hand. Disabling (or removing)
the section is always safe and never affects startup.

| Setting | Where | Value |
|---|---|---|
| `enabled` | `[cell_info.wap_ip]` | `true` to turn WAP on |

The plain `sndcp_service` / `advanced_link` flags under `[cell_info]` are
advisory; the WAP switch drives what is actually advertised and run.

## config.toml

Add this to your `[cell_info]` block (uncomment and adjust):

```toml
[cell_info]
# ... your existing cell settings ...

[cell_info.wap_ip]
enabled                   = true        # the only switch needed to turn WAP on
address                   = "10.0.0.1"  # BS gateway IPv4 the radio targets — MUST be quoted
port                      = 9200        # UDP port the radio sends the WAP request to
response_ttl              = 32          # IPv4 TTL on the downlink reply
max_request_payload_bytes = 1024        # cap on an inbound request, in bytes (1–1024)
```

### Field reference

| Key | Type | Default | Notes |
|---|---|---|---|
| `enabled` | bool | `false` | Master switch for the gateway. |
| `address` | string | `"10.0.0.1"` | Gateway IPv4 the radio's browser points at. **Quote it** — a bare `10.0.0.1` is not valid TOML. |
| `port` | integer | `9200` | UDP port. `0` is rejected (falls back to the default). |
| `response_ttl` | integer | `32` | TTL on the reply datagram. `0` is rejected. |
| `max_request_payload_bytes` | integer | `1024` | Inbound request cap; clamped to `1`–`1024`. |

`[cell_info.wap_ip]` is a sub-table of `[cell_info]`, so it must appear **after**
the plain `[cell_info]` keys and before the next top-level `[section]`.

## Web proxy

The proxy is a second section, `[cell_info.wap_proxy]`. It does nothing unless
`[cell_info.wap_ip]` is enabled. A WSP GET for a host other than the gateway is
fetched, converted to WML, and returned. A page that does not fit in one reply
is split into decks; the radio walks them with the links on the page, and those
later decks are served from memory.

```toml
[cell_info.wap_proxy]
enabled            = true
mode               = "allowlist"             # "allowlist" (default) or "open"
allowlist          = ["lite.duckduckgo.com"] # hosts and their subdomains
issis              = [1001, 1002]            # empty = every radio; required when mode = "open"
timeout_secs       = 8                       # 1–30
max_fetch_bytes    = 200000                  # 4096–2000000
fetches_per_minute = 10                      # per radio; paging a fetched page is free
cache_secs         = 300                     # 30–3600
page_bytes         = 480                     # one WML deck, 120–520
```

| Key | Default | Notes |
|---|---|---|
| `enabled` | `false` | Master switch for fetching. |
| `mode` | `allowlist` | `allowlist` fetches only `allowlist` hosts. `open` fetches any public host and requires a non-empty `issis` list. |
| `allowlist` | empty | Required in `allowlist` mode. A listed host includes its subdomains. |
| `issis` | empty | Radios that may fetch. Empty allows every radio, except in `open` mode, where the list is required. |
| `timeout_secs` | `8` | Clamped to 1–30. |
| `max_fetch_bytes` | `200000` | Clamped to 4096–2000000. A longer body is cut. |
| `fetches_per_minute` | `10` | Per radio, clamped to 1–120. |
| `cache_secs` | `300` | How long a fetched page can be paged. Clamped to 30–3600. |
| `page_bytes` | `480` | Size of one deck sent to the radio. Clamped to 120–520. |

Only `http` and `https` are fetched, on port 80 or 443. Another port is
accepted when the host is on the allowlist. Private, loopback and link-local
addresses are refused, including after a redirect, unless that host is on the
allowlist. Scripts, styles and images are dropped. Forms are sent as GET. When
the proxy is on, the status page has a Web link.

The request and the page travel in the clear on the air.

## Radio-side setup

Point the radio's WAP/Openwave browser homepage at the gateway, e.g.:

```
http://10.0.0.1:9200/
```

Use the same `address` and `port` you set above. The homepage is one WML card.
It shows how many radios are registered, the station uptime, the station's LAN
address, and one line per radio: ISSI, signal in dBFS, and how long it has
been idle (`45s`, `4m`, `2h`, `3d`). A health line appears only when the
station is not OK. When the proxy is on, the card has a Web link. Each enabled
local service is a link with its live ISSI, for example `9996 DGNA`. Opening
the link shows a short help card for that ISSI and Back. Radios that do not
fit continue on the next card; the radio follows Prev and Next.

## Verifying it works

1. Restart the service and confirm it boots (no config error on the dashboard).
2. On the dashboard, `sndcp_service` shows as advertised in the cell's SYSINFO.
3. From the radio, open the browser homepage. The card lists the registered
   radios, the uptime and the station address, and it updates from live
   station state.

## Troubleshooting

**"config.toml does not parse — fix it on the Config page first"** (dashboard)
A TOML syntax error. The most common cause is an **unquoted IP address** —
write `address = "10.0.0.1"`, not `address = 10.0.0.1`. Also check the
`[cell_info.wap_ip]` header is placed after the plain `[cell_info]` keys.

**WAP isn't working but the station starts fine**
Check `[cell_info.wap_ip].enabled = true` is actually set and the section is
placed after the plain `[cell_info]` keys. Enabling it is all that is needed;
`sndcp_service`/`advanced_link` are advertised automatically. (Disabling WAP
never prevents startup — if the station won't boot, it is a different config
error; read the message on the dashboard Config page.)

**The radio can't reach the page**
Confirm the browser homepage host/port exactly match `address`/`port`, and that
the radio has an active packet-data (PDP) context.

**The page loads only sometimes, or stops when a call starts**
Packet data uses timeslot 4 of the main carrier while a radio is browsing, and
voice always has priority: a call that needs that slot (the third simultaneous
call on the carrier) ends the data session, and a radio cannot start one while
the slot carries a call. The radio retries by itself once the slot is free.

## How it uses the air interface

- A radio asks for packet data on the control channel. The grant names the NSAPI
  the radio requested and accepts it, and the radio moves to the packet data
  channel on **timeslot 4**. The other traffic slots stay free for voice,
  which is allocated from timeslot 2 upwards.
- The station accepts the radio's acknowledged advanced link. A request that
  arrives as SN-DATA on that link is answered with SN-DATA on the same link.
- While it is there, calls and text messages addressed to that radio are sent
  to it on the packet data channel, so it does not miss them. Group calls are
  announced on the main control channel only; the radio picks them up when it
  returns, at most about 10 seconds after its last page request.
- A radio that moves to another cell of a multi-cell station mid-session carries
  on there without activating a new context.

See also: [install-and-setup.md](install-and-setup.md).

---

*WAP packet-data (SNDCP) gateway and status page by **David Harcus, MM7FDM**.*
