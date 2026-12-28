//! The lists the abstractplay.com homepage shows.
//!
//! Everything here is public except a logged-in player's own games, which
//! [`crate::Client::my_rows`] adds from `me_dashboard`. Ratings are filled
//! afterwards from the daily statistics file ([`crate::ratings`]): this
//! parser only leaves the fields empty.

use serde_json::Value;

use crate::clock::{format_clock, format_remaining};
use crate::error::Error;
use crate::{ONLINE_WINDOW_MS, SUGGEST_WINDOW_MS};

/// How a variant list is named in the interface.
pub fn variant_label(variants: &[String]) -> String {
    let dicey = variants.iter().any(|v| v == "dicey");
    let setup = variants.iter().find(|v| v.as_str() != "dicey").map(|v| match v.as_str() {
        "eee" => "Endless Endgame",
        "free" => "Free",
        other => other,
    });
    match (setup, dicey) {
        (None, false) => "Default".to_string(),
        (None, true) => "Default, Dicey moves".to_string(),
        (Some(name), false) => name.to_string(),
        (Some(name), true) => format!("{name}, Dicey moves"),
    }
}

/// One seat of a game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seat {
    pub name: String,
    pub id: String,
    /// Remaining time in milliseconds, when the list carried it.
    pub remaining_ms: Option<i64>,
    /// The rating for this game's variants, as Abstract Play prints it.
    pub rating: Option<String>,
}

impl Seat {
    pub fn clock(&self) -> Option<String> {
        self.remaining_ms.map(format_remaining)
    }
}

/// A game in progress, from the public list or the dashboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CurrentGame {
    pub id: String,
    pub gold: Seat,
    pub silver: Seat,
    /// `None` when the server doesn't say.
    pub gold_to_move: Option<bool>,
    pub variants: Vec<String>,
    pub moves: u32,
    pub live: bool,
}

/// An open challenge. Live arena tables are [`LiveTable`], not these.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Challenge {
    pub id: String,
    pub challenger: String,
    pub challenger_id: String,
    /// Set when only that player may accept.
    pub opponent: Option<String>,
    pub opponent_id: Option<String>,
    pub variants: Vec<String>,
    pub rated: bool,
    pub standing: bool,
    /// Acceptances still allowed. `0` on a standing challenge is unlimited.
    pub duration: u32,
    pub notes: String,
    /// `random`, `s1` (challenger takes gold) or `s2`.
    pub seating: String,
    pub clock: String,
    pub hard: bool,
    pub teaching: bool,
    pub no_explore: bool,
}

/// A game that has ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinishedGame {
    pub live: bool,
    pub id: String,
    pub gold: String,
    pub silver: String,
    pub gold_id: String,
    pub silver_id: String,
    /// The rating for this game's variants, as Abstract Play prints it.
    pub gold_rating: Option<String>,
    pub silver_rating: Option<String>,
    /// `Some(true)` gold won, `Some(false)` silver won, `None` a draw or unknown.
    pub gold_won: Option<bool>,
    pub variants: Vec<String>,
    pub moves: u32,
    pub end: String,
    pub ended_ms: i64,
}

/// A seat at an arena table, as far as the public list describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveTable {
    pub id: String,
    pub time_control: String,
    pub players: Vec<String>,
    pub status: String,
    pub host_id: String,
    pub invite_id: Option<String>,
    pub open: bool,
    pub seats: Vec<String>,
    pub variants: Vec<String>,
}

/// Someone whose `lastSeen` is inside [`ONLINE_WINDOW_MS`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlinePlayer {
    pub id: String,
    pub name: String,
    pub country: String,
    /// The default-variants rating Abstract Play shows (rating − 2×RD),
    /// when the daily file has one.
    pub rating: Option<i32>,
    /// That rating's deviation, rounded.
    pub rd: Option<i32>,
}

/// A player the opponent box can suggest, and anyone the Players list shows
/// who is not online right now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryPlayer {
    pub last_seen_ms: Option<i64>,
    pub id: String,
    pub name: String,
    /// Seen in the last week, or named on a current or recent Arimaa game.
    pub recent: bool,
    pub country: String,
    /// The default-variants rating, when the daily file has one. Filled
    /// whether or not this player is online.
    pub rating: Option<i32>,
    /// That rating's deviation, rounded.
    pub rd: Option<i32>,
}

/// The public half of the homepage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LobbySnapshot {
    pub challenges: Vec<Challenge>,
    pub current: Vec<CurrentGame>,
    pub recent: Vec<FinishedGame>,
    pub tables: Vec<LiveTable>,
    pub online: Vec<OnlinePlayer>,
    pub suggestions: Vec<DirectoryPlayer>,
    /// Whether a ratings download contributed. False leaves `rating` empty
    /// and online players sorted by name.
    pub ratings_known: bool,
}

/// Builds the snapshot from the public query documents.
pub fn snapshot(
    challenges: &Value,
    current: &Value,
    recent: &Value,
    tables: &Value,
    users: &Value,
    now_ms: i64,
) -> Result<LobbySnapshot, Error> {
    let challenges = parse_challenges(as_array(challenges)?);
    let current = parse_current(as_array(current)?);
    let mut recent = parse_recent(recent)?;
    recent.truncate(40);
    let mut tables = parse_tables(tables)?;
    let names: std::collections::HashMap<_, _> =
        as_array(users)?.iter().filter_map(|p| Some((text(p, "id")?, text(p, "name")?))).collect();
    for t in &mut tables {
        if !t.seats.is_empty() {
            t.players =
                t.seats.iter().map(|id| names.get(id.as_str()).copied().unwrap_or("?").to_string()).collect();
        }
    }
    let users = as_array(users)?;
    let mut played = std::collections::BTreeSet::new();
    for game in current.iter() {
        played.insert(game.gold.name.to_lowercase());
        played.insert(game.silver.name.to_lowercase());
    }
    for game in recent.iter() {
        played.insert(game.gold.to_lowercase());
        played.insert(game.silver.to_lowercase());
    }
    let mut online = Vec::new();
    let mut suggestions = Vec::new();
    for user in users {
        if user.get("bot").and_then(Value::as_bool).unwrap_or(false) {
            continue;
        }
        let id = text(user, "id").unwrap_or("").to_string();
        let name = text(user, "name").unwrap_or("").trim().to_string();
        if name.is_empty() || id.is_empty() {
            continue;
        }
        let stars_arimaa = user
            .get("stars")
            .and_then(Value::as_array)
            .is_some_and(|stars| stars.iter().any(|s| s.as_str() == Some("arimaa")));
        let last = user
            .get("lastSeen")
            .and_then(Value::as_i64)
            .or_else(|| user.get("lastSeen").and_then(Value::as_u64).map(|n| n as i64));
        let age = last.map(|t| now_ms.saturating_sub(t));
        let seen_week = age.is_some_and(|age| (0..=SUGGEST_WINDOW_MS).contains(&age));
        let in_games = played.contains(&name.to_lowercase());
        if (stars_arimaa || in_games) && age.is_some_and(|age| (0..ONLINE_WINDOW_MS).contains(&age)) {
            online.push(OnlinePlayer {
                id: id.clone(),
                name: name.clone(),
                country: text(user, "country").unwrap_or("").to_string(),
                rating: None,
                rd: None,
            });
        }
        suggestions.push(DirectoryPlayer {
            last_seen_ms: last,
            id,
            name,
            country: text(user, "country").unwrap_or("").to_string(),
            recent: seen_week || in_games,
            rating: None,
            rd: None,
        });
    }
    online.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.id.cmp(&b.id)));
    suggestions.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.id.cmp(&b.id)));
    suggestions.dedup_by(|a, b| a.id == b.id);
    Ok(LobbySnapshot { challenges, current, recent, tables, online, suggestions, ratings_known: false })
}

/// Lower-case display name to user id, for a finished game that names a
/// player without their id.
pub fn name_ids(users: &Value) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    let Some(list) = users.as_array() else { return map };
    for user in list {
        let id = text(user, "id").unwrap_or("").to_string();
        let name = text(user, "name").unwrap_or("").trim().to_lowercase();
        if !id.is_empty() && !name.is_empty() {
            map.entry(name).or_insert(id);
        }
    }
    map
}

pub(crate) fn parse_challenges(list: &[Value]) -> Vec<Challenge> {
    let mut out = Vec::new();
    for item in list {
        if text(item, "metaGame").unwrap_or("arimaa") != "arimaa" {
            continue;
        }
        let id = text(item, "id").unwrap_or("").to_string();
        if id.is_empty() {
            continue;
        }
        let challenger = item.get("challenger").unwrap_or(&Value::Null);
        let players = item.get("challengees").or_else(|| item.get("players")).and_then(Value::as_array);
        let opponent = players.and_then(|list| list.iter().find(|p| text(p, "id") != text(challenger, "id")));
        let start = flex_u32(item.get("clockStart")).unwrap_or(0);
        let inc = flex_u32(item.get("clockInc")).unwrap_or(0);
        let max = flex_u32(item.get("clockMax")).unwrap_or(start);
        out.push(Challenge {
            id,
            challenger: text(challenger, "name").unwrap_or("?").to_string(),
            challenger_id: text(challenger, "id").unwrap_or("").to_string(),
            opponent: opponent.and_then(|p| text(p, "name").map(str::to_string)),
            opponent_id: opponent.and_then(|p| text(p, "id").map(str::to_string)),
            variants: strings(item.get("variants")),
            rated: item.get("rated").and_then(Value::as_bool).unwrap_or(false),
            standing: item.get("standing").and_then(Value::as_bool).unwrap_or(true),
            duration: flex_u32(item.get("duration")).unwrap_or(0),
            notes: text(item, "comment").unwrap_or("").to_string(),
            seating: text(item, "seating").unwrap_or("random").to_string(),
            clock: format_clock(start, inc, max),
            hard: item.get("clockHard").and_then(Value::as_bool).unwrap_or(false),
            teaching: item.get("teachingMode").and_then(Value::as_bool).unwrap_or(false),
            no_explore: item.get("noExplore").and_then(Value::as_bool).unwrap_or(false),
        });
    }
    sort_challenges(list, out)
}

fn sort_challenges(list: &[Value], mut challenges: Vec<Challenge>) -> Vec<Challenge> {
    let date = |id: &str| -> i64 {
        list.iter()
            .find(|item| text(item, "id") == Some(id))
            .and_then(|item| item.get("dateIssued"))
            .and_then(Value::as_i64)
            .unwrap_or(0)
    };
    challenges.sort_by(|a, b| date(&b.id).cmp(&date(&a.id)).then(a.id.cmp(&b.id)));
    challenges
}

pub(crate) fn parse_current(list: &[Value]) -> Vec<CurrentGame> {
    let mut out = Vec::new();
    for item in list {
        if text(item, "metaGame").unwrap_or("arimaa") != "arimaa" {
            continue;
        }
        let Some(players) = item.get("players").and_then(Value::as_array) else { continue };
        if players.len() < 2 {
            continue;
        }
        if text(item, "id").is_none_or(str::is_empty)
            || text(item, "toMove") == Some("")
            || item.get("gameEnded").and_then(Value::as_i64).is_some_and(|t| t > 0)
        {
            continue;
        }
        // AP indexes the players array from zero. Winner numbers, in contrast, start at one.
        let gold_to_move = match flex_u32(item.get("toMove")) {
            Some(0) => Some(true),
            Some(1) => Some(false),
            _ => None,
        };
        out.push(CurrentGame {
            id: text(item, "id").unwrap_or("").to_string(),
            gold: seat(&players[0]),
            silver: seat(&players[1]),
            gold_to_move,
            variants: strings(item.get("variants")),
            moves: flex_u32(item.get("numMoves")).unwrap_or(0),
            live: item.get("playMode").and_then(Value::as_str) == Some("arena"),
        });
    }
    out
}

fn seat(player: &Value) -> Seat {
    let remaining = player
        .get("effectiveRemainingMs")
        .and_then(Value::as_i64)
        .or_else(|| player.get("time").and_then(Value::as_i64));
    Seat {
        name: text(player, "name").unwrap_or("?").to_string(),
        id: text(player, "id").unwrap_or("").to_string(),
        remaining_ms: remaining,
        rating: None,
    }
}

pub(crate) fn parse_recent(value: &Value) -> Result<Vec<FinishedGame>, Error> {
    let list = value
        .get("items")
        .and_then(Value::as_array)
        .or_else(|| value.as_array())
        .ok_or_else(|| Error::Data("recent games were not a list".into()))?;
    let mut out = Vec::new();
    for item in list {
        if text(item, "metaGame") != Some("arimaa") {
            continue;
        }
        let Some(players) = item.get("players").and_then(Value::as_array) else { continue };
        if players.len() < 2 {
            continue;
        }
        let winner = item.get("winner").and_then(Value::as_array);
        let gold_won = match winner.filter(|w| w.len() == 1).and_then(|w| w.first()).and_then(Value::as_u64) {
            Some(1) => Some(true),
            Some(2) => Some(false),
            _ => None,
        };
        if text(item, "id").is_none_or(str::is_empty) {
            continue;
        }
        out.push(FinishedGame {
            live: text(item, "playMode") == Some("arena"),
            id: text(item, "id").unwrap_or("").to_string(),
            gold: text(&players[0], "name").unwrap_or("?").to_string(),
            silver: text(&players[1], "name").unwrap_or("?").to_string(),
            gold_id: text(&players[0], "id").unwrap_or("").to_string(),
            silver_id: text(&players[1], "id").unwrap_or("").to_string(),
            gold_rating: None,
            silver_rating: None,
            gold_won,
            variants: strings(item.get("variants")),
            moves: flex_u32(item.get("numMoves")).unwrap_or(0),
            end: if winner.is_some_and(|w| w.len() == 2) {
                "draw"
            } else {
                text(item, "gameEndKind").unwrap_or("")
            }
            .to_string(),
            ended_ms: item
                .get("gameEnded")
                .and_then(Value::as_i64)
                .or_else(|| item.get("lastMoveTime").and_then(Value::as_i64))
                .unwrap_or(0),
        });
    }
    out.sort_by(|a, b| b.ended_ms.cmp(&a.ended_ms).then(a.id.cmp(&b.id)));
    Ok(out)
}

fn parse_tables(value: &Value) -> Result<Vec<LiveTable>, Error> {
    let list: &[Value] = value
        .get("tables")
        .and_then(Value::as_array)
        .or_else(|| value.as_array())
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut out = Vec::new();
    for item in list {
        let meta = text(item, "metaGame").or_else(|| text(item, "game"));
        if meta.is_some() && meta != Some("arimaa") {
            continue;
        }
        let players = item
            .get("players")
            .or_else(|| item.get("seats"))
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|p| text(p, "name").or_else(|| p.as_str()).map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let id = text(item, "id").or_else(|| text(item, "tableId")).unwrap_or("").to_string();
        if id.is_empty() {
            continue;
        }
        let mut seats = strings(item.get("seatUserIds"));
        seats.retain(|id| !id.is_empty());
        let tc = text(item, "arenaTcId");
        out.push(LiveTable {
            host_id: text(item, "hostId").unwrap_or("").to_string(),
            invite_id: text(item, "inviteUserId").map(str::to_string),
            open: item.get("open").and_then(Value::as_bool).unwrap_or(false),
            seats,
            variants: strings(item.get("variants")),
            id,
            time_control: text(item, "tcLabel")
                .or_else(|| text(item, "label"))
                .or_else(|| {
                    crate::PRESETS
                        .into_iter()
                        .find(|p| p.is_arena() && p.arena_id() == tc)
                        .map(crate::Preset::label)
                })
                .or(tc)
                .unwrap_or("")
                .to_string(),
            players,
            status: text(item, "status").or_else(|| text(item, "state")).unwrap_or("").to_string(),
        });
    }
    Ok(out)
}

fn as_array(value: &Value) -> Result<&[Value], Error> {
    value.as_array().map(Vec::as_slice).ok_or_else(|| Error::Data("expected a list".into()))
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

fn flex_u32(value: Option<&Value>) -> Option<u32> {
    match value? {
        Value::Number(n) => n.as_u64().map(|n| n as u32),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_keeps_its_seats_and_an_offline_player_can_be_found() {
        use serde_json::json;
        let table = json!({"tableId":"t","state":"waiting","hostId":"a","seatUserIds":["a"],
            "inviteUserId":"b","open":false,"metaGame":"arimaa"});
        let users = json!([{"id":"a","name":"Ada"},{"id":"b","name":"Bob"}]);
        let snap =
            snapshot(&json!([]), &json!([]), &json!([]), &json!({"tables":[table]}), &users, 0).unwrap();
        assert_eq!(snap.tables[0].players, ["Ada"]);
        assert_eq!(snap.tables[0].invite_id.as_deref(), Some("b"));
        assert_eq!(snap.tables[0].status, "waiting");
        assert!(!snap.tables[0].open);
        assert_eq!(snap.suggestions.len(), 2);
        assert!(!snap.suggestions[1].recent);
        assert!(snap.online.is_empty());
        let games =
            parse_recent(&json!([{"id":"end","metaGame":"arimaa","players":users,"winner":[1,2]}])).unwrap();
        assert_eq!(games[0].gold_won, None);
        assert_eq!(games[0].end, "draw");
    }

    #[test]
    fn variant_names_follow_the_dialog() {
        assert_eq!(variant_label(&[]), "Default");
        assert_eq!(variant_label(&["eee".into()]), "Endless Endgame");
        assert_eq!(variant_label(&["eee".into(), "dicey".into()]), "Endless Endgame, Dicey moves");
        assert_eq!(variant_label(&["dicey".into()]), "Default, Dicey moves");
        assert_eq!(variant_label(&["free".into()]), "Free");
    }

    #[test]
    fn challenges_from_the_server_keep_their_clock_and_notes() {
        let list: Value = serde_json::from_str(include_str!("../tests/fixtures/challenges.json")).unwrap();
        let parsed = parse_challenges(list.as_array().unwrap());
        assert!(parsed.len() >= 2);
        let first = parsed.iter().find(|c| c.variants == ["eee".to_string(), "dicey".to_string()]).unwrap();
        assert_eq!(first.challenger, "Samraku");
        assert_eq!(first.clock, "3d/1d12h/5d");
        assert!(first.rated);
        assert!(first.standing);
        assert!(first.hard);
    }
}
