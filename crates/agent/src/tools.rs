//! Agent tools. Tools do the arithmetic so the model never has to, and look up game facts so it
//! doesn't guess them.

use poe_sources::wiki::{Lookup, WikiClient};
use serde::Serialize;
use strands::{ToolError, tool, tools};

/// Elemental resistance penalty in PoE 2 endgame, in percentage points.
pub const ENDGAME_RESISTANCE_PENALTY: i32 = 60;
/// Default maximum elemental resistance.
pub const DEFAULT_MAX_RESISTANCE: i32 = 75;
/// Hard ceiling on maximum resistance.
const RESISTANCE_HARD_CAP: i32 = 90;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ResistanceStatus {
    /// Resistance after the endgame penalty, before the maximum is applied.
    pub after_penalty: i32,
    /// Resistance that applies in game: `after_penalty` limited to `max_resistance`.
    pub effective: i32,
    pub max_resistance: i32,
    pub capped: bool,
    /// Points needed to reach the cap; 0 when capped.
    pub shortfall: i32,
    /// Points above the cap; 0 when not capped.
    pub overcap: i32,
}

/// Computes resistance status after the PoE 2 endgame penalty.
pub fn resistance_status(total: i32, max_resistance: i32) -> ResistanceStatus {
    let after_penalty = total - ENDGAME_RESISTANCE_PENALTY;
    ResistanceStatus {
        after_penalty,
        effective: after_penalty.min(max_resistance),
        max_resistance,
        capped: after_penalty >= max_resistance,
        shortfall: (max_resistance - after_penalty).max(0),
        overcap: (after_penalty - max_resistance).max(0),
    }
}

/// Works out a Path of Exile 2 elemental resistance after the endgame -60% penalty: the value
/// that applies, whether it is capped, and how many points are missing or over the cap. Use it
/// whenever resistance numbers come up instead of doing the arithmetic yourself.
#[tool]
pub async fn check_resistance(
    /// Total resistance from gear, passives and other sources, before the endgame penalty.
    total: i32,
    /// Maximum resistance for this element. Defaults to 75.
    max_resistance: Option<i32>,
) -> Result<ResistanceStatus, ToolError> {
    let max_resistance = max_resistance.unwrap_or(DEFAULT_MAX_RESISTANCE);
    if !(0..=RESISTANCE_HARD_CAP).contains(&max_resistance) {
        return Err(ToolError::msg(format!(
            "max_resistance must be between 0 and {RESISTANCE_HARD_CAP}, got {max_resistance}"
        )));
    }
    if !(-1000..=1000).contains(&total) {
        return Err(ToolError::msg(format!(
            "total must be between -1000 and 1000, got {total}"
        )));
    }
    Ok(resistance_status(total, max_resistance))
}

/// Game facts from the community PoE 2 wiki.
pub struct Wiki {
    client: WikiClient,
}

impl Wiki {
    pub fn new(client: WikiClient) -> Self {
        Self { client }
    }
}

#[tools]
impl Wiki {
    /// Looks up a Path of Exile 2 skill gem, support gem, unique item, base type, ascendancy or
    /// mechanic on the community wiki (poe2wiki.net) and returns its description and stats. Call
    /// it for any name you don't know for certain, before saying you don't recognise it. Returns
    /// `not_found` with similar page titles when no page matches; look one of those up if it
    /// fits.
    #[tool]
    pub async fn lookup_wiki(
        &self,
        /// The exact in-game name, for example "Soulrend" or "Rending Staff".
        name: String,
    ) -> Result<Lookup, ToolError> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 100 {
            return Err(ToolError::msg("name must be 1 to 100 characters"));
        }
        Ok(self.client.lookup(name).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uncapped_resistance_reports_shortfall() {
        let status = resistance_status(120, 75);
        assert_eq!(status.after_penalty, 60);
        assert_eq!(status.effective, 60);
        assert!(!status.capped);
        assert_eq!(status.shortfall, 15);
        assert_eq!(status.overcap, 0);
    }

    #[test]
    fn capped_resistance_reports_overcap() {
        let status = resistance_status(150, 75);
        assert_eq!(status.effective, 75);
        assert!(status.capped);
        assert_eq!(status.shortfall, 0);
        assert_eq!(status.overcap, 15);
    }

    #[test]
    fn negative_resistance_after_penalty() {
        let status = resistance_status(20, 75);
        assert_eq!(status.effective, -40);
        assert_eq!(status.shortfall, 115);
    }
}
