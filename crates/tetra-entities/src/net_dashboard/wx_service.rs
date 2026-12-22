//! Built-in WX/METAR fetch + decode, plus a short TAF summary.
//!
//! Fetches a station's raw METAR from aviationweather.gov and decodes it into a compact,
//! ASCII-only, human-readable line suitable for a TETRA SDS (which is ISO-8859-1 / ASCII
//! and length-limited). `TAF <ICAO>` uses the same host's TAF feed and keeps the prevailing
//! conditions plus the change groups that fit in one reply. Ported from the standalone
//! tetraflow-sds-bot so the capability is built into FlowStation — no separate process needed.
//!
//! Blocking HTTP; always call from a dedicated worker thread, never from the stack loop.

use std::time::Duration;

const METAR_API: &str = "https://aviationweather.gov/api/data/metar";
const USER_AGENT: &str = "FlowStation-WX";

/// Fetch the raw METAR string for an ICAO code (e.g. "LROP" -> "LROP 301600Z ...").
/// Returns Err(message) on network failure or when no data is returned.
pub fn fetch_metar_raw(icao: &str) -> Result<String, String> {
    let icao = sanitize_icao(icao);
    if icao.is_empty() {
        return Err("empty ICAO".to_string());
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| format!("client build failed: {e}"))?;
    let url = format!("{METAR_API}?ids={icao}&format=raw&taf=false");
    let body = client
        .get(url)
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("request failed: {e}"))?
        .text()
        .map_err(|e| format!("read failed: {e}"))?;
    let line = body
        .lines()
        .find(|l| !l.trim().is_empty())
        .ok_or_else(|| "no METAR data".to_string())?;
    Ok(line.trim().to_string())
}

/// Fetch and decode in one step. Output is ASCII-only and SDS-safe.
pub fn fetch_metar_decoded(icao: &str) -> Result<String, String> {
    let raw = fetch_metar_raw(icao)?;
    Ok(ascii_only(&decode_metar(&raw)))
}

/// Keep only the leading letters/digits of an ICAO token, uppercased, max 4 chars.
fn sanitize_icao(icao: &str) -> String {
    icao.trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(4)
        .collect::<String>()
        .to_uppercase()
}

/// Strip non-ASCII so the result fits an ISO-8859-1 SDS text payload.
fn ascii_only(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii()).collect()
}

/// Decode a raw METAR into a compact human-readable summary, fields separated by " | ".
/// Best-effort: unrecognised tokens are skipped. Ported from tetraflow-sds-bot.
pub fn decode_metar(raw: &str) -> String {
    let tokens: Vec<&str> = raw.split_whitespace().collect();
    if tokens.is_empty() {
        return raw.to_string();
    }

    let mut parts: Vec<String> = Vec::new();
    let mut i = 0;

    // Station identifier (4 letters)
    if i < tokens.len() && tokens[i].len() == 4 && tokens[i].chars().all(|c| c.is_ascii_alphabetic()) {
        parts.push(tokens[i].to_string());
        i += 1;
    }

    // Time e.g. 190900Z
    if i < tokens.len() && tokens[i].ends_with('Z') && tokens[i].len() == 7 {
        let t = tokens[i];
        if let (Ok(hh), Ok(mm)) = (t[2..4].parse::<u32>(), t[4..6].parse::<u32>()) {
            parts.push(format!("{hh:02}:{mm:02}Z"));
        }
        i += 1;
    }

    // AUTO / COR
    if i < tokens.len() && (tokens[i] == "AUTO" || tokens[i] == "COR") {
        i += 1;
    }

    // Wind e.g. 11005KT, 11005G15KT, VRB05KT
    if i < tokens.len() {
        let w = tokens[i];
        if w.ends_with("KT") || w.ends_with("MPS") {
            let unit = if w.ends_with("KT") { "kt" } else { "m/s" };
            let body = w.trim_end_matches("KT").trim_end_matches("MPS");
            if body.starts_with("VRB") {
                if let Ok(spd) = body[3..].parse::<u32>() {
                    parts.push(format!("Wind variable {spd}{unit}"));
                }
            } else if body.len() >= 5 {
                let dir = &body[..3];
                let spd_part = body[3..].split('G').next().unwrap_or("0");
                if let (Ok(d), Ok(spd)) = (dir.parse::<u32>(), spd_part.parse::<u32>()) {
                    let gust_str = if body.contains('G') {
                        let g: u32 = body.split('G').nth(1).unwrap_or("0").parse().unwrap_or(0);
                        format!(" gust {g}{unit}")
                    } else {
                        String::new()
                    };
                    parts.push(format!("Wind {d} {spd}{unit}{gust_str}"));
                }
            }
            i += 1;

            // Variable direction e.g. 080V160
            if i < tokens.len() && tokens[i].contains('V') && tokens[i].len() == 7 {
                let sides: Vec<&str> = tokens[i].split('V').collect();
                if sides.len() == 2 {
                    parts.push(format!("var {}-{}", sides[0], sides[1]));
                }
                i += 1;
            }
        }
    }

    // Visibility
    if i < tokens.len() {
        let v = tokens[i];
        if v == "CAVOK" {
            parts.push("CAVOK".to_string());
            i += 1;
        } else if v == "9999" {
            parts.push("Vis >10km".to_string());
            i += 1;
        } else if let Ok(m) = v.parse::<u32>() {
            if m <= 9999 {
                if m >= 1000 {
                    parts.push(format!("Vis {}km", m / 1000));
                } else {
                    parts.push(format!("Vis {m}m"));
                }
                i += 1;
            }
        }
    }

    // Remaining tokens
    while i < tokens.len() {
        let t = tokens[i];

        // Cloud layers
        if t.len() >= 6 && matches!(&t[..3], "FEW" | "SCT" | "BKN" | "OVC") {
            let cov = match &t[..3] {
                "FEW" => "Few",
                "SCT" => "SCT",
                "BKN" => "BKN",
                "OVC" => "OVC",
                other => other,
            };
            if let Ok(hundreds) = t[3..6].parse::<u32>() {
                parts.push(format!("{cov} {}ft", hundreds * 100));
            }
            i += 1;
            continue;
        }

        // Temp/dewpoint e.g. 17/01 or M02/M08
        if t.contains('/') && !t.starts_with('Q') && !t.starts_with('R') {
            let sides: Vec<&str> = t.split('/').collect();
            if sides.len() == 2 {
                let parse_t = |s: &str| -> Option<i32> {
                    if let Some(stripped) = s.strip_prefix('M') {
                        stripped.parse::<i32>().ok().map(|v| -v)
                    } else {
                        s.parse::<i32>().ok()
                    }
                };
                if let (Some(temp), Some(dew)) = (parse_t(sides[0]), parse_t(sides[1])) {
                    parts.push(format!("{temp}C/{dew}C"));
                    i += 1;
                    continue;
                }
            }
        }

        // QNH
        if let Some(rest) = t.strip_prefix('Q') {
            if let Ok(qnh) = rest.parse::<u32>() {
                parts.push(format!("Q{qnh}hPa"));
                i += 1;
                continue;
            }
        }
        if t.starts_with('A') && t.len() == 5 {
            if let Ok(v) = t[1..].parse::<u32>() {
                parts.push(format!("{:.2}inHg", v as f32 / 100.0));
                i += 1;
                continue;
            }
        }

        // Trend
        if t == "NOSIG" {
            parts.push("NOSIG".to_string());
            i += 1;
            continue;
        }
        if t == "TEMPO" {
            parts.push("TEMPO".to_string());
            i += 1;
            continue;
        }
        if t == "BECMG" {
            parts.push("BECMG".to_string());
            i += 1;
            continue;
        }

        // Weather phenomena
        let wx = match t {
            "BR" => Some("Mist"),
            "FG" => Some("Fog"),
            "HZ" => Some("Haze"),
            "TS" => Some("TS"),
            "SN" => Some("Snow"),
            "RA" => Some("Rain"),
            "DZ" => Some("Drizzle"),
            "GR" => Some("Hail"),
            "-RA" => Some("Lt rain"),
            "+RA" => Some("Hvy rain"),
            "-SN" => Some("Lt snow"),
            "+SN" => Some("Hvy snow"),
            "TSRA" | "+TSRA" => Some("TS+rain"),
            "MIFG" => Some("Shallow fog"),
            "FU" => Some("Smoke"),
            "SQ" => Some("Squall"),
            "FC" => Some("Funnel cloud"),
            _ => None,
        };
        if let Some(w) = wx {
            parts.push(w.to_string());
        }
        i += 1;
    }

    parts.join(" | ")
}

const TAF_API: &str = "https://aviationweather.gov/api/data/taf";
/// `queue_wx_reply` trims at 220 bytes. Stop short of that so a dropped change group is
/// marked with " +" instead of cut mid-token.
const TAF_SUMMARY_MAX: usize = 210;

/// Fetch the raw TAF bulletin for an ICAO code. Lines are joined: a forecast is often
/// wrapped. Returns Err when the feed has nothing for the station.
pub fn fetch_taf_raw(icao: &str) -> Result<String, String> {
    let icao = sanitize_icao(icao);
    if icao.is_empty() {
        return Err("empty ICAO".to_string());
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| format!("client build failed: {e}"))?;
    let url = format!("{TAF_API}?ids={icao}&format=raw");
    let body = client
        .get(url)
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("request failed: {e}"))?
        .text()
        .map_err(|e| format!("read failed: {e}"))?;
    let line = body
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if line.is_empty() || line.to_lowercase().contains("no data") {
        return Err("no TAF data".to_string());
    }
    Ok(line)
}

/// Fetch and summarise in one step. Output is ASCII-only and SDS-safe.
pub fn fetch_taf_decoded(icao: &str) -> Result<String, String> {
    let raw = fetch_taf_raw(icao)?;
    let decoded = ascii_only(&decode_taf(&raw));
    if decoded.is_empty() {
        return Err("no TAF data".to_string());
    }
    Ok(decoded)
}

/// Decode a raw TAF into a short summary: station, validity, prevailing wind / visibility /
/// weather / ceiling, then TEMPO, BECMG, FM and PROB groups while they fit in one SDS.
/// Best-effort: unrecognised tokens are skipped.
pub fn decode_taf(raw: &str) -> String {
    let tokens: Vec<&str> = raw.split_whitespace().collect();
    if tokens.is_empty() {
        return String::new();
    }
    let mut i = 0;
    // A preamble (a timestamp line, a product header) may sit in front of the bulletin.
    while i < tokens.len() && i < 8 {
        if tokens[i].eq_ignore_ascii_case("TAF") {
            i += 1;
            break;
        }
        if is_icao_station(tokens[i]) {
            break;
        }
        i += 1;
    }
    let mut flag = "";
    if i < tokens.len() && (tokens[i] == "AMD" || tokens[i] == "COR") {
        flag = tokens[i];
        i += 1;
    }
    let station = if i < tokens.len() && is_icao_station(tokens[i]) {
        let s = tokens[i];
        i += 1;
        s
    } else {
        return String::new();
    };
    // Issue time (ddhhmmZ) is less useful on a radio than the validity window.
    if i < tokens.len() && is_issue_time(tokens[i]) {
        i += 1;
    }
    let valid = if i < tokens.len() && is_validity(tokens[i]) {
        let v = format_validity(tokens[i]);
        i += 1;
        v
    } else {
        String::new()
    };

    let header = match (flag.is_empty(), valid.is_empty()) {
        (true, true) => format!("TAF {station}"),
        (true, false) => format!("TAF {station} {valid}"),
        (false, true) => format!("TAF {flag} {station}"),
        (false, false) => format!("TAF {flag} {station} {valid}"),
    };
    if i < tokens.len() && tokens[i] == "NIL" {
        return format!("{header}: NIL");
    }
    if i < tokens.len() && tokens[i] == "CNL" {
        return format!("{header} cancelled");
    }

    let groups = split_taf_groups(&tokens[i..]);
    let parts: Vec<String> = groups.iter().map(|g| summarize_group(g)).filter(|s| !s.is_empty()).collect();
    join_taf(&header, &parts)
}

struct TafGroup {
    label: String,
    tokens: Vec<String>,
}

fn split_taf_groups(tokens: &[&str]) -> Vec<TafGroup> {
    let mut groups = Vec::new();
    let mut cur = TafGroup { label: String::new(), tokens: Vec::new() };
    let mut i = 0;
    while i < tokens.len() {
        let t = tokens[i];
        if t == "RMK" {
            break;
        }
        if let Some((label, consumed)) = change_label(tokens, i) {
            if !cur.label.is_empty() || !cur.tokens.is_empty() {
                groups.push(cur);
            }
            cur = TafGroup { label, tokens: Vec::new() };
            i += consumed;
            continue;
        }
        if is_temp_forecast(t) || is_qnh_token(t) || is_wind_shear(t) {
            i += 1;
            continue;
        }
        cur.tokens.push(t.to_string());
        i += 1;
    }
    if !cur.label.is_empty() || !cur.tokens.is_empty() {
        groups.push(cur);
    }
    groups
}

/// A change group: TEMPO/BECMG/INTER with a validity, PROB30/40 (optionally TEMPO), or FM.
/// Returns the label and how many tokens it consumed.
fn change_label(tokens: &[&str], i: usize) -> Option<(String, usize)> {
    let t = tokens[i];
    if t == "TEMPO" || t == "BECMG" || t == "INTER" {
        if i + 1 < tokens.len() && is_validity(tokens[i + 1]) {
            return Some((format!("{t} {}", format_validity(tokens[i + 1])), 2));
        }
        return Some((t.to_string(), 1));
    }
    if t == "PROB30" || t == "PROB40" {
        if i + 1 < tokens.len() && (tokens[i + 1] == "TEMPO" || tokens[i + 1] == "INTER") {
            let kind = tokens[i + 1];
            if i + 2 < tokens.len() && is_validity(tokens[i + 2]) {
                return Some((format!("{t} {kind} {}", format_validity(tokens[i + 2])), 3));
            }
            return Some((format!("{t} {kind}"), 2));
        }
        if i + 1 < tokens.len() && is_validity(tokens[i + 1]) {
            return Some((format!("{t} {}", format_validity(tokens[i + 1])), 2));
        }
        return Some((t.to_string(), 1));
    }
    if let Some(hhmm) = t.strip_prefix("FM") {
        if hhmm.len() == 6 && hhmm.chars().all(|c| c.is_ascii_digit()) {
            return Some((format!("FM{hhmm}"), 1));
        }
    }
    if t == "FM" && i + 1 < tokens.len() && is_fm_time(tokens[i + 1]) {
        return Some((format!("FM{}", tokens[i + 1]), 2));
    }
    None
}

fn summarize_group(g: &TafGroup) -> String {
    let body = summarize_conditions(&g.tokens);
    if g.label.is_empty() {
        body
    } else if body.is_empty() {
        g.label.clone()
    } else {
        format!("{} {body}", g.label)
    }
}

enum TafCloud {
    Clear(&'static str),
    Layer { label: String, feet: u32, ceiling: bool },
}

fn summarize_conditions(tokens: &[String]) -> String {
    let toks: Vec<&str> = tokens.iter().map(|s| s.as_str()).collect();
    let mut wind = None;
    let mut vis = None;
    let mut wx: Vec<&str> = Vec::new();
    let mut ceiling: Option<(u32, String)> = None;
    let mut layer: Option<(u32, String)> = None;
    let mut clear: Option<&str> = None;
    let mut cavok = false;
    let mut i = 0;
    while i < toks.len() {
        let t = toks[i];
        if t == "CAVOK" {
            cavok = true;
            i += 1;
            continue;
        }
        if let Some(w) = parse_wind(t) {
            if wind.is_none() {
                wind = Some(w);
            }
            i += 1;
            if i < toks.len() && is_var_dir(toks[i]) {
                i += 1;
            }
            continue;
        }
        if let Some((v, n)) = parse_vis(&toks[i..]) {
            if vis.is_none() {
                vis = Some(v);
            }
            i += n;
            continue;
        }
        if let Some(cloud) = parse_cloud(t) {
            match cloud {
                TafCloud::Clear(name) => {
                    if clear.is_none() {
                        clear = Some(name);
                    }
                }
                TafCloud::Layer { label, feet, ceiling: is_ceiling } => {
                    if is_ceiling {
                        if ceiling.as_ref().map(|(h, _)| feet < *h).unwrap_or(true) {
                            ceiling = Some((feet, label));
                        }
                    } else if layer.as_ref().map(|(h, _)| feet < *h).unwrap_or(true) {
                        layer = Some((feet, label));
                    }
                }
            }
            i += 1;
            continue;
        }
        if t == "NSW" {
            i += 1;
            continue;
        }
        if let Some(w) = wx_word(t) {
            if wx.len() < 2 && !wx.contains(&w) {
                wx.push(w);
            }
        }
        i += 1;
    }

    let mut parts = Vec::new();
    if let Some(w) = wind {
        parts.push(w);
    }
    if cavok {
        parts.push("CAVOK".to_string());
    } else {
        if let Some(v) = vis {
            parts.push(v);
        }
        parts.extend(wx.into_iter().map(|w| w.to_string()));
        if let Some((_, label)) = ceiling {
            parts.push(label);
        } else if let Some((_, label)) = layer {
            parts.push(label);
        } else if let Some(c) = clear {
            parts.push(c.to_string());
        }
    }
    parts.join(" ")
}

fn parse_wind(w: &str) -> Option<String> {
    if !(w.ends_with("KT") || w.ends_with("MPS")) {
        return None;
    }
    let unit = if w.ends_with("KT") { "kt" } else { "m/s" };
    let body = w.trim_end_matches("KT").trim_end_matches("MPS");
    if let Some(rest) = body.strip_prefix("VRB") {
        let spd: u32 = rest.split('G').next().unwrap_or("").parse().ok()?;
        if let Some(g) = rest.split('G').nth(1) {
            let g: u32 = g.parse().ok()?;
            return Some(format!("Wind variable {spd}{unit} gust {g}{unit}"));
        }
        return Some(format!("Wind variable {spd}{unit}"));
    }
    if body.len() < 5 {
        return None;
    }
    let dir: u32 = body[..3].parse().ok()?;
    let rest = &body[3..];
    let spd: u32 = rest.split('G').next().unwrap_or("").parse().ok()?;
    if let Some(g) = rest.split('G').nth(1) {
        let g: u32 = g.parse().ok()?;
        Some(format!("Wind {dir} {spd}{unit} gust {g}{unit}"))
    } else {
        Some(format!("Wind {dir} {spd}{unit}"))
    }
}

/// Visibility in metres (ICAO) or statute miles (US). A leading whole number plus a
/// fraction (`1 1/2SM`) is two tokens.
fn parse_vis(toks: &[&str]) -> Option<(String, usize)> {
    let t = *toks.first()?;
    if t == "9999" {
        return Some(("Vis >10km".to_string(), 1));
    }
    if t.len() == 4 {
        if let Ok(m) = t.parse::<u32>() {
            if m >= 1000 {
                return Some((format!("Vis {}km", m / 1000), 1));
            }
            return Some((format!("Vis {m}m"), 1));
        }
    }
    if t.parse::<u32>().ok().filter(|n| *n < 10).is_some() {
        if let Some(next) = toks.get(1) {
            if let Some(v) = sm_vis(next) {
                return Some((format!("Vis {t} {v}"), 2));
            }
        }
    }
    sm_vis(t).map(|v| (format!("Vis {v}"), 1))
}

fn sm_vis(t: &str) -> Option<String> {
    let body = t.strip_suffix("SM")?;
    if body.is_empty() {
        return None;
    }
    if let Some(n) = body.strip_prefix('P') {
        if sm_number(n) {
            return Some(format!(">{n}SM"));
        }
    }
    if let Some(n) = body.strip_prefix('M') {
        if sm_number(n) {
            return Some(format!("<{n}SM"));
        }
    }
    if sm_number(body) {
        return Some(format!("{body}SM"));
    }
    None
}

fn sm_number(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '/')
}

fn parse_cloud(t: &str) -> Option<TafCloud> {
    match t {
        "SKC" | "CLR" | "NCD" => return Some(TafCloud::Clear("Clear")),
        "NSC" => return Some(TafCloud::Clear("NSC")),
        _ => {}
    }
    let (kind, rest, ceiling) = if let Some(rest) = t.strip_prefix("VV") {
        ("VV", rest, true)
    } else if t.len() >= 6 {
        let kind = match &t[..3] {
            "FEW" => "FEW",
            "SCT" => "SCT",
            "BKN" => "BKN",
            "OVC" => "OVC",
            _ => return None,
        };
        let ceiling = kind == "BKN" || kind == "OVC";
        (kind, &t[3..], ceiling)
    } else {
        return None;
    };
    if rest.len() < 3 {
        return None;
    }
    let feet = rest[..3].parse::<u32>().ok()? * 100;
    let extra = if rest[3..].contains("CB") {
        " CB"
    } else if rest[3..].contains("TCU") {
        " TCU"
    } else if rest.len() > 3 {
        return None;
    } else {
        ""
    };
    Some(TafCloud::Layer {
        label: format!("{kind} {feet}ft{extra}"),
        feet,
        ceiling,
    })
}

fn wx_word(t: &str) -> Option<&'static str> {
    Some(match t {
        "BR" => "Mist",
        "FG" => "Fog",
        "FZFG" => "Fz fog",
        "MIFG" => "Shallow fog",
        "BCFG" => "Fog patches",
        "PRFG" => "Partial fog",
        "HZ" => "Haze",
        "FU" => "Smoke",
        "DU" => "Dust",
        "SA" => "Sand",
        "VA" => "Volcanic ash",
        "SQ" => "Squall",
        "FC" => "Funnel",
        "TS" | "VCTS" => "TS",
        "RA" => "Rain",
        "-RA" => "Lt rain",
        "+RA" => "Hvy rain",
        "DZ" => "Drizzle",
        "-DZ" => "Lt drizzle",
        "+DZ" => "Hvy drizzle",
        "SN" => "Snow",
        "-SN" => "Lt snow",
        "+SN" => "Hvy snow",
        "SG" => "Snow grains",
        "PL" => "Ice pellets",
        "IC" => "Ice crystals",
        "GR" => "Hail",
        "GS" => "Small hail",
        "SHRA" => "Showers",
        "-SHRA" => "Lt showers",
        "+SHRA" => "Hvy showers",
        "SHSN" | "-SHSN" => "Snow showers",
        "+SHSN" => "Hvy snow showers",
        "TSRA" | "+TSRA" | "-TSRA" => "TS+rain",
        "TSSN" | "+TSSN" => "TS+snow",
        "FZRA" | "-FZRA" | "+FZRA" => "Fz rain",
        "FZDZ" | "-FZDZ" => "Fz drizzle",
        "SNRA" | "RASN" => "Snow/rain",
        "BLSN" => "Blowing snow",
        "DRSN" => "Drifting snow",
        "UP" => "Precip",
        "VCSH" => "Showers nearby",
        _ => return None,
    })
}

fn is_icao_station(t: &str) -> bool {
    t.len() == 4 && t.chars().all(|c| c.is_ascii_alphabetic())
}

fn is_issue_time(t: &str) -> bool {
    t.len() == 7 && t.ends_with('Z') && t[..6].chars().all(|c| c.is_ascii_digit())
}

fn is_validity(t: &str) -> bool {
    let b = t.as_bytes();
    b.len() == 9 && b[4] == b'/' && t.bytes().enumerate().all(|(i, c)| i == 4 || c.is_ascii_digit())
}

fn format_validity(t: &str) -> String {
    format!("{}-{}Z", &t[..4], &t[5..])
}

fn is_fm_time(t: &str) -> bool {
    t.len() == 6 && t.chars().all(|c| c.is_ascii_digit())
}

fn is_var_dir(t: &str) -> bool {
    let mut sides = t.split('V');
    match (sides.next(), sides.next(), sides.next()) {
        (Some(a), Some(b), None) => a.len() == 3 && b.len() == 3 && a.chars().all(|c| c.is_ascii_digit()) && b.chars().all(|c| c.is_ascii_digit()),
        _ => false,
    }
}

fn is_temp_forecast(t: &str) -> bool {
    (t.starts_with("TX") || t.starts_with("TN")) && t.contains('/')
}

fn is_qnh_token(t: &str) -> bool {
    if let Some(rest) = t.strip_prefix('Q') {
        return !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit());
    }
    t.starts_with('A') && t.len() == 5 && t[1..].chars().all(|c| c.is_ascii_digit())
}

fn is_wind_shear(t: &str) -> bool {
    t.starts_with("WS") && t.contains('/')
}

fn join_taf(header: &str, groups: &[String]) -> String {
    let mut out = header.to_string();
    if out.len() > TAF_SUMMARY_MAX {
        out.truncate(TAF_SUMMARY_MAX);
        return out;
    }
    let mut i = 0;
    while i < groups.len() {
        let more_after = i + 1 < groups.len();
        let reserve = if more_after { 2 } else { 0 };
        let add = 3 + groups[i].len(); // " | "
        if out.len() + add + reserve <= TAF_SUMMARY_MAX {
            out.push_str(" | ");
            out.push_str(&groups[i]);
            i += 1;
            continue;
        }
        if i == 0 {
            let budget = TAF_SUMMARY_MAX.saturating_sub(out.len() + 3 + reserve);
            let piece = clip_at_word(&groups[i], budget);
            if !piece.is_empty() {
                out.push_str(" | ");
                out.push_str(&piece);
            }
        }
        if i < groups.len() && out.len() + 2 <= TAF_SUMMARY_MAX {
            out.push_str(" +");
        }
        break;
    }
    out
}

fn clip_at_word(s: &str, budget: usize) -> String {
    if s.len() <= budget {
        return s.to_string();
    }
    if budget < 4 {
        return String::new();
    }
    let mut end = budget;
    if let Some(sp) = s[..end].rfind(' ') {
        if sp > budget / 2 {
            end = sp;
        }
    }
    s[..end].trim_end().to_string()
}

/// A recognised weather request: METAR (aviationweather, by ICAO), TAF (same source, short
/// forecast), WX (wttr.in, by free-text location) and APRSWX (aprs.fi weather station, by
/// callsign). Anything else gets no reply.
pub enum WxRequest {
    /// `METAR <ICAO>` — decoded aviationweather METAR for the station.
    Metar(String),
    /// `TAF <ICAO>` — short aviationweather TAF summary for the station.
    Taf(String),
    /// `WX <location>` — wttr.in current conditions for the location.
    Wx(String),
    /// `APRSWX <CALL>` — latest aprs.fi weather report of an APRS station. An empty string
    /// means a bare `APRSWX`; the caller substitutes `[aprs_wx].default_call`.
    Aprs(String),
}

/// Parse an SDS text payload into a weather request. Recognises `METAR <ICAO>`,
/// `TAF <ICAO>`, `WX <location>` and `APRSWX [CALL]`, case-insensitive. Returns `None`
/// for anything else — no PING/HELP/parrot/usage replies.
pub fn parse_wx_request(text: &str) -> Option<WxRequest> {
    let trimmed = text.trim();

    if let Some(rest) = strip_prefix_ci(trimmed, "METAR ") {
        let icao = sanitize_icao(rest);
        if icao.len() >= 3 {
            return Some(WxRequest::Metar(icao));
        }
        return None;
    }
    if let Some(rest) = strip_prefix_ci(trimmed, "TAF ") {
        let icao = sanitize_icao(rest);
        if icao.len() >= 3 {
            return Some(WxRequest::Taf(icao));
        }
        return None;
    }
    if trimmed.eq_ignore_ascii_case("APRSWX") {
        return Some(WxRequest::Aprs(String::new()));
    }
    if let Some(rest) = strip_prefix_ci(trimmed, "APRSWX ") {
        let call = sanitize_callsign(rest);
        if call.is_empty() {
            return Some(WxRequest::Aprs(String::new()));
        }
        if call.len() >= 3 {
            return Some(WxRequest::Aprs(call));
        }
        return None;
    }
    if let Some(rest) = strip_prefix_ci(trimmed, "WX ") {
        let loc = rest.trim();
        if !loc.is_empty() {
            return Some(WxRequest::Wx(loc.to_string()));
        }
        return None;
    }

    None
}

/// Fetch current conditions for a free-text location from wttr.in and format them as a
/// compact, ASCII-only, SDS-safe line. Output is byte-identical to tetraflow-sds-bot's
/// `fetch_wx`. Blocking HTTP; always call from a worker thread.
pub fn fetch_wx(location: &str) -> Result<String, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent("curl/7.0")
        .build()
        .map_err(|e| format!("client build failed: {e}"))?;

    let encoded = location.replace(' ', "+");
    // %l=location %C=condition %t=temp %f=feels %h=humidity %w=wind
    let url = format!("https://wttr.in/{encoded}?format=%l||%C||%t||%f||%h||%w");
    let body = client
        .get(&url)
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("request failed: {e}"))?
        .text()
        .map_err(|e| format!("read failed: {e}"))?;

    let line = body
        .lines()
        .find(|l| !l.trim().is_empty())
        .ok_or_else(|| "no WX data".to_string())?
        .trim()
        .to_string();

    let lower = line.to_lowercase();
    if lower.contains("unknown location") || lower.contains("sorry") {
        return Err("Location not found".to_string());
    }

    let fields: Vec<&str> = line.split("||").collect();
    if fields.len() < 6 {
        return Ok(ascii_only(&line));
    }

    let loc = fields[0].trim();
    let condition = fields[1].trim();
    let temp = clean_temp(fields[2].trim());
    let feels = clean_temp(fields[3].trim());
    let humidity = fields[4].trim().trim_end_matches('%');
    let wind = clean_wind(fields[5].trim());

    Ok(format!(
        "WX {loc}: {condition} Temp: {temp}C Feels: {feels}C Hum: {humidity}% Wind: {wind}. A TetraFlow Project."
    ))
}

// ───────────────────────────── APRS weather (aprs.fi) ─────────────────────────────

const APRSFI_API: &str = "https://api.aprs.fi/api/get";
/// aprs.fi asks API clients to identify themselves with a descriptive User-Agent.
const APRSFI_USER_AGENT: &str = "FlowStation-APRS-WX (+https://github.com/Aitorrio/bost-flowstation)";

/// Uppercase an APRS callsign/object name and keep only the characters aprs.fi accepts
/// in a station name (letters, digits, '-'), max 9 chars (e.g. "n0call-13" -> "N0CALL-13").
pub fn sanitize_callsign(s: &str) -> String {
    s.split_whitespace()
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(9)
        .collect::<String>()
        .to_uppercase()
}

/// Fetch the latest weather report of an APRS station from aprs.fi and format it as a
/// compact, ASCII-only, SDS-safe line. `max_age_secs` > 0 marks older reports with "OLD".
/// Blocking HTTP; always call from a worker thread.
pub fn fetch_aprs_wx(call: &str, apikey: &str, max_age_secs: u64) -> Result<String, String> {
    let call = sanitize_callsign(call);
    if call.is_empty() {
        return Err("empty callsign".to_string());
    }
    if apikey.trim().is_empty() {
        return Err("no aprs.fi API key configured".to_string());
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent(APRSFI_USER_AGENT)
        .build()
        .map_err(|e| format!("client build failed: {e}"))?;
    let resp: serde_json::Value = client
        .get(APRSFI_API)
        .query(&[
            ("name", call.as_str()),
            ("what", "wx"),
            ("apikey", apikey.trim()),
            ("format", "json"),
        ])
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("request failed: {}", e.without_url()))?
        .json()
        .map_err(|e| format!("bad JSON: {e}"))?;

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    format_aprs_wx(&call, &resp, now, max_age_secs)
}

/// Turn an aprs.fi `what=wx` response into the SDS line. Pure function (unit-tested).
///
/// aprs.fi units: temp °C, pressure mbar(=hPa), humidity %, wind_direction °, wind_speed and
/// wind_gust m/s, rain_1h/rain_24h/rain_mn mm, luminosity W/m². All values arrive as strings.
/// Output example:
/// `N0CALL-13 14:05Z | 12.3C | 78% | 1016.4hPa | Wind SW 11km/h gust 25 | Rain 1h 0.2 today 3.1mm`
pub fn format_aprs_wx(call: &str, resp: &serde_json::Value, now_unix: i64, max_age_secs: u64) -> Result<String, String> {
    if resp.get("result").and_then(|v| v.as_str()) != Some("ok") {
        let desc = resp.get("description").and_then(|v| v.as_str()).unwrap_or("aprs.fi error");
        return Err(desc.to_string());
    }
    let entry = resp
        .get("entries")
        .and_then(|e| e.as_array())
        .and_then(|a| a.first())
        .ok_or_else(|| "no WX data".to_string())?;

    // aprs.fi returns numbers as strings; accept real numbers too.
    let num = |k: &str| -> Option<f64> {
        let v = entry.get(k)?;
        match v {
            serde_json::Value::Number(n) => n.as_f64(),
            serde_json::Value::String(s) => s.trim().parse::<f64>().ok(),
            _ => None,
        }
    };

    let name = entry
        .get("name")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| call.to_string());
    let mut parts: Vec<String> = Vec::new();

    let mut head = name;
    if let Some(ts) = num("time").map(|t| t as i64) {
        let secs = ts.rem_euclid(86_400);
        head.push_str(&format!(" {:02}:{:02}Z", secs / 3600, (secs % 3600) / 60));
        if max_age_secs > 0 && now_unix > 0 && now_unix - ts > max_age_secs as i64 {
            head.push_str(" OLD");
        }
    }
    parts.push(head);

    if let Some(t) = num("temp") {
        parts.push(format!("{t:.1}C"));
    }
    if let Some(h) = num("humidity") {
        parts.push(format!("{h:.0}%"));
    }
    if let Some(p) = num("pressure") {
        parts.push(format!("{p:.1}hPa"));
    }
    if let Some(ws) = num("wind_speed") {
        let kmh = ws * 3.6;
        let mut w = if kmh < 0.5 {
            "Wind calm".to_string()
        } else {
            match num("wind_direction") {
                Some(d) => format!("Wind {} {:.0}km/h", compass16(d), kmh),
                None => format!("Wind {:.0}km/h", kmh),
            }
        };
        if let Some(g) = num("wind_gust") {
            let gk = g * 3.6;
            if gk >= 0.5 && gk > kmh {
                w.push_str(&format!(" gust {gk:.0}"));
            }
        }
        parts.push(w);
    }
    let r1 = num("rain_1h");
    let rmn = num("rain_mn");
    let r24 = num("rain_24h");
    if r1.is_some() || rmn.is_some() || r24.is_some() {
        let mut r = String::from("Rain");
        if let Some(v) = r1 {
            r.push_str(&format!(" 1h {v:.1}"));
        }
        if let Some(v) = rmn {
            r.push_str(&format!(" today {v:.1}"));
        } else if let Some(v) = r24 {
            r.push_str(&format!(" 24h {v:.1}"));
        }
        r.push_str("mm");
        parts.push(r);
    }
    if let Some(l) = num("luminosity") {
        parts.push(format!("Sun {l:.0}W/m2"));
    }

    if parts.len() == 1 {
        return Err("no WX data".to_string());
    }
    Ok(ascii_only(&parts.join(" | ")))
}

/// Wind direction in degrees -> 16-point compass (N, NNE, NE, ...).
fn compass16(deg: f64) -> &'static str {
    const P: [&str; 16] = [
        "N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW", "NW", "NNW",
    ];
    let idx = ((deg.rem_euclid(360.0) / 22.5) + 0.5).floor() as usize % 16;
    P[idx]
}

/// Keep only digits and sign from a temperature string, e.g. "+18°C" -> "+18".
fn clean_temp(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_digit() || *c == '+' || *c == '-').collect()
}

/// Replace wttr.in arrow glyphs with compass text and strip any remaining non-ASCII,
/// e.g. "↗ 14km/h" -> "NE 14km/h".
fn clean_wind(s: &str) -> String {
    let s = s
        .replace('↑', "N")
        .replace('↗', "NE")
        .replace('→', "E")
        .replace('↘', "SE")
        .replace('↓', "S")
        .replace('↙', "SW")
        .replace('←', "W")
        .replace('↖', "NW");
    s.chars().filter(|c| c.is_ascii()).collect()
}

/// Case-insensitive prefix strip.
fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

/// Rewrite (or insert) the `[wx_service]` section in the TOML file, preserving everything
/// else. The whole section is regenerated from the override values; an existing
/// `[wx_service]` block (from its header until the next section header or EOF) is replaced.
pub fn write_wx_to_toml(config_path: &str, ov: &tetra_config::bluestation::WxRuntimeOverride) -> std::io::Result<()> {
    let original = std::fs::read_to_string(config_path)?;

    let icao_escaped = ov.periodic_icao.replace('\\', "\\\\").replace('"', "\\\"");
    let section = format!(
        "[wx_service]\n\
         enabled = {}\n\
         service_issi = {}\n\
         periodic_enabled = {}\n\
         periodic_issi = {}\n\
         periodic_is_group = {}\n\
         periodic_icao = \"{}\"\n\
         periodic_interval_secs = {}",
        ov.enabled, ov.service_issi, ov.periodic_enabled, ov.periodic_issi, ov.periodic_is_group, icao_escaped, ov.periodic_interval_secs
    );

    let lines: Vec<&str> = original.lines().collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 10);
    let mut i = 0;
    let mut replaced = false;

    while i < lines.len() {
        let trimmed = lines[i].trim_start();
        if trimmed.starts_with("[wx_service]") {
            // Replace this whole section: emit the regenerated block, then skip the old
            // section's body up to (but not including) the next section header / EOF.
            out.push(section.clone());
            replaced = true;
            i += 1;
            while i < lines.len() {
                let t = lines[i].trim_start();
                if t.starts_with('[') && t.contains(']') {
                    break; // next section starts; stop skipping
                }
                i += 1;
            }
            continue;
        }
        out.push(lines[i].to_string());
        i += 1;
    }

    if !replaced {
        if !out.is_empty() && !out.last().map(|l| l.is_empty()).unwrap_or(true) {
            out.push(String::new());
        }
        out.push(section);
    }

    let mut new_content = out.join("\n");
    if original.ends_with('\n') {
        new_content.push('\n');
    }

    let backup = format!("{config_path}.wx.bak");
    let _ = std::fs::copy(config_path, &backup);
    super::server::atomic_write(config_path, &new_content)
}

/// TOML basic-string escape for values written by the dashboard.
fn toml_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Normalise a callsign typed in the dashboard: trim, uppercase, keep `A-Z 0-9 -` only.
pub fn sanitize_aprs_call(s: &str) -> String {
    s.trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(12)
        .collect::<String>()
        .to_uppercase()
}

/// Rewrite (or insert) the `[aprs_wx]` section in the TOML file, preserving everything
/// else. Same approach as [`write_wx_to_toml`]: the whole section is regenerated from the
/// override values, and an existing `[aprs_wx]` block (from its header up to the next
/// section header or EOF) is replaced. A commented-out example (`# [aprs_wx]`) is left alone.
pub fn write_aprs_wx_to_toml(config_path: &str, ov: &tetra_config::bluestation::AprsWxRuntimeOverride) -> std::io::Result<()> {
    let original = std::fs::read_to_string(config_path)?;

    let section = format!(
        "[aprs_wx]\n\
         apikey = \"{}\"\n\
         default_call = \"{}\"\n\
         max_age_secs = {}\n\
         periodic_enabled = {}\n\
         periodic_call = \"{}\"\n\
         periodic_dest = {}\n\
         periodic_is_group = {}\n\
         periodic_interval_secs = {}",
        toml_escape(&ov.apikey),
        toml_escape(&ov.default_call),
        ov.max_age_secs,
        ov.periodic_enabled,
        toml_escape(&ov.periodic_call),
        ov.periodic_dest,
        ov.periodic_is_group,
        ov.periodic_interval_secs
    );

    let lines: Vec<&str> = original.lines().collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 12);
    let mut i = 0;
    let mut replaced = false;

    while i < lines.len() {
        let trimmed = lines[i].trim_start();
        if trimmed.starts_with("[aprs_wx]") {
            // Keep a blank line before the section, even if the previous section's writer
            // (e.g. write_wx_to_toml) swallowed it.
            if out.last().is_some_and(|l| !l.trim().is_empty()) {
                out.push(String::new());
            }
            out.push(section.clone());
            replaced = true;
            i += 1;
            while i < lines.len() {
                let t = lines[i].trim_start();
                if t.starts_with('[') && t.contains(']') {
                    break;
                }
                i += 1;
            }
            if i < lines.len() {
                out.push(String::new()); // keep a blank line before the next section
            }
            continue;
        }
        out.push(lines[i].to_string());
        i += 1;
    }

    if !replaced {
        if !out.is_empty() && !out.last().map(|l| l.is_empty()).unwrap_or(true) {
            out.push(String::new());
        }
        out.push(section);
    }

    let mut new_content = out.join("\n");
    if original.ends_with('\n') || !replaced {
        new_content.push('\n');
    }

    let backup = format!("{config_path}.aprs_wx.bak");
    let _ = std::fs::copy(config_path, &backup);
    super::server::atomic_write(config_path, &new_content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize() {
        assert_eq!(sanitize_icao(" lrop "), "LROP");
        assert_eq!(sanitize_icao("LROP123"), "LROP");
        assert_eq!(sanitize_icao("kjfk"), "KJFK");
    }

    #[test]
    fn decode_basic() {
        let raw = "LROP 301600Z 11005KT 9999 FEW040 SCT100 17/01 Q1018 NOSIG";
        let out = decode_metar(raw);
        assert!(out.contains("LROP"));
        assert!(out.contains("16:00Z"));
        assert!(out.contains("Wind 110 5kt"));
        assert!(out.contains("Vis >10km"));
        assert!(out.contains("Few 4000ft"));
        assert!(out.contains("17C/1C"));
        assert!(out.contains("Q1018hPa"));
        assert!(out.contains("NOSIG"));
    }

    #[test]
    fn decode_gust_and_negative_temp() {
        let raw = "EHAM 301600Z 27015G25KT 8000 BKN010 M02/M05 Q0998";
        let out = decode_metar(raw);
        assert!(out.contains("gust 25kt"));
        assert!(out.contains("-2C/-5C"));
        assert!(out.contains("Vis 8km"));
    }

    #[test]
    fn decode_cavok_vrb() {
        let raw = "LICJ 301600Z VRB03KT CAVOK 25/12 Q1015";
        let out = decode_metar(raw);
        assert!(out.contains("Wind variable 3kt"));
        assert!(out.contains("CAVOK"));
    }

    #[test]
    fn request_metar_prefix() {
        assert!(matches!(parse_wx_request("METAR LROP"), Some(WxRequest::Metar(ref s)) if s == "LROP"));
        assert!(matches!(parse_wx_request("metar kjfk"), Some(WxRequest::Metar(ref s)) if s == "KJFK"));
    }

    #[test]
    fn request_taf_prefix() {
        assert!(matches!(parse_wx_request("TAF LROP"), Some(WxRequest::Taf(ref s)) if s == "LROP"));
        assert!(matches!(parse_wx_request("taf kjfk please"), Some(WxRequest::Taf(ref s)) if s == "KJFK"));
        assert!(parse_wx_request("TAF LR").is_none());
        assert!(parse_wx_request("TAFFY LROP").is_none());
    }

    #[test]
    fn decode_taf_prevailing_and_changes() {
        let raw = "TAF LROP 181100Z 1812/1912 25012KT 9999 SCT030 TEMPO 1812/1818 25015G25KT 4000 -RA BKN012 BECMG 1818/1820 20008KT";
        assert_eq!(
            decode_taf(raw),
            "TAF LROP 1812-1912Z | Wind 250 12kt Vis >10km SCT 3000ft | TEMPO 1812-1818Z Wind 250 15kt gust 25kt Vis 4km Lt rain BKN 1200ft | BECMG 1818-1820Z Wind 200 8kt"
        );
    }

    #[test]
    fn decode_taf_nil_cancelled_cavok_and_prob() {
        assert_eq!(decode_taf("TAF EGLL 181100Z NIL"), "TAF EGLL: NIL");
        assert_eq!(decode_taf("TAF AMD LROP 181200Z 1812/1912 CNL"), "TAF AMD LROP 1812-1912Z cancelled");
        assert_eq!(
            decode_taf("TAF LIRF 181100Z 1812/1912 32008KT CAVOK TEMPO 1812/1816 32015G28KT"),
            "TAF LIRF 1812-1912Z | Wind 320 8kt CAVOK | TEMPO 1812-1816Z Wind 320 15kt gust 28kt"
        );
        assert_eq!(
            decode_taf("TAF EHAM 181100Z 1812/1918 24012KT 9999 FEW025 PROB30 TEMPO 1814/1818 4000 TSRA BKN010CB"),
            "TAF EHAM 1812-1918Z | Wind 240 12kt Vis >10km FEW 2500ft | PROB30 TEMPO 1814-1818Z Vis 4km TS+rain BKN 1000ft CB"
        );
    }

    #[test]
    fn decode_taf_us_and_metres() {
        assert_eq!(
            decode_taf("TAF KJFK 181720Z 1818/1924 25015G25KT P6SM SCT040 BKN250 FM190000 22012KT P6SM SCT050 FM190600 19008KT P6SM SKC"),
            "TAF KJFK 1818-1924Z | Wind 250 15kt gust 25kt Vis >6SM BKN 25000ft | FM190000 Wind 220 12kt Vis >6SM SCT 5000ft | FM190600 Wind 190 8kt Vis >6SM Clear"
        );
        assert_eq!(
            decode_taf("TAF KORD 181130Z 1812/1918 18010KT 1 1/2SM BR BKN015"),
            "TAF KORD 1812-1918Z | Wind 180 10kt Vis 1 1/2SM Mist BKN 1500ft"
        );
        assert_eq!(
            decode_taf("TAF UUWW 181100Z 1812/1818 VRB03MPS 0800 FZFG OVC003"),
            "TAF UUWW 1812-1818Z | Wind variable 3m/s Vis 800m Fz fog OVC 300ft"
        );
        // NSW is "no significant weather" and is not worth a slot. Remarks and the max/min
        // temperature groups are dropped.
        assert_eq!(
            decode_taf("TAF LROP 181100Z 1812/1912 25012KT 4000 -RA BKN012 TX12/1815Z BECMG 1815/1818 9999 NSW SCT040 RMK NEXT"),
            "TAF LROP 1812-1912Z | Wind 250 12kt Vis 4km Lt rain BKN 1200ft | BECMG 1815-1818Z Vis >10km SCT 4000ft"
        );
    }

    #[test]
    fn decode_taf_preamble_and_length_cap() {
        let wrapped = "2026/12/18 11:00\nTAF COR LROP 181100Z 1812/1912 25012KT 9999 NSC";
        assert_eq!(decode_taf(wrapped), "TAF COR LROP 1812-1912Z | Wind 250 12kt Vis >10km NSC");

        let mut raw = String::from("TAF KJFK 181720Z 1818/1924 25015G25KT P6SM BKN040");
        for h in 0..12 {
            raw.push_str(&format!(" FM19{h:02}00 18010KT P6SM SCT040"));
        }
        let out = decode_taf(&raw);
        assert!(out.len() <= 210, "{} bytes: {out}", out.len());
        assert!(out.ends_with(" +"), "{out}");
        assert!(out.starts_with("TAF KJFK 1818-1924Z | Wind 250 15kt gust 25kt Vis >6SM BKN 4000ft | FM"));
    }

    #[test]
    fn request_wx_prefix() {
        assert!(matches!(parse_wx_request("WX Bucharest"), Some(WxRequest::Wx(ref s)) if s == "Bucharest"));
        assert!(matches!(parse_wx_request("wx Cluj Napoca"), Some(WxRequest::Wx(ref s)) if s == "Cluj Napoca"));
    }

    #[test]
    fn request_aprs() {
        assert!(matches!(parse_wx_request("APRSWX N0CALL-13"), Some(WxRequest::Aprs(ref s)) if s == "N0CALL-13"));
        assert!(matches!(parse_wx_request("aprswx n0call-13 bitte"), Some(WxRequest::Aprs(ref s)) if s == "N0CALL-13"));
        assert!(matches!(parse_wx_request("AprsWx"), Some(WxRequest::Aprs(ref s)) if s.is_empty()));
        assert!(matches!(parse_wx_request(" APRSWX "), Some(WxRequest::Aprs(ref s)) if s.is_empty()));
        assert!(parse_wx_request("APRSWX AB").is_none());
        // Plain "APRS" stays free (e.g. for a future position query) and is not a WX command.
        assert!(parse_wx_request("APRS").is_none());
        assert!(parse_wx_request("APRS N0CALL-13").is_none());
        assert!(parse_wx_request("APRSWXX").is_none());
    }

    #[test]
    fn aprs_format_full() {
        let v: serde_json::Value = serde_json::from_str(
            r#"{"command":"get","result":"ok","found":1,"what":"wx","entries":[{"name":"N0CALL-13","time":"1762524300",
            "temp":"12.3","pressure":"1016.4","humidity":"78","wind_direction":"225","wind_speed":"3.1","wind_gust":"6.9",
            "rain_1h":"0.2","rain_24h":"4.0","rain_mn":"3.1","luminosity":"120"}]}"#,
        )
        .unwrap();
        let out = format_aprs_wx("N0CALL-13", &v, 1762524300 + 60, 3600).unwrap();
        assert_eq!(
            out,
            "N0CALL-13 14:05Z | 12.3C | 78% | 1016.4hPa | Wind SW 11km/h gust 25 | Rain 1h 0.2 today 3.1mm | Sun 120W/m2"
        );
        assert!(out.len() <= 220);
    }

    #[test]
    fn aprs_format_partial_old_calm() {
        let v: serde_json::Value = serde_json::from_str(
            r#"{"result":"ok","entries":[{"name":"DL0ABC-13","time":"1000","temp":"-2.5","wind_speed":"0","wind_direction":"0"}]}"#,
        )
        .unwrap();
        let out = format_aprs_wx("DL0ABC-13", &v, 1000 + 7200, 3600).unwrap();
        assert_eq!(out, "DL0ABC-13 00:16Z OLD | -2.5C | Wind calm");
    }

    #[test]
    fn aprs_format_errors() {
        let fail: serde_json::Value = serde_json::from_str(r#"{"result":"fail","description":"authentication failed"}"#).unwrap();
        assert_eq!(format_aprs_wx("X", &fail, 0, 0).unwrap_err(), "authentication failed");
        let empty: serde_json::Value = serde_json::from_str(r#"{"result":"ok","found":0,"entries":[]}"#).unwrap();
        assert!(format_aprs_wx("X", &empty, 0, 0).is_err());
    }

    #[test]
    fn compass() {
        assert_eq!(compass16(0.0), "N");
        assert_eq!(compass16(359.0), "N");
        assert_eq!(compass16(225.0), "SW");
        assert_eq!(compass16(100.0), "E");
    }

    #[test]
    fn request_only_two_commands() {
        // Anything that is not METAR/TAF/WX/APRSWX yields no command (no PING/HELP/bare/usage).
        assert!(parse_wx_request("PING").is_none());
        assert!(parse_wx_request("HELP").is_none());
        assert!(parse_wx_request("LROP").is_none());
        assert!(parse_wx_request("hello there").is_none());
        assert!(parse_wx_request("METAR LR").is_none()); // too short
        assert!(parse_wx_request("WX ").is_none()); // empty location
    }

    #[test]
    fn write_toml_replace_section() {
        let cfg = "[cell]\nfoo = 1\n\n[wx_service]\nenabled = false\nservice_issi = 9998\n\n[security]\nbar = 2\n";
        let dir = std::env::temp_dir();
        let path = dir.join("fs_wx_test_replace.toml");
        std::fs::write(&path, cfg).unwrap();
        let ov = tetra_config::bluestation::WxRuntimeOverride {
            enabled: true,
            service_issi: 9000,
            periodic_enabled: true,
            periodic_issi: 1234,
            periodic_is_group: false,
            periodic_icao: "LROP".to_string(),
            periodic_interval_secs: 600,
        };
        write_wx_to_toml(path.to_str().unwrap(), &ov).unwrap();
        let out = std::fs::read_to_string(&path).unwrap();
        assert!(out.contains("enabled = true"));
        assert!(out.contains("service_issi = 9000"));
        assert!(out.contains("periodic_icao = \"LROP\""));
        // Other sections preserved.
        assert!(out.contains("[cell]"));
        assert!(out.contains("[security]"));
        assert!(out.contains("bar = 2"));
        // Old value gone.
        assert!(!out.contains("service_issi = 9998"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn write_toml_append_when_missing() {
        let cfg = "[cell]\nfoo = 1\n";
        let dir = std::env::temp_dir();
        let path = dir.join("fs_wx_test_append.toml");
        std::fs::write(&path, cfg).unwrap();
        let ov = tetra_config::bluestation::WxRuntimeOverride {
            enabled: true,
            service_issi: 9998,
            periodic_enabled: false,
            periodic_issi: 0,
            periodic_is_group: false,
            periodic_icao: String::new(),
            periodic_interval_secs: 1800,
        };
        write_wx_to_toml(path.to_str().unwrap(), &ov).unwrap();
        let out = std::fs::read_to_string(&path).unwrap();
        assert!(out.contains("[wx_service]"));
        assert!(out.contains("enabled = true"));
        assert!(out.contains("[cell]"));
        let _ = std::fs::remove_file(&path);
    }

    fn aprs_ov() -> tetra_config::bluestation::AprsWxRuntimeOverride {
        tetra_config::bluestation::AprsWxRuntimeOverride {
            apikey: "123456.abc\"def".to_string(),
            default_call: "N0CALL-13".to_string(),
            max_age_secs: 3600,
            periodic_enabled: true,
            periodic_call: String::new(),
            periodic_dest: 26302,
            periodic_is_group: true,
            periodic_interval_secs: 1800,
        }
    }

    #[test]
    fn aprs_call_is_sanitised() {
        assert_eq!(sanitize_aprs_call(" n0call-13 "), "N0CALL-13");
        assert_eq!(sanitize_aprs_call("DL0ABC 13;\""), "DL0ABC13");
    }

    #[test]
    fn write_aprs_toml_replaces_section_and_keeps_the_rest() {
        let cfg =
            "[cell]\nfoo = 1\n\n[aprs_wx]\napikey = \"old\"\ndefault_call = \"X\"\n\n# comment of the next section\n[security]\nbar = 2\n";
        let path = std::env::temp_dir().join("fs_aprs_wx_test_replace.toml");
        std::fs::write(&path, cfg).unwrap();
        write_aprs_wx_to_toml(path.to_str().unwrap(), &aprs_ov()).unwrap();
        let out = std::fs::read_to_string(&path).unwrap();
        assert_eq!(out.matches("[aprs_wx]").count(), 1);
        assert!(out.contains("apikey = \"123456.abc\\\"def\""));
        assert!(out.contains("default_call = \"N0CALL-13\""));
        assert!(out.contains("periodic_dest = 26302"));
        assert!(out.contains("periodic_is_group = true"));
        assert!(!out.contains("\"old\""));
        assert!(out.contains("[cell]\nfoo = 1"));
        assert!(out.contains("[security]\nbar = 2"));
        // The result must still parse as the station config section it is.
        let parsed: toml::Value = toml::from_str(&out).unwrap();
        assert_eq!(parsed["aprs_wx"]["apikey"].as_str(), Some("123456.abc\"def"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn write_aprs_toml_keeps_blank_line_after_wx_service() {
        // write_wx_to_toml leaves [aprs_wx] directly below [wx_service]; we put the blank line back.
        let cfg = "[wx_service]\nenabled = true\nperiodic_interval_secs = 300\n[aprs_wx]\napikey = \"old\"\n";
        let path = std::env::temp_dir().join("fs_aprs_wx_test_blank.toml");
        std::fs::write(&path, cfg).unwrap();
        write_aprs_wx_to_toml(path.to_str().unwrap(), &aprs_ov()).unwrap();
        let out = std::fs::read_to_string(&path).unwrap();
        assert!(out.contains("periodic_interval_secs = 300\n\n[aprs_wx]\n"), "got:\n{out}");
        assert_eq!(out.matches("\n\n\n").count(), 0);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn saving_both_sections_keeps_them_apart() {
        // The dashboard's single Save writes [wx_service] first, then [aprs_wx].
        let cfg = "[cell_info]\nfoo = 1\n\n[wx_service]\nenabled = false\n\n[aprs_wx]\napikey = \"old\"\n\n[security]\nbar = 2\n";
        let path = std::env::temp_dir().join("fs_aprs_wx_test_both.toml");
        std::fs::write(&path, cfg).unwrap();
        let wx = tetra_config::bluestation::WxRuntimeOverride {
            enabled: true,
            service_issi: 9998,
            periodic_enabled: false,
            periodic_issi: 0,
            periodic_is_group: false,
            periodic_icao: String::new(),
            periodic_interval_secs: 300,
        };
        write_wx_to_toml(path.to_str().unwrap(), &wx).unwrap();
        write_aprs_wx_to_toml(path.to_str().unwrap(), &aprs_ov()).unwrap();
        let out = std::fs::read_to_string(&path).unwrap();
        assert!(out.contains("periodic_interval_secs = 300\n\n[aprs_wx]\n"), "got:\n{out}");
        assert!(out.contains("periodic_interval_secs = 1800\n\n[security]\n"), "got:\n{out}");
        let parsed: toml::Value = toml::from_str(&out).unwrap();
        assert_eq!(parsed["wx_service"]["enabled"].as_bool(), Some(true));
        assert_eq!(parsed["aprs_wx"]["default_call"].as_str(), Some("N0CALL-13"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn write_aprs_toml_appends_and_ignores_commented_example() {
        let cfg = "[cell]\nfoo = 1\n# [aprs_wx]\n# apikey = \"123\"\n";
        let path = std::env::temp_dir().join("fs_aprs_wx_test_append.toml");
        std::fs::write(&path, cfg).unwrap();
        write_aprs_wx_to_toml(path.to_str().unwrap(), &aprs_ov()).unwrap();
        let out = std::fs::read_to_string(&path).unwrap();
        assert!(out.contains("# [aprs_wx]\n# apikey = \"123\""));
        assert!(out.ends_with("periodic_interval_secs = 1800\n"));
        let parsed: toml::Value = toml::from_str(&out).unwrap();
        assert_eq!(parsed["aprs_wx"]["default_call"].as_str(), Some("N0CALL-13"));
        let _ = std::fs::remove_file(&path);
    }
}
