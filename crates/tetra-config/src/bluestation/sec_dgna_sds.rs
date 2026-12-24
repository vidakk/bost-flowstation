use serde::Deserialize;

/// SDS group control: a radio sends `GA` / `GU` / `G?` to `service_issi`.
///
/// Off until `[dgna_sds] enabled = true`. Default ISSI is 9996, next to the
/// parrot (9997), weather (9998) and U-STATUS (9999) identities.
#[derive(Debug, Clone)]
pub struct CfgDgnaSds {
    pub enabled: bool,
    pub service_issi: u32,
    /// Radios that may regroup or query another ISSI, or every radio on the cell.
    pub operator_issis: Vec<u32>,
}

impl Default for CfgDgnaSds {
    fn default() -> Self {
        Self {
            enabled: false,
            service_issi: default_service_issi(),
            operator_issis: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct CfgDgnaSdsDto {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_service_issi")]
    pub service_issi: u32,
    #[serde(default)]
    pub operator_issis: Vec<u32>,
    #[serde(flatten)]
    pub extra: std::collections::HashMap<String, toml::Value>,
}

impl Default for CfgDgnaSdsDto {
    fn default() -> Self {
        Self {
            enabled: false,
            service_issi: default_service_issi(),
            operator_issis: Vec::new(),
            extra: std::collections::HashMap::new(),
        }
    }
}

fn default_service_issi() -> u32 {
    9996
}

/// BS control identity. Text SDS group control must not steal it.
pub const BS_CONTROL_ISSI: u32 = 9999;

pub fn apply_dgna_sds(dto: CfgDgnaSdsDto) -> Result<CfgDgnaSds, String> {
    if !dto.extra.is_empty() {
        let mut keys: Vec<&str> = dto.extra.keys().map(|s| s.as_str()).collect();
        keys.sort_unstable();
        return Err(format!("Unrecognized fields in dgna_sds: {:?}", keys));
    }
    if dto.service_issi == 0 || dto.service_issi > 16_777_215 {
        return Err(format!(
            "[dgna_sds] service_issi {} is outside 1..=16777215",
            dto.service_issi
        ));
    }
    let mut operator_issis = Vec::new();
    for issi in dto.operator_issis {
        if issi == 0 || issi > 16_777_215 {
            return Err(format!("[dgna_sds] operator ISSI {issi} is outside 1..=16777215"));
        }
        if !operator_issis.contains(&issi) {
            operator_issis.push(issi);
        }
    }
    operator_issis.sort_unstable();
    Ok(CfgDgnaSds {
        enabled: dto.enabled,
        service_issi: dto.service_issi,
        operator_issis,
    })
}

/// First-pass collision check for the DGNA SDS ISSI against the other local
/// service identities. A full uniqueness rule across every dashboard save is
/// deferred.
pub fn dgna_sds_issi_conflict(service_issi: u32, loopback_issi: u32, wx_issi: u32) -> Option<String> {
    if service_issi == BS_CONTROL_ISSI {
        return Some("[dgna_sds] service_issi must not be 9999 (BS control)".into());
    }
    if service_issi == loopback_issi {
        return Some(format!(
            "[dgna_sds] service_issi {service_issi} is the loopback ISSI"
        ));
    }
    if service_issi == wx_issi {
        return Some(format!(
            "[dgna_sds] service_issi {service_issi} is the WX service ISSI"
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_off_on_9996() {
        let cfg = CfgDgnaSds::default();
        assert!(!cfg.enabled);
        assert_eq!(cfg.service_issi, 9996);
        assert!(cfg.operator_issis.is_empty());
    }

    #[test]
    fn refuses_bs_control_loopback_and_weather() {
        assert!(dgna_sds_issi_conflict(9999, 9997, 9998).unwrap().contains("9999"));
        assert!(dgna_sds_issi_conflict(9997, 9997, 9998).unwrap().contains("loopback"));
        assert!(dgna_sds_issi_conflict(9998, 9997, 9998).unwrap().contains("WX"));
        assert!(dgna_sds_issi_conflict(9996, 9997, 9998).is_none());
    }
}
