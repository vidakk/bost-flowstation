//! WAP status page renderer (WML2 / XHTML Mobile Profile).
//!
//! Two independent page families share this module:
//!
//!   * The **rich raw-UDP** page: [`render_wml2_status`] drives a Full -> Compact
//!     -> Text -> Tiny size ladder and is served over a plain UDP datagram (no
//!     WTP/WSP), budgeted to a single 576-octet N-PDU (548 bytes after IPv4+UDP).
//!   * The **WSP browser** page: [`serve_wsp_path`] renders one WML card with the
//!     radio count, uptime, station address, registered radios and links to
//!     enabled local services. Overflow radios continue on `?s=` pages. A
//!     `?h=` link opens that service's help card.
//!
//! Operator-supplied text is escaped and length-limited by
//! [`escape_xhtml_text_limited`] before it ever reaches the markup. The body is
//! byte-for-byte ASCII with no trailing newline.

/// Raw-UDP page cap: 576-octet one-slot N-PDU minus the 28-byte IPv4+UDP header.
pub const DEFAULT_WAP_STATUS_MAX_BYTES: usize = 548;

/// WML home card budget. The MXP600 displayed pages of about this size.
pub const WSP_HOME_MAX: usize = 400;

/// WSP content-type short-integers (never a textual MIME string).
pub const WSP_CT_WML: u8 = 0x88; // application/vnd.wap.wmlc
pub const WSP_CT_XHTML: u8 = 0xC5; // application/vnd.wap.xhtml+xml

// Escaped-byte caps per field (§4.4).
const CAP_TITLE: usize = 24;
const CAP_STATE: usize = 20;
const CAP_VERSION: usize = 32;
const CAP_LAST: usize = 32;
const CAP_HEALTH: usize = 32;
// Browser-page overrides (§4.4).

// Shared literals (§4.1). The rich/raw-UDP family uses the spaced `<br />`.
const XML_DECL: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>";
const XHTML_MP_DOCTYPE: &str = "<!DOCTYPE html PUBLIC \"-//WAPFORUM//DTD XHTML Mobile 1.0//EN\" \"http://www.wapforum.org/DTD/xhtml-mobile10.dtd\">";
const XHTML_HTML_OPEN: &str = "<html xmlns=\"http://www.w3.org/1999/xhtml\">";
const TINY_XHTML_PREFIX: &str = "<html xmlns=\"http://www.w3.org/1999/xhtml\"><body>";
const TINY_XHTML_SUFFIX: &str = "</body></html>";
const TINY_XHTML_BR: &str = "<br />"; // rich / raw-UDP family (spaced)

/// A point-in-time view of the cell the status page reflects.
#[derive(Debug, Clone, Default)]
pub struct WapStatusSnapshot {
    pub title: String,
    pub version: String,
    pub state: String,
    pub registered_ms: u32,
    pub group_count: u32,
    pub private_count: u32,
    pub sds_count: u32,
    /// One line per currently-registered radio. When non-empty its length, not
    /// `registered_ms`, is the MS count shown on the page (§4.6).
    pub radio_lines: Vec<String>,
    pub uptime_secs: u64,
    pub last_activity: String,
    pub health: String,
    /// LAN address of the station, blank when it could not be determined.
    pub station_ip: String,
    /// Link the home card to the web proxy's start page.
    pub web_link: bool,
    /// Enabled local services, shown as homepage links. Empty when none are on.
    pub services: Vec<WapService>,
}

/// One enabled local service on the WAP homepage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WapService {
    pub issi: u32,
    /// Short name after the ISSI, e.g. `DGNA`, `Parrot`, `WX`, `U-STATUS`.
    pub label: &'static str,
}

#[derive(Debug, PartialEq, Eq)]
pub enum RenderError {
    /// Title is the one hard precondition; an empty title is never rendered.
    EmptyTitle,
    /// Not even the Tiny page fits `max`; `len` is Tiny's rendered length.
    RenderedTooLarge { len: usize, max: usize },
}

/// Escape-then-truncate on the **escaped** byte length (§4.3).
///
/// For each character the escaped fragment is computed; if appending it would
/// exceed `max` the result is marked truncated and the loop breaks (an entity is
/// never split). After the loop, if the result was truncated and one more byte
/// still fits, a `~` (0x7E) is appended to signal elision.
pub fn escape_xhtml_text_limited(input: &str, max: usize) -> String {
    let mut escaped = String::new();
    let mut truncated = false;
    for ch in input.chars() {
        let fragment: &str = match ch {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' => "&quot;",
            '\'' => "&apos;",
            '\n' | '\r' | '\t' => " ",
            c if (c as u32) < 0x20 => "?",
            _ => {
                // Ordinary character: measure its UTF-8 byte length in place.
                let mut buf = [0u8; 4];
                let s = ch.encode_utf8(&mut buf);
                if escaped.len() + s.len() > max {
                    truncated = true;
                    break;
                }
                escaped.push_str(s);
                continue;
            }
        };
        if escaped.len() + fragment.len() > max {
            truncated = true;
            break;
        }
        escaped.push_str(fragment);
    }
    if truncated && escaped.len() + 1 <= max {
        escaped.push('~');
    }
    escaped
}

// ---- field compactors (§4.6) -------------------------------------------------

/// Two-field, zero-padded uptime, e.g. `93784 -> "1d02h"`.
pub fn compact_uptime(secs: u64) -> String {
    let d = secs / 86_400;
    let h = (secs % 86_400) / 3_600;
    let m = (secs % 3_600) / 60;
    let s = secs % 60;
    if d > 0 {
        format!("{}d{:02}h", d, h)
    } else if h > 0 {
        format!("{}h{:02}m", h, m)
    } else {
        format!("{}m{:02}s", m, s)
    }
}

/// Four-field unpadded uptime, days clamped to 99, e.g. `93784 -> "1d2h3m4s"`.
pub fn compact_tiny_uptime(secs: u64) -> String {
    let d = (secs / 86_400).min(99);
    let h = (secs % 86_400) / 3_600;
    let m = (secs % 3_600) / 60;
    let s = secs % 60;
    format!("{}d{}h{}m{}s", d, h, m, s)
}

/// One-field age for a radio line: `45s`, `4m`, `2h`, `3d`.
pub fn compact_age(secs: u64) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3_600 {
        format!("{}m", secs / 60)
    } else if secs < 86_400 {
        format!("{}h", secs / 3_600)
    } else {
        format!("{}d", secs / 86_400)
    }
}

/// Browser uptime; drops the minute field when zero.
pub fn compact_browser_uptime(secs: u64) -> String {
    let d = secs / 86_400;
    let h = (secs % 86_400) / 3_600;
    let m = (secs % 3_600) / 60;
    if m == 0 {
        format!("{}d{}h", d, h)
    } else {
        format!("{}d{}h{}m", d, h, m)
    }
}

/// Collapse a verbose state string to a three-way tiny token.
pub fn compact_tiny_state(state: &str) -> &'static str {
    if state.contains("CRITICAL") {
        "Err"
    } else if state.contains("DEGRADED") {
        "Warn"
    } else {
        "OK"
    }
}

/// Reduce a dotted version to its numeric core, e.g. `v0.1.69_dev-test -> 0.1.69`.
pub fn compact_version(version: &str) -> String {
    let bytes = version.as_bytes();
    let start = bytes.iter().position(|b| b.is_ascii_digit());
    match start {
        None => version.to_string(),
        Some(i) => {
            let core: String = version[i..]
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            core.trim_end_matches('.').to_string()
        }
    }
}

/// The MS count shown on the page: the radio-line count when any are present,
/// otherwise the plain `registered_ms` figure (§4.6).
pub fn rendered_registered_ms(snap: &WapStatusSnapshot) -> u32 {
    if snap.radio_lines.is_empty() {
        snap.registered_ms
    } else {
        snap.radio_lines.len() as u32
    }
}

// ---- rich raw-UDP ladder (§4.2) ---------------------------------------------

/// Render the rich raw-UDP status page, picking the first ladder mode that fits
/// `max_bytes`: Full -> Compact -> Text -> Tiny.
pub fn render_wml2_status(snap: &WapStatusSnapshot, max_bytes: usize) -> Result<Vec<u8>, RenderError> {
    if snap.title.is_empty() {
        return Err(RenderError::EmptyTitle);
    }

    let full = render_full(snap);
    if full.len() <= max_bytes {
        return Ok(full.into_bytes());
    }
    let compact = render_compact(snap);
    if compact.len() <= max_bytes {
        return Ok(compact.into_bytes());
    }
    let text = render_text(snap);
    if text.len() <= max_bytes {
        return Ok(text.into_bytes());
    }
    let tiny = render_tiny(snap, max_bytes);
    if tiny.len() <= max_bytes {
        return Ok(tiny.into_bytes());
    }
    Err(RenderError::RenderedTooLarge {
        len: tiny.len(),
        max: max_bytes,
    })
}

fn render_full(snap: &WapStatusSnapshot) -> String {
    let title = escape_xhtml_text_limited(&snap.title, CAP_TITLE);
    let state = escape_xhtml_text_limited(&snap.state, CAP_STATE);
    let version = escape_xhtml_text_limited(&snap.version, CAP_VERSION);
    let last = escape_xhtml_text_limited(&snap.last_activity, CAP_LAST);
    let health = escape_xhtml_text_limited(&snap.health, CAP_HEALTH);
    let ms = rendered_registered_ms(snap);

    let mut p = String::new();
    p.push_str(XML_DECL);
    p.push('\n');
    p.push_str(XHTML_MP_DOCTYPE);
    p.push('\n');
    p.push_str(XHTML_HTML_OPEN);
    p.push_str("<head><title>");
    p.push_str(&title);
    p.push_str("</title>");
    p.push_str("<meta http-equiv=\"Cache-Control\" content=\"no-cache\" />");
    p.push_str("<meta http-equiv=\"refresh\" content=\"8;url=/\" />");
    p.push_str("<style>body{font-family:sans-serif;margin:4px}.k{font-weight:bold}.hero{padding:2px}</style>");
    p.push_str("</head><body>");
    p.push_str("<div class=\"hero\"><h1>");
    p.push_str(&title);
    p.push_str("</h1><p class=\"sub\">WAP 2.0 / WML2 live core</p>");
    p.push_str("<p class=\"st\">");
    p.push_str(&state);
    p.push_str("</p><p class=\"cnt\">");
    p.push_str(&format!(
        "<span class=\"k\">MS</span> {} <span class=\"k\">G</span> {} <span class=\"k\">P</span> {} <span class=\"k\">SDS</span> {}",
        ms, snap.group_count, snap.private_count, snap.sds_count
    ));
    p.push_str("</p><p><span class=\"k\">Up</span> ");
    p.push_str(&compact_uptime(snap.uptime_secs));
    p.push_str(" <span class=\"k\">Ver</span> ");
    p.push_str(&version);
    p.push_str("</p><p>Last: ");
    p.push_str(&last);
    p.push_str("</p><p>Health:");
    p.push_str(&health);
    p.push_str("</p></div></body></html>");
    p
}

fn render_compact(snap: &WapStatusSnapshot) -> String {
    let title = escape_xhtml_text_limited(&snap.title, CAP_TITLE);
    let state = escape_xhtml_text_limited(&snap.state, CAP_STATE);
    let version = escape_xhtml_text_limited(&snap.version, CAP_VERSION);
    let last = escape_xhtml_text_limited(&snap.last_activity, CAP_LAST);
    let health = escape_xhtml_text_limited(&snap.health, CAP_HEALTH);
    let ms = rendered_registered_ms(snap);

    let mut p = String::new();
    p.push_str(XML_DECL);
    p.push('\n');
    p.push_str(XHTML_MP_DOCTYPE);
    p.push('\n');
    p.push_str(XHTML_HTML_OPEN);
    p.push_str("<head><title>");
    p.push_str(&title);
    p.push_str("</title>");
    p.push_str("<meta http-equiv=\"refresh\" content=\"10;url=/\" />");
    p.push_str("<style>.k{font-weight:bold}</style>");
    p.push_str("</head><body>");
    p.push_str("<p>");
    p.push_str(&state);
    p.push_str("</p><p>");
    p.push_str(&format!(
        "MS:{} G:{} P:{} SDS:{}",
        ms, snap.group_count, snap.private_count, snap.sds_count
    ));
    p.push_str("</p><p>Up:");
    p.push_str(&compact_uptime(snap.uptime_secs));
    p.push_str(" Ver:");
    p.push_str(&version);
    p.push_str("</p><p>Last:");
    p.push_str(&last);
    p.push_str("</p><p>Health:");
    p.push_str(&health);
    p.push_str("</p></body></html>");
    p
}

fn render_text(snap: &WapStatusSnapshot) -> String {
    let title = escape_xhtml_text_limited(&snap.title, CAP_TITLE);
    let state = escape_xhtml_text_limited(&snap.state, CAP_STATE);
    let version = escape_xhtml_text_limited(&snap.version, CAP_VERSION);
    let last = escape_xhtml_text_limited(&snap.last_activity, CAP_LAST);
    let health = escape_xhtml_text_limited(&snap.health, CAP_HEALTH);
    let ms = rendered_registered_ms(snap);

    let lines = [
        format!("{}: {}", title, state),
        format!("MS {} G {} P {} SDS {}", ms, snap.group_count, snap.private_count, snap.sds_count),
        format!("Up {} Ver {}", compact_uptime(snap.uptime_secs), version),
        format!("Last: {}", last),
        format!("Health:{}", health),
    ];

    let mut p = String::new();
    p.push_str(XHTML_HTML_OPEN);
    p.push_str("<head><title>");
    p.push_str(&title);
    p.push_str("</title>");
    p.push_str("<meta http-equiv=\"refresh\" content=\"10;url=/\" />");
    p.push_str("</head><body>");
    p.push_str(&lines.join(TINY_XHTML_BR));
    p.push_str("</body></html>");
    p
}

fn render_tiny(snap: &WapStatusSnapshot, max_bytes: usize) -> String {
    let title = escape_xhtml_text_limited(&snap.title, CAP_TITLE);
    let last = escape_xhtml_text_limited(&snap.last_activity, CAP_LAST);
    let ms = rendered_registered_ms(snap);

    // Candidate lines in priority order; the first is always kept, the rest are
    // appended only while they fit (counts and the last-activity line are the
    // first to be dropped on a tight budget).
    let base = format!("{}: {}", title, compact_tiny_state(&snap.state));
    let optional = [
        format!("Version: {}", compact_version(&snap.version)),
        format!("Uptime {}", compact_tiny_uptime(snap.uptime_secs)),
        format!("MS {} G {} P {} SDS {}", ms, snap.group_count, snap.private_count, snap.sds_count),
        format!("Last {}", last),
    ];

    let frame = TINY_XHTML_PREFIX.len() + TINY_XHTML_SUFFIX.len();
    let mut body = base;
    for line in &optional {
        let candidate_len = body.len() + TINY_XHTML_BR.len() + line.len();
        if frame + candidate_len <= max_bytes {
            body.push_str(TINY_XHTML_BR);
            body.push_str(line);
        }
    }

    let mut p = String::with_capacity(frame + body.len());
    p.push_str(TINY_XHTML_PREFIX);
    p.push_str(&body);
    p.push_str(TINY_XHTML_SUFFIX);
    p
}

// ---- WSP browser family (§4.5, §7.4) ----------------------------------------

/// Serve a WSP browser GET: one WML home card, or a later `?s=` page when the
/// radio list overflows.
pub fn serve_wsp_path(path: &str, snap: &WapStatusSnapshot, max_bytes: usize) -> (u8, Vec<u8>) {
    let budget = max_bytes.min(WSP_HOME_MAX);
    if let Some(issi) = parse_help_issi(path) {
        if let Some(svc) = snap.services.iter().find(|s| s.issi == issi) {
            return (WSP_CT_WML, render_help(svc, budget).into_bytes());
        }
    }
    let page = parse_sector(path).unwrap_or(0);
    (WSP_CT_WML, render_home(snap, page, budget).into_bytes())
}

fn parse_help_issi(path: &str) -> Option<u32> {
    let q = path.split('?').nth(1)?;
    for pair in q.split('&') {
        if let Some(v) = pair.strip_prefix("h=") {
            return v.parse::<u32>().ok();
        }
    }
    None
}

/// Extract the `s=` sector query parameter, if present.
fn parse_sector(path: &str) -> Option<usize> {
    let q = path.split('?').nth(1)?;
    for pair in q.split('&') {
        if let Some(v) = pair.strip_prefix("s=") {
            return v.parse::<usize>().ok();
        }
    }
    None
}

fn wml_card(title: &str, body: &str) -> String {
    format!("<wml><card title=\"{}\"><p>{}</p></card></wml>", super::wap_html::wml_attr(title), body)
}

fn page_nav(index: usize, count: usize) -> String {
    if count <= 1 {
        return String::new();
    }
    let mut parts = Vec::new();
    if index > 0 {
        parts.push(format!("<a href=\"?s={}\">Prev</a>", index - 1));
    }
    parts.push(format!("{}/{}", index + 1, count));
    if index + 1 < count {
        parts.push(format!("<a href=\"?s={}\">Next</a>", index + 1));
    }
    format!("<br/>{}", parts.join(" "))
}

/// Header lines plus radio lines packed into cards of at most `budget` bytes.
fn render_home(snap: &WapStatusSnapshot, page: usize, budget: usize) -> String {
    let title = escape_xhtml_text_limited(&snap.title, CAP_TITLE);
    let mut header = vec![format!("{} on, up {}", rendered_registered_ms(snap), compact_uptime(snap.uptime_secs))];
    if !snap.station_ip.is_empty() {
        header.push(format!("IP {}", escape_xhtml_text_limited(&snap.station_ip, 40)));
    }
    if !snap.health.is_empty() && snap.health != "OK" {
        header.push(escape_xhtml_text_limited(&snap.health, CAP_HEALTH));
    }
    let radios: Vec<String> = snap.radio_lines.iter().map(|l| escape_xhtml_text_limited(l, 40)).collect();
    let web = if snap.web_link { "<br/><a href=\"/web\">Web</a>" } else { "" };
    let services = service_links(&snap.services);

    let frame = wml_card(&title, "").len();
    let nav_reserve = 64;
    let avail = budget.saturating_sub(frame + web.len() + services.len() + nav_reserve).max(24);
    let header_body = header.join("<br/>");

    let mut groups: Vec<Vec<String>> = Vec::new();
    let mut cur: Vec<String> = Vec::new();
    let mut len = header_body.len();
    for radio in radios {
        let add = 5 + radio.len();
        if !cur.is_empty() && len + add > avail {
            groups.push(std::mem::take(&mut cur));
            len = header_body.len();
        }
        len += add;
        cur.push(radio);
    }
    groups.push(cur);

    let count = groups.len();
    let index = page.min(count - 1);
    groups
        .into_iter()
        .enumerate()
        .map(|(n, radios)| {
            let mut body = header_body.clone();
            for radio in radios {
                body.push_str("<br/>");
                body.push_str(&radio);
            }
            body.push_str(&services);
            body.push_str(web);
            body.push_str(&page_nav(n, count));
            wml_card(&title, &body)
        })
        .nth(index)
        .unwrap_or_else(|| wml_card(&title, &header_body))
}

fn service_links(services: &[WapService]) -> String {
    let mut out = String::new();
    for svc in services {
        out.push_str("<br/><a href=\"?h=");
        out.push_str(&svc.issi.to_string());
        out.push_str("\">");
        out.push_str(&svc.issi.to_string());
        out.push(' ');
        out.push_str(svc.label);
        out.push_str("</a>");
    }
    out
}

fn render_help(svc: &WapService, budget: usize) -> String {
    let title = format!("{} {}", svc.issi, svc.label);
    let mut lines = match svc.label {
        "DGNA" => vec![
            format!("SDS to {}", svc.issi),
            "GA 91 assign me".to_string(),
            "GA 91 1001 assign 1001".to_string(),
            "GA 91 A assign all".to_string(),
            "GU 91 A unassign all".to_string(),
            "G? my groups".to_string(),
        ],
        "Parrot" => vec![
            format!("Call {}", svc.issi),
            "Hear your audio back".to_string(),
        ],
        "WX" => vec![
            format!("SDS to {}", svc.issi),
            "METAR ICAO".to_string(),
            "TAF ICAO".to_string(),
            "WX place".to_string(),
            "APRSWX call".to_string(),
        ],
        "U-STATUS" => vec![
            format!("U-STATUS to {}", svc.issi),
            "Station commands".to_string(),
        ],
        _ => vec![format!("ISSI {}", svc.issi)],
    };
    lines.push("<a href=\"/\">Back</a>".to_string());
    let mut body = lines.join("<br/>");
    let mut page = wml_card(&title, &body);
    while page.len() > budget && lines.len() > 2 {
        lines.remove(lines.len() - 2);
        body = lines.join("<br/>");
        page = wml_card(&title, &body);
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> WapStatusSnapshot {
        WapStatusSnapshot {
            title: "Nexus-BS".to_string(),
            version: "v0.1.69_dev-test".to_string(),
            state: "ON AIR".to_string(),
            registered_ms: 3,
            group_count: 0,
            private_count: 0,
            sds_count: 0,
            radio_lines: vec!["MS 2260082 -38dB G1 SA".to_string(), "MS 2260618 -41dB G1".to_string()],
            uptime_secs: 93_784,
            last_activity: "SDS 2260082>2260618".to_string(),
            health: "OK".to_string(),
            station_ip: "192.168.1.58".to_string(),
            web_link: false,
            services: Vec::new(),
        }
    }

    // ---- §4.3 escape-then-truncate vectors ----

    #[test]
    fn escape_vectors() {
        assert_eq!(escape_xhtml_text_limited("&&&&", 10), "&amp;&amp;");
        assert_eq!(escape_xhtml_text_limited("&&&&", 11), "&amp;&amp;~");
        assert_eq!(escape_xhtml_text_limited("<tag>", 8), "&lt;tag~");
        assert_eq!(escape_xhtml_text_limited("abc", 0), "");
    }

    #[test]
    fn escape_never_splits_entity() {
        // 12 bytes allows two full &amp; (10) but not a third; truncated, +~ fits.
        assert_eq!(escape_xhtml_text_limited("&&&", 12), "&amp;&amp;~");
    }

    #[test]
    fn escape_control_and_whitespace() {
        assert_eq!(escape_xhtml_text_limited("a\tb\nc", 16), "a b c");
        assert_eq!(escape_xhtml_text_limited("x\u{0001}y", 16), "x?y");
        assert_eq!(escape_xhtml_text_limited("he said \"hi\"", 64), "he said &quot;hi&quot;");
        assert_eq!(escape_xhtml_text_limited("it's", 64), "it&apos;s");
    }

    // ---- compactors ----

    #[test]
    fn uptime_formatters() {
        assert_eq!(compact_uptime(93_784), "1d02h");
        assert_eq!(compact_tiny_uptime(93_784), "1d2h3m4s");
    }

    #[test]
    fn tiny_uptime_clamps_days() {
        assert_eq!(compact_tiny_uptime(200 * 86_400 + 5), "99d0h0m5s");
    }

    #[test]
    fn state_and_version_compactors() {
        assert_eq!(compact_tiny_state("ON AIR"), "OK");
        assert_eq!(compact_tiny_state("CELL CRITICAL"), "Err");
        assert_eq!(compact_tiny_state("DEGRADED link"), "Warn");
        assert_eq!(compact_version("v0.1.69_dev-test"), "0.1.69");
        assert_eq!(compact_version("1.2.3"), "1.2.3");
    }

    #[test]
    fn rendered_ms_prefers_radio_lines() {
        let snap = sample();
        assert_eq!(rendered_registered_ms(&snap), 2); // 2 radio lines, not registered_ms=3
        let mut no_radios = snap.clone();
        no_radios.radio_lines.clear();
        assert_eq!(rendered_registered_ms(&no_radios), 3);
    }

    // ---- §7.5 rich page vectors ----

    #[test]
    fn full_page_contains_required_fragments() {
        let page = render_wml2_status(&sample(), 2048).unwrap();
        let s = String::from_utf8(page).unwrap();
        assert!(s.contains("<span class=\"k\">MS</span> 2"), "MS count quirk");
        assert!(s.contains("Up</span> 1d02h"), "compact uptime");
        assert!(s.contains("Ver</span> v0.1.69_dev-test"), "version uncompacted");
        assert!(s.contains("Last: SDS 2260082&gt;2260618"), "escaped last activity");
        assert!(s.contains("Health:OK"), "health no-space");
        assert!(s.starts_with(XML_DECL), "full page leads with the xml decl");
        assert!(s.contains(XHTML_MP_DOCTYPE), "full page carries the XHTML-MP doctype");
        assert!(!s.ends_with('\n'), "no trailing newline");
    }

    #[test]
    fn tiny_page_vectors() {
        let page = render_wml2_status(&sample(), 128).unwrap();
        let s = String::from_utf8(page).unwrap();
        assert!(s.len() <= 128);
        assert!(s.contains("Nexus-BS: OK"));
        assert!(s.contains("Version: 0.1.69"));
        assert!(s.contains("Uptime 1d2h3m4s"));
        assert_eq!(s.matches("<br />").count(), 2, "exactly two spaced <br />");
        assert!(s.starts_with(TINY_XHTML_PREFIX));
        assert!(s.ends_with(TINY_XHTML_SUFFIX));
    }

    #[test]
    fn empty_title_is_rejected() {
        let mut snap = sample();
        snap.title.clear();
        assert_eq!(render_wml2_status(&snap, 2048), Err(RenderError::EmptyTitle));
    }

    #[test]
    fn too_small_reports_tiny_length() {
        let snap = sample();
        match render_wml2_status(&snap, 10) {
            Err(RenderError::RenderedTooLarge { len, max }) => {
                assert_eq!(max, 10);
                assert!(len > 10);
            }
            other => panic!("expected RenderedTooLarge, got {:?}", other),
        }
    }

    #[test]
    fn ladder_descends_with_budget() {
        let snap = sample();
        // A generous budget keeps the Full page (leads with the xml decl).
        let big = String::from_utf8(render_wml2_status(&snap, 2048).unwrap()).unwrap();
        assert!(big.starts_with(XML_DECL));
        // The tightest budget that still renders drops to the Tiny family.
        let tiny = String::from_utf8(render_wml2_status(&snap, 128).unwrap()).unwrap();
        assert!(tiny.starts_with(TINY_XHTML_PREFIX));
    }

    // ---- WSP home card ----

    #[test]
    fn home_card_lists_radios_uptime_and_station_ip() {
        let (ct, body) = serve_wsp_path("/", &sample(), 541);
        assert_eq!(ct, WSP_CT_WML);
        let s = String::from_utf8(body).unwrap();
        assert!(s.len() <= WSP_HOME_MAX, "home card is {} bytes", s.len());
        assert!(s.starts_with("<wml><card title=\"Nexus-BS\"><p>"));
        assert!(s.contains("2 on, up 1d02h"));
        assert!(s.contains("IP 192.168.1.58"));
        assert!(s.contains("MS 2260082 -38dB G1 SA"));
        assert!(!s.contains("OK"), "a healthy station does not spend a line on OK");
        assert!(!s.contains("href=\"/web\""));
    }

    #[test]
    fn home_card_shows_web_link_and_a_bad_health() {
        let mut snap = sample();
        snap.web_link = true;
        snap.health = "DEGRADED".into();
        snap.station_ip.clear();
        let s = String::from_utf8(serve_wsp_path("/", &snap, 541).1).unwrap();
        assert!(s.contains("DEGRADED"));
        assert!(s.contains("<a href=\"/web\">Web</a>"));
        assert!(!s.contains("IP "), "no address line when the station IP is unknown");
    }

    #[test]
    fn home_card_pages_overflow_radios_and_clamps() {
        let mut snap = sample();
        snap.radio_lines = (0..30).map(|n| format!("2200{n:03} -80 1m")).collect();
        let budget = 220;
        let first = String::from_utf8(serve_wsp_path("/", &snap, budget).1).unwrap();
        let next = String::from_utf8(serve_wsp_path("/?s=1", &snap, budget).1).unwrap();
        let last = String::from_utf8(serve_wsp_path("/?s=99", &snap, budget).1).unwrap();
        assert!(first.len() <= budget && next.len() <= budget && last.len() <= budget);
        assert!(first.contains("IP 192.168.1.58") && next.contains("IP 192.168.1.58"));
        assert!(first.contains("Next") && next.contains("Prev"));
        assert!(last.contains("Prev") && !last.contains("Next"));
        assert_ne!(first, next);
    }

    #[test]
    fn home_card_links_enabled_services() {
        let mut snap = sample();
        snap.services = vec![
            WapService { issi: 9996, label: "DGNA" },
            WapService { issi: 9998, label: "WX" },
        ];
        let s = String::from_utf8(serve_wsp_path("/", &snap, 541).1).unwrap();
        assert!(s.len() <= WSP_HOME_MAX, "home card is {} bytes", s.len());
        assert!(s.contains("2 on, up 1d02h"));
        assert!(s.contains("<a href=\"?h=9996\">9996 DGNA</a>"));
        assert!(s.contains("<a href=\"?h=9998\">9998 WX</a>"));
        assert!(!s.contains("9997 Parrot"));
    }

    #[test]
    fn dgna_help_card_lists_assign_examples_and_back() {
        let mut snap = sample();
        snap.services = vec![WapService { issi: 9996, label: "DGNA" }];
        let s = String::from_utf8(serve_wsp_path("/?h=9996", &snap, 541).1).unwrap();
        assert!(s.len() <= WSP_HOME_MAX, "help card is {} bytes", s.len());
        assert!(s.contains("SDS to 9996"));
        assert!(s.contains("GA 91 assign me"));
        assert!(s.contains("GA 91 1001 assign 1001"));
        assert!(s.contains("GA 91 A assign all"));
        assert!(s.contains("GU 91 A unassign all"));
        assert!(s.contains("G? my groups"));
        assert!(s.contains("<a href=\"/\">Back</a>"));
    }
}
