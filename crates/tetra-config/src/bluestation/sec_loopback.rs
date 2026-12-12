use serde::Deserialize;

/// A simplex private call to this ISSI is answered on the station, recorded, and played back
/// on the same channel. It never leaves the station.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CfgLoopback {
    pub enabled: bool,
    /// Called ISSI that arms the recorder. 1..=16777215, and not the BS control identity 9999.
    pub issi: u32,
    /// Longest over that is kept, in seconds. A longer press is cut; the start is what comes back.
    pub max_secs: u16,
}

impl Default for CfgLoopback {
    fn default() -> Self {
        Self { enabled: false, issi: 9997, max_secs: 15 }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct CfgLoopbackDto {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_issi")]
    pub issi: u32,
    #[serde(default = "default_max_secs")]
    pub max_secs: u16,
}

impl Default for CfgLoopbackDto {
    fn default() -> Self {
        Self { enabled: false, issi: default_issi(), max_secs: default_max_secs() }
    }
}

fn default_issi() -> u32 {
    9997
}

fn default_max_secs() -> u16 {
    15
}

/// BS control identity. A loopback ISSI must not steal it.
const BS_CONTROL_ISSI: u32 = 9999;

pub fn apply_loopback(dto: CfgLoopbackDto) -> Result<CfgLoopback, String> {
    if dto.issi == 0 || dto.issi > 16_777_215 {
        return Err(format!("[loopback] issi {} is outside 1..=16777215", dto.issi));
    }
    if dto.issi == BS_CONTROL_ISSI {
        return Err("[loopback] issi must not be 9999 (BS control)".into());
    }
    let max_secs = dto.max_secs.clamp(1, 30);
    Ok(CfgLoopback { enabled: dto.enabled, issi: dto.issi, max_secs })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_the_bs_control_identity() {
        let err = apply_loopback(CfgLoopbackDto { enabled: true, issi: 9999, max_secs: 15 }).unwrap_err();
        assert!(err.contains("9999"), "{err}");
    }

    #[test]
    fn clamps_the_recording_length() {
        let cfg = apply_loopback(CfgLoopbackDto { enabled: true, issi: 9997, max_secs: 90 }).unwrap();
        assert_eq!(cfg.max_secs, 30);
        let cfg = apply_loopback(CfgLoopbackDto { enabled: true, issi: 9997, max_secs: 0 }).unwrap();
        assert_eq!(cfg.max_secs, 1);
    }
}
