//! SDS text commands for DGNA: `GA`, `GU` and `G?` sent to the control ISSI.

/// One parsed DGNA SDS command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DgnaSdsCommand {
    Assign { gssi: u32, targets: DgnaSdsTargets },
    Unassign { gssi: u32, targets: DgnaSdsTargets },
    Query { issi: Option<u32> },
}

/// Who a `GA` / `GU` applies to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DgnaSdsTargets {
    /// The radio that sent the SDS.
    Sender,
    /// Every radio registered on this cell.
    All,
    /// The listed ISSIs, in the order given, duplicates removed.
    Issis(Vec<u32>),
}

pub const USAGE: &str = "GA 91 | GA 91 1001 | GA 91 A | GU 91 | GU 91 A | G?";

/// Parse a DGNA SDS. Case-insensitive. `A` and `ALL` both mean every radio on the cell.
pub fn parse_dgna_sds(text: &str) -> Result<DgnaSdsCommand, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(USAGE.to_string());
    }
    let mut parts = trimmed.split_whitespace();
    let verb = parts.next().unwrap_or("").to_ascii_uppercase();
    let rest: Vec<&str> = parts.collect();

    match verb.as_str() {
        "G?" if rest.is_empty() => Ok(DgnaSdsCommand::Query { issi: None }),
        "G?" => {
            if rest.len() != 1 {
                return Err(USAGE.to_string());
            }
            Ok(DgnaSdsCommand::Query {
                issi: Some(parse_ssi(rest[0])?),
            })
        }
        "GA" | "GU" => {
            if rest.is_empty() {
                return Err(USAGE.to_string());
            }
            let gssi = parse_ssi(rest[0])?;
            let targets = parse_targets(&rest[1..])?;
            if verb == "GA" {
                Ok(DgnaSdsCommand::Assign { gssi, targets })
            } else {
                Ok(DgnaSdsCommand::Unassign { gssi, targets })
            }
        }
        _ => Err(USAGE.to_string()),
    }
}

fn parse_targets(parts: &[&str]) -> Result<DgnaSdsTargets, String> {
    if parts.is_empty() {
        return Ok(DgnaSdsTargets::Sender);
    }
    if parts.len() == 1 && (parts[0].eq_ignore_ascii_case("A") || parts[0].eq_ignore_ascii_case("ALL")) {
        return Ok(DgnaSdsTargets::All);
    }
    let mut issis = Vec::new();
    for part in parts {
        if part.eq_ignore_ascii_case("A") || part.eq_ignore_ascii_case("ALL") {
            return Err(USAGE.to_string());
        }
        let issi = parse_ssi(part)?;
        if !issis.contains(&issi) {
            issis.push(issi);
        }
    }
    Ok(DgnaSdsTargets::Issis(issis))
}

fn parse_ssi(text: &str) -> Result<u32, String> {
    let n: u32 = text.parse().map_err(|_| USAGE.to_string())?;
    if n == 0 || n > 16_777_215 {
        return Err(USAGE.to_string());
    }
    Ok(n)
}

/// True when the command needs the operator allowlist.
pub fn needs_operator(cmd: &DgnaSdsCommand, sender: u32) -> bool {
    match cmd {
        DgnaSdsCommand::Query { issi: None } => false,
        DgnaSdsCommand::Query { issi: Some(issi) } => *issi != sender,
        DgnaSdsCommand::Assign { targets, .. } | DgnaSdsCommand::Unassign { targets, .. } => match targets {
            DgnaSdsTargets::Sender => false,
            DgnaSdsTargets::All => true,
            DgnaSdsTargets::Issis(issis) => issis.iter().any(|issi| *issi != sender) || issis.len() > 1,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_short_and_all_forms() {
        assert_eq!(
            parse_dgna_sds("ga 91").unwrap(),
            DgnaSdsCommand::Assign {
                gssi: 91,
                targets: DgnaSdsTargets::Sender
            }
        );
        assert_eq!(
            parse_dgna_sds("GA 91 1001").unwrap(),
            DgnaSdsCommand::Assign {
                gssi: 91,
                targets: DgnaSdsTargets::Issis(vec![1001])
            }
        );
        assert_eq!(
            parse_dgna_sds("GA 91 a").unwrap(),
            DgnaSdsCommand::Assign {
                gssi: 91,
                targets: DgnaSdsTargets::All
            }
        );
        assert_eq!(
            parse_dgna_sds("GU 91 ALL").unwrap(),
            DgnaSdsCommand::Unassign {
                gssi: 91,
                targets: DgnaSdsTargets::All
            }
        );
        assert_eq!(parse_dgna_sds("G?").unwrap(), DgnaSdsCommand::Query { issi: None });
        assert_eq!(
            parse_dgna_sds("g? 1001").unwrap(),
            DgnaSdsCommand::Query { issi: Some(1001) }
        );
    }

    #[test]
    fn rejects_unknown_and_mixed_all() {
        assert!(parse_dgna_sds("DGNA 91").is_err());
        assert!(parse_dgna_sds("GA").is_err());
        assert!(parse_dgna_sds("GA 91 A 1001").is_err());
        assert!(parse_dgna_sds("G").is_err());
    }

    #[test]
    fn operator_needed_only_for_other_radios() {
        let self_assign = parse_dgna_sds("GA 91").unwrap();
        assert!(!needs_operator(&self_assign, 1001));
        let self_listed = parse_dgna_sds("GA 91 1001").unwrap();
        assert!(!needs_operator(&self_listed, 1001));
        let other = parse_dgna_sds("GA 91 1002").unwrap();
        assert!(needs_operator(&other, 1001));
        let all = parse_dgna_sds("GA 91 A").unwrap();
        assert!(needs_operator(&all, 1001));
        let query_other = parse_dgna_sds("G? 1002").unwrap();
        assert!(needs_operator(&query_other, 1001));
    }
}
