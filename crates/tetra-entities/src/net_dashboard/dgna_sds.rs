//! Dashboard-editable SDS DGNA control (`[dgna_sds]`).

use tetra_config::bluestation::{dgna_sds_issi_conflict, CfgDgnaSds, DgnaSdsRuntimeOverride};

pub fn from_cfg(cfg: &CfgDgnaSds) -> DgnaSdsRuntimeOverride {
    DgnaSdsRuntimeOverride {
        enabled: cfg.enabled,
        service_issi: cfg.service_issi,
        operator_issis: cfg.operator_issis.clone(),
    }
}

pub fn parse_body(body: &str) -> Result<DgnaSdsRuntimeOverride, String> {
    let v: serde_json::Value = serde_json::from_str(body.trim()).map_err(|e| format!("invalid JSON: {e}"))?;
    let enabled = v.get("enabled").and_then(|x| x.as_bool()).unwrap_or(false);
    let service_issi = v
        .get("service_issi")
        .and_then(|x| x.as_u64())
        .unwrap_or(9996);
    if service_issi == 0 || service_issi > 16_777_215 {
        return Err(format!("service_issi {service_issi} out of range (1..=16777215)"));
    }
    let mut operator_issis = Vec::new();
    if let Some(arr) = v.get("operator_issis").and_then(|x| x.as_array()) {
        for item in arr {
            let n = item
                .as_u64()
                .ok_or_else(|| format!("invalid operator ISSI: {item}"))?;
            if n == 0 || n > 16_777_215 {
                return Err(format!("ISSI {n} out of range (1..=16777215)"));
            }
            operator_issis.push(n as u32);
        }
    }
    operator_issis.sort_unstable();
    operator_issis.dedup();
    Ok(DgnaSdsRuntimeOverride {
        enabled,
        service_issi: service_issi as u32,
        operator_issis,
    })
}

pub fn validate_issi(ov: &DgnaSdsRuntimeOverride, loopback_issi: u32, wx_issi: u32) -> Result<(), String> {
    if let Some(err) = dgna_sds_issi_conflict(ov.service_issi, loopback_issi, wx_issi) {
        return Err(err);
    }
    Ok(())
}

pub fn override_to_json(ov: &DgnaSdsRuntimeOverride) -> String {
    let issis: Vec<String> = ov.operator_issis.iter().map(|n| n.to_string()).collect();
    format!(
        "{{\"enabled\":{},\"service_issi\":{},\"operator_issis\":[{}]}}",
        ov.enabled,
        ov.service_issi,
        issis.join(",")
    )
}

pub fn write_to_toml(config_path: &str, ov: &DgnaSdsRuntimeOverride) -> std::io::Result<()> {
    let original = std::fs::read_to_string(config_path)?;
    let issis = ov
        .operator_issis
        .iter()
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let section = format!(
        "[dgna_sds]\nenabled = {}\nservice_issi = {}\noperator_issis = [{}]",
        ov.enabled, ov.service_issi, issis
    );

    let lines: Vec<&str> = original.lines().collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 6);
    let mut i = 0;
    let mut replaced = false;

    while i < lines.len() {
        let trimmed = lines[i].trim_start();
        if trimmed.starts_with("[dgna_sds]") {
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
            continue;
        }
        out.push(lines[i].to_string());
        i += 1;
    }
    if !replaced {
        if !out.is_empty() && !out.last().unwrap().is_empty() {
            out.push(String::new());
        }
        out.push(section);
    }
    let mut text = out.join("\n");
    if original.ends_with('\n') {
        text.push('\n');
    }
    std::fs::write(config_path, text)
}
