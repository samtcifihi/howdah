//! What the New game dialog can ask Abstract Play for.
//!
//! Correspondence challenges are `new_challenge`. Arena games are
//! `create_arena_table` and are never rated: the server refuses to rate
//! them. Free setup is correspondence only, and never rated.

use serde_json::{Value, json};

use crate::META_GAME;
use crate::clock::{format_clock, parse_clock};
use crate::error::Error;

/// Challenge notes are limited to this many UTF-16 code units, which is
/// what the website's `maxLength` counts.
pub const NOTES_MAX: usize = 128;

/// UTF-16 length, matching the website's note counter.
pub fn note_units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Who the challenger sits as. Seat 1 is gold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seating {
    Random,
    Gold,
    Silver,
}

impl Seating {
    fn wire(self) -> &'static str {
        match self {
            Seating::Random => "random",
            Seating::Gold => "s1",
            Seating::Silver => "s2",
        }
    }
}

/// The setup rule. Dicey moves is a separate checkbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupChoice {
    Default,
    /// Endless Endgame.
    Eee,
    /// Free setup. Correspondence only, and never rated.
    Free,
}

/// One row of the time-control menu, in the order the dialog shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Bullet,
    Blitz,
    Rapid,
    Live,
    Fast,
    Medium,
    Apat,
    Slow,
    Custom,
}

pub const PRESETS: [Preset; 9] = [
    Preset::Bullet,
    Preset::Blitz,
    Preset::Rapid,
    Preset::Live,
    Preset::Fast,
    Preset::Medium,
    Preset::Apat,
    Preset::Slow,
    Preset::Custom,
];

impl Preset {
    pub fn label(self) -> &'static str {
        match self {
            Preset::Bullet => "2+1 (Bullet)",
            Preset::Blitz => "5+3 (Blitz)",
            Preset::Rapid => "15+10 (Rapid)",
            Preset::Live => "45+15 (Live)",
            Preset::Fast => "1d/8/2d (Fast)",
            Preset::Medium => "2d/1d/4d (Medium)",
            Preset::Apat => "3d/1d12h/5d (APAT/APL)",
            Preset::Slow => "3d/2d/7d (Slow)",
            Preset::Custom => "Custom (Correspondence)",
        }
    }

    pub fn arena_id(self) -> Option<&'static str> {
        match self {
            Preset::Bullet => Some("bullet_2_1"),
            Preset::Blitz => Some("blitz_5_3"),
            Preset::Rapid => Some("rapid_15_10"),
            Preset::Live => Some("live_45_15"),
            _ => None,
        }
    }

    /// Correspondence start, increment and maximum, in hours.
    pub fn correspondence(self) -> Option<(u32, u32, u32)> {
        match self {
            Preset::Fast => Some((24, 8, 48)),
            Preset::Medium => Some((48, 24, 96)),
            Preset::Apat => Some((72, 36, 120)),
            Preset::Slow => Some((72, 48, 168)),
            _ => None,
        }
    }

    pub fn is_arena(self) -> bool {
        self.arena_id().is_some()
    }
}

/// A challenge the dialog is ready to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChallengeDraft {
    pub preset: Preset,
    /// Used when `preset` is [`Preset::Custom`]. `start/increment/max`.
    pub custom: String,
    pub seating: Seating,
    /// How many times an open challenge may be accepted. `0` is unlimited.
    /// Ignored for a challenge aimed at one player.
    pub duration: u32,
    /// `None` is anyone.
    pub opponent_id: Option<String>,
    pub setup: SetupChoice,
    pub dicey: bool,
    pub hard: bool,
    pub no_explore: bool,
    pub teaching: bool,
    pub rated: bool,
    pub notes: String,
}

impl Default for ChallengeDraft {
    fn default() -> Self {
        ChallengeDraft {
            preset: Preset::Apat,
            custom: String::new(),
            seating: Seating::Random,
            duration: 0,
            opponent_id: None,
            setup: SetupChoice::Default,
            dicey: false,
            hard: true,
            no_explore: false,
            teaching: false,
            rated: true,
            notes: String::new(),
        }
    }
}

/// The preset's clock written in the custom field, so editing it is what
/// switches the dialog to Custom.
pub fn draft_from_preset(preset: Preset) -> String {
    match preset.correspondence() {
        Some((start, inc, max)) => format_clock(start, inc, max),
        None => String::new(),
    }
}

/// The `pars` of `new_challenge`, or of `create_arena_table` when the
/// draft is an arena preset. `Err` is a reason the dialog can show.
pub fn request(draft: &ChallengeDraft) -> Result<ChallengeRequest, Error> {
    if !draft.preset.is_arena() && note_units(&draft.notes) > NOTES_MAX {
        return Err(Error::Data(format!("notes are longer than {NOTES_MAX} characters")));
    }
    let mut variants = Vec::new();
    match draft.setup {
        SetupChoice::Default => {}
        SetupChoice::Eee => variants.push("eee"),
        SetupChoice::Free => variants.push("free"),
    }
    if draft.dicey {
        variants.push("dicey");
    }
    let rated = draft.rated && draft.setup != SetupChoice::Free && !draft.teaching;
    if draft.setup == SetupChoice::Free && draft.preset.is_arena() {
        return Err(Error::Data("Free setup is correspondence only".into()));
    }
    if draft.preset.is_arena() {
        // Arena tables are unrated; the server has no rated flag here.
        let opponent = draft.opponent_id.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let mut body = json!({
            "metaGame": META_GAME,
            "arenaTcId": draft.preset.arena_id().unwrap(),
            "variants": variants,
            "open": opponent.is_none(),
        });
        if let Some(id) = opponent {
            body["inviteUserId"] = json!(id);
        }
        return Ok(ChallengeRequest::Arena { body });
    }
    let (start, inc, max) = match draft.preset.correspondence() {
        Some(clock) => clock,
        None => parse_clock(&draft.custom)?,
    };
    let open = draft.opponent_id.as_deref().map(str::trim).filter(|s| !s.is_empty()).is_none();
    let mut body = json!({
        "metaGame": META_GAME,
        "numPlayers": 2,
        "seating": draft.seating.wire(),
        "variants": variants,
        "rated": rated,
        "standing": open,
        "clockStart": start,
        "clockInc": inc,
        "clockMax": max,
        "clockHard": draft.hard,
        "noExplore": draft.no_explore,
        "teachingMode": draft.teaching,
        "comment": draft.notes,
    });
    if open {
        body["duration"] = json!(draft.duration);
    } else if let Some(id) = draft.opponent_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        body["challengees"] = json!([{ "id": id }]);
    }
    Ok(ChallengeRequest::Correspondence { body })
}

/// Which authenticated query sends [`request`]'s body.
#[derive(Clone, Debug, PartialEq)]
pub enum ChallengeRequest {
    Correspondence { body: Value },
    Arena { body: Value },
}

impl ChallengeRequest {
    pub fn query(&self) -> &'static str {
        match self {
            ChallengeRequest::Correspondence { .. } => "new_challenge",
            ChallengeRequest::Arena { .. } => "create_arena_table",
        }
    }

    pub fn body(&self) -> &Value {
        match self {
            ChallengeRequest::Correspondence { body } | ChallengeRequest::Arena { body } => body,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_count_utf16_units_like_the_website() {
        assert_eq!(note_units("é"), 1);
        assert_eq!(note_units("🎲"), 2);
        assert_eq!(note_units(&"a".repeat(128)), 128);
    }

    #[test]
    fn a_correspondence_challenge_carries_the_preset_clock() {
        let draft = ChallengeDraft { notes: "evening game".into(), dicey: true, ..ChallengeDraft::default() };
        let request = request(&draft).unwrap();
        assert_eq!(request.query(), "new_challenge");
        let body = request.body();
        assert_eq!(body["clockStart"], 72);
        assert_eq!(body["clockInc"], 36);
        assert_eq!(body["clockMax"], 120);
        assert_eq!(body["variants"], json!(["dicey"]));
        assert_eq!(body["standing"], true);
        assert_eq!(body["duration"], 0);
        assert_eq!(body["rated"], true);
    }

    #[test]
    fn free_setup_is_unrated_and_not_arena() {
        let mut draft = ChallengeDraft {
            setup: SetupChoice::Free,
            rated: true,
            preset: Preset::Slow,
            ..ChallengeDraft::default()
        };
        assert_eq!(request(&draft).unwrap().body()["rated"], false);
        draft.preset = Preset::Blitz;
        assert!(request(&draft).is_err());
    }

    #[test]
    fn editing_the_custom_clock_is_what_gets_sent() {
        let draft = ChallengeDraft {
            preset: Preset::Custom,
            custom: "1d/8/2d".into(),
            opponent_id: Some("abc".into()),
            ..ChallengeDraft::default()
        };
        let body = request(&draft).unwrap().body().clone();
        assert_eq!(body["clockStart"], 24);
        assert_eq!(body["standing"], false);
        assert_eq!(body["challengees"], json!([{ "id": "abc" }]));
        assert!(body.get("duration").is_none());
    }

    #[test]
    fn arena_uses_the_servers_time_control_id() {
        let draft = ChallengeDraft { preset: Preset::Blitz, rated: true, ..ChallengeDraft::default() };
        let request = request(&draft).unwrap();
        assert_eq!(request.query(), "create_arena_table");
        assert_eq!(request.body()["arenaTcId"], "blitz_5_3");
        assert_eq!(request.body()["open"], true);
        assert!(request.body().get("rated").is_none());
    }
}
