//! Config-page and Asterisk-page editors for the loopback ISSI, the WAP address pool and the
//! Asterisk bridge. Each save edits only its own keys, so comments and the rest of the file stay.

use serde::Deserialize;
use serde_json::{Value, json};
use tetra_config::bluestation::{SharedConfig, parsing};
use toml_edit::{Array, DocumentMut, Item, Table, value};

fn saved_config(path: &str, shared: &Option<SharedConfig>) -> Option<tetra_config::bluestation::StackConfig> {
    std::fs::read_to_string(path).ok().and_then(|t| parsing::from_toml_str(&t).ok()).or_else(|| shared.as_ref().map(|c| (*c.config()).clone()))
}

pub fn loopback_json(path: &str, shared: &Option<SharedConfig>) -> Value {
    match saved_config(path, shared) {
        Some(cfg) => json!({
            "enabled": cfg.loopback.enabled,
            "issi": cfg.loopback.issi,
            "max_secs": cfg.loopback.max_secs,
        }),
        None => json!({ "enabled": false, "issi": 9997, "max_secs": 15 }),
    }
}

pub fn wap_json(path: &str, shared: &Option<SharedConfig>) -> Value {
    match saved_config(path, shared).and_then(|c| c.cell.wap_ip) {
        Some(w) => json!({
            "enabled": w.enabled,
            "address": fmt_ipv4(w.address),
            "pool_start": fmt_ipv4(w.pool_start),
            "pool_size": w.pool_size,
        }),
        None => json!({
            "enabled": false,
            "address": "10.0.0.1",
            "pool_start": "10.0.0.16",
            "pool_size": 16,
        }),
    }
}

pub fn asterisk_saved(path: &str, shared: &Option<SharedConfig>) -> Value {
    let Some(cfg) = saved_config(path, shared) else {
        return json!({ "present": false });
    };
    let a = cfg.asterisk;
    json!({
        "present": true,
        "enabled": a.enabled,
        "remote_host": a.remote_host,
        "remote_port": a.remote_port,
        "local_user": a.local_user,
        "outbound_prefix": a.outbound_prefix,
        "strip_outbound_prefix": a.strip_outbound_prefix,
        "service_numbers": a.service_numbers.join(", "),
        "password_set": !a.password.val.is_empty(),
    })
}

#[derive(Deserialize)]
struct LoopIn {
    enabled: bool,
    issi: u32,
    max_secs: u16,
}

#[derive(Deserialize)]
struct WapIn {
    enabled: bool,
    address: String,
    pool_start: String,
    pool_size: u8,
}

#[derive(Deserialize)]
struct AstIn {
    enabled: bool,
    remote_host: String,
    remote_port: u16,
    local_user: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    outbound_prefix: String,
    #[serde(default)]
    strip_outbound_prefix: bool,
    #[serde(default)]
    service_numbers: String,
}

pub fn save_loopback(path: &str, body: &str) -> Result<(), String> {
    let req: LoopIn = serde_json::from_str(body).map_err(|e| format!("bad request: {e}"))?;
    if req.issi == 0 || req.issi > 16_777_215 || req.issi == 9999 {
        return Err("ISSI must be 1 to 16777215 and not 9999".into());
    }
    if !(1..=30).contains(&req.max_secs) {
        return Err("seconds must be 1 to 30".into());
    }
    edit(path, |doc| {
        let t = ensure_table(doc, "loopback")?;
        t["enabled"] = value(req.enabled);
        t["issi"] = value(req.issi as i64);
        t["max_secs"] = value(req.max_secs as i64);
        Ok(())
    })
}

pub fn save_wap(path: &str, body: &str) -> Result<(), String> {
    let req: WapIn = serde_json::from_str(body).map_err(|e| format!("bad request: {e}"))?;
    if parse_ipv4(&req.address).is_none() || parse_ipv4(&req.pool_start).is_none() {
        return Err("address and pool start must be IPv4".into());
    }
    if !(1..=64).contains(&req.pool_size) {
        return Err("pool size must be 1 to 64".into());
    }
    edit(path, |doc| {
        let t = ensure_nested(doc, "cell_info", "wap_ip")?;
        t["enabled"] = value(req.enabled);
        t["address"] = value(req.address.trim());
        t["pool_start"] = value(req.pool_start.trim());
        t["pool_size"] = value(req.pool_size as i64);
        Ok(())
    })
}

pub fn save_asterisk(path: &str, body: &str) -> Result<(), String> {
    let req: AstIn = serde_json::from_str(body).map_err(|e| format!("bad request: {e}"))?;
    if req.enabled {
        if req.remote_host.trim().is_empty() || req.local_user.trim().is_empty() {
            return Err("host and SIP user are required when the bridge is on".into());
        }
        if req.remote_port == 0 {
            return Err("SIP port must be 1 to 65535".into());
        }
    }
    let numbers: Vec<String> = req.service_numbers.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    edit(path, |doc| {
        let t = ensure_table(doc, "asterisk")?;
        t["enabled"] = value(req.enabled);
        t["remote_host"] = value(req.remote_host.trim());
        t["remote_port"] = value(req.remote_port as i64);
        t["local_user"] = value(req.local_user.trim());
        t["outbound_prefix"] = value(req.outbound_prefix.trim());
        t["strip_outbound_prefix"] = value(req.strip_outbound_prefix);
        let mut arr = Array::new();
        for n in &numbers {
            arr.push(n.as_str());
        }
        t["service_numbers"] = value(arr);
        if !req.password.is_empty() {
            t["password"] = value(req.password.trim());
        }
        Ok(())
    })
}

fn edit(path: &str, mutate: impl FnOnce(&mut DocumentMut) -> Result<(), String>) -> Result<(), String> {
    let original = std::fs::read_to_string(path).map_err(|e| format!("cannot read config: {e}"))?;
    let mut doc: DocumentMut = original.parse().map_err(|e| format!("config does not parse: {e}"))?;
    mutate(&mut doc)?;
    let text = doc.to_string();
    let cfg = parsing::from_toml_str(&text).map_err(|e| format!("config does not parse: {e}"))?;
    cfg.validate().map_err(|e| format!("config is invalid: {e}"))?;
    let backup = format!("{path}.features.bak");
    let _ = std::fs::copy(path, &backup);
    std::fs::write(path, text).map_err(|e| format!("cannot write config: {e}"))
}

fn ensure_table<'a>(doc: &'a mut DocumentMut, key: &str) -> Result<&'a mut Table, String> {
    if !doc.get(key).is_some_and(|i| i.is_table()) {
        doc[key] = Item::Table(Table::new());
    }
    doc[key].as_table_mut().ok_or_else(|| format!("[{key}] is not a table"))
}

fn ensure_nested<'a>(doc: &'a mut DocumentMut, parent: &str, child: &str) -> Result<&'a mut Table, String> {
    let parent_table = ensure_table(doc, parent)?;
    if !parent_table.get(child).is_some_and(|i| i.is_table()) {
        parent_table[child] = Item::Table(Table::new());
    }
    parent_table[child].as_table_mut().ok_or_else(|| format!("[{parent}.{child}] is not a table"))
}

fn parse_ipv4(s: &str) -> Option<[u8; 4]> {
    let parts: Vec<&str> = s.trim().split('.').collect();
    if parts.len() != 4 {
        return None;
    }
    let mut out = [0u8; 4];
    for (i, part) in parts.iter().enumerate() {
        out[i] = part.parse().ok()?;
    }
    Some(out)
}

fn fmt_ipv4(o: [u8; 4]) -> String {
    format!("{}.{}.{}.{}", o[0], o[1], o[2], o[3])
}
