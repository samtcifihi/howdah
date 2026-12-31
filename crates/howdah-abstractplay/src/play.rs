//! A game as it stands, ready to follow, and the notation Abstract Play's
//! engine accepts.
//!
//! Howdah's own notation is what the board plays. Setups there are
//! space-separated (`Ee2 Md2`); Abstract Play's setup parser strips
//! whitespace and then splits on commas, so a setup has to be sent as
//! `Ee2,Md2`. Steps are already Lightvector tokens (`Ed2n`). A capture
//! token (`Rc3x`) is left off: the server applies traps itself, and a
//! trailing `x` is a capture declaration, not a step.

use howdah_arimaa::{Color, GameResult, Position};
use serde_json::Value;

use crate::clock::format_clock;
use crate::error::Error;
use crate::ratings::Ratings;
use crate::replay::{self, Played};

/// A chat message, in UTF-16 code units. The website cuts a comment at
/// `string.length` 4000, which counts the same units.
pub const CHAT_MAX: usize = 4000;

/// One comment on a game, oldest first as the server lists them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatComment {
    pub user_id: String,
    pub text: String,
    /// The exploration node the website stored it against. Not a ply.
    pub move_number: i64,
}

/// A game fetched to be played or watched. `moves` are Howdah notation
/// (captures included) so a board can replay them. [`move_for_server`] is
/// what to send back.
#[derive(Clone, Debug)]
pub struct Playing {
    pub id: String,
    pub gold: String,
    pub silver: String,
    pub gold_id: String,
    pub silver_id: String,
    pub gold_rating: Option<String>,
    pub silver_rating: Option<String>,
    pub variants: Vec<String>,
    pub live: bool,
    pub rated: bool,
    /// Milliseconds left (gold, silver). `effectiveRemainingMs`, else `time`.
    pub reserves_ms: [i64; 2],
    /// The side to move's clock is paused (a vacation, a held arena clock).
    pub clock_paused: bool,
    pub waiting: bool,
    pub moves: Vec<String>,
    pub times: Vec<Option<std::time::Duration>>,
    pub step_limit: Option<u8>,
    pub turn_elapsed_ms: i64,
    /// Frames in the server's stack, which is the `moveNumber` of the next
    /// move (the initial position counts).
    pub stack_len: usize,
    pub start: Option<Position>,
    pub start_move: u32,
    pub result: Option<GameResult>,
    /// The server says the game is over, even when the position has no result.
    pub over: bool,
    pub comments: Vec<ChatComment>,
    /// The clock as the challenge dialog would print it (`5d/1d12h/5d`,
    /// `2+1`), or empty when the game doesn't say.
    pub clock: String,
}

/// `body` is a `get_game` response, or the game object already unwrapped.
pub fn playing_of(body: &Value, ratings: &Ratings) -> Result<Playing, Error> {
    let game = body.get("game").filter(|g| g.is_object()).unwrap_or(body);
    let played = replay::played(game)?;
    let players = game.get("players").and_then(Value::as_array).cloned().unwrap_or_default();
    let (gold, silver) = names(&players)?;
    let gold_id = player_field(&players, 0, "id");
    let silver_id = player_field(&players, 1, "id");
    let variants = strings(game.get("variants"));
    let side = side_to_move(game, &played);
    let live = text(game, "playMode") == Some("arena");
    let now = flex_i64(game.get("clockDisplayServerTime"));
    let start = flex_i64(game.get("arenaClockStartAt"));
    let waiting = live && played.moves.is_empty() && start.is_none_or(|t| now.is_none_or(|now| now < t));
    let origin = if live && played.moves.is_empty() { start } else { flex_i64(game.get("lastMoveTime")) };
    let elapsed = now.zip(origin).map_or(0, |(now, then)| now.saturating_sub(then).max(0));
    let mut reserves_ms = [remaining_ms(players.first()), remaining_ms(players.get(1))];
    // Effective time is already adjusted. Older documents may only
    // supply the bank as it stood at the beginning of this turn.
    let paused = waiting || player_flag(&players, side, "clockPaused");
    if !paused
        && !flagged_over(game)
        && let Some(p) = players.get(side.index())
        && flex_i64(p.get("effectiveRemainingMs")).is_none()
    {
        reserves_ms[side.index()] = reserves_ms[side.index()].saturating_sub(elapsed).max(0);
    }
    Ok(Playing {
        id: text(game, "id").unwrap_or("").to_string(),
        gold,
        silver,
        gold_id: gold_id.clone(),
        silver_id: silver_id.clone(),
        gold_rating: ratings.text_for(&gold_id, &variants),
        silver_rating: ratings.text_for(&silver_id, &variants),
        variants: variants.clone(),
        live,
        rated: game.get("rated").and_then(Value::as_bool).unwrap_or(false),
        reserves_ms,
        turn_elapsed_ms: elapsed,
        times: played.times,
        step_limit: played.step_limit,
        waiting,
        clock_paused: paused,
        moves: played.moves,
        stack_len: played.stack_len,
        start: played.start,
        start_move: played.start_move,
        result: played.result,
        over: played.result.is_some() || flagged_over(game),
        comments: comments_of(body),
        clock: clock_label(game),
    })
}

/// The move text to give `submit_move` / `submit_arena_move`. Empty when
/// there is nothing to send (a pass, or a move that was only captures).
pub fn move_for_server(notation: &str) -> String {
    if notation.trim() == "pass" {
        return String::new();
    }
    let tokens: Vec<&str> = notation.split_whitespace().collect();
    if tokens.is_empty() {
        return String::new();
    }
    if tokens.iter().copied().all(is_placement) {
        return tokens.join(",");
    }
    tokens.into_iter().filter(|token| !is_capture_token(token)).collect::<Vec<_>>().join(" ")
}

fn is_placement(token: &str) -> bool {
    let mut chars = token.chars();
    matches!(
        (chars.next(), chars.next(), chars.next(), chars.next()),
        (Some(piece), Some(file), Some(rank), None)
            if piece.is_ascii_alphabetic() && file.is_ascii_alphabetic() && rank.is_ascii_digit()
    )
}

fn is_capture_token(token: &str) -> bool {
    let bytes = token.as_bytes();
    bytes.len() == 4
        && bytes[3] == b'x'
        && bytes[0].is_ascii_alphabetic()
        && bytes[1].is_ascii_alphabetic()
        && bytes[2].is_ascii_digit()
}

fn side_to_move(game: &Value, played: &Played) -> Color {
    // `toMove` is 0-based ("0" gold), including in the lists.
    match text(game, "toMove") {
        Some("0") => Color::Gold,
        Some("1") => Color::Silver,
        _ => played.side.or(played.result.map(|r| r.winner.opponent())).unwrap_or(Color::Gold),
    }
}

fn flagged_over(game: &Value) -> bool {
    game.get("gameover").and_then(Value::as_bool) == Some(true)
        || winner_list(game)
        || text(game, "gameEndKind").is_some()
}

fn winner_list(game: &Value) -> bool {
    game.get("winner").and_then(Value::as_array).is_some_and(|list| !list.is_empty())
}

fn remaining_ms(player: Option<&Value>) -> i64 {
    let Some(player) = player else { return 0 };
    flex_i64(player.get("effectiveRemainingMs")).or_else(|| flex_i64(player.get("time"))).unwrap_or(0).max(0)
}

pub(crate) fn clock_label(game: &Value) -> String {
    if text(game, "playMode") != Some("arena")
        && let Some(start) = flex_u32(game.get("clockStart"))
    {
        let inc = flex_u32(game.get("clockInc")).unwrap_or(0);
        let max = flex_u32(game.get("clockMax")).unwrap_or(start);
        return format_clock(start, inc, max);
    }
    if let Some(clock) = game.get("arenaClock").filter(|v| v.is_object()) {
        let start = flex_u32(clock.get("startSec")).unwrap_or(0);
        let inc = flex_u32(clock.get("incSec")).unwrap_or(0);
        if start > 0 || inc > 0 {
            return format!("{}+{inc}", start / 60);
        }
    }
    text(game, "timeControl").unwrap_or("").to_string()
}

fn comments_of(body: &Value) -> Vec<ChatComment> {
    let list = body
        .get("comments")
        .and_then(Value::as_array)
        .or_else(|| body.get("game").and_then(|g| g.get("comments")).and_then(Value::as_array));
    let Some(list) = list else { return Vec::new() };
    list.iter()
        .filter_map(|comment| {
            let text = comment.get("comment").and_then(Value::as_str)?.trim();
            if text.is_empty() {
                return None;
            }
            Some(ChatComment {
                user_id: comment.get("userId").and_then(Value::as_str).unwrap_or("").to_string(),
                text: text.to_string(),
                move_number: flex_i64(comment.get("moveNumber")).unwrap_or(0),
            })
        })
        .collect()
}

fn names(players: &[Value]) -> Result<(String, String), Error> {
    let one = |i: usize, side: &str| -> Result<String, Error> {
        let found = player_field(players, i, "name");
        let trimmed = found.trim();
        if trimmed.is_empty() {
            Err(Error::Data(format!("the game has no {side} player")))
        } else {
            Ok(trimmed.to_string())
        }
    };
    Ok((one(0, "gold")?, one(1, "silver")?))
}

fn player_field(players: &[Value], index: usize, key: &str) -> String {
    players.get(index).and_then(|p| p.get(key)).and_then(Value::as_str).unwrap_or("").to_string()
}

fn player_flag(players: &[Value], side: Color, key: &str) -> bool {
    players.get(side.index()).and_then(|p| p.get(key)).and_then(Value::as_bool).unwrap_or(false)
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

fn flex_i64(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f.round() as i64)),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

fn flex_u32(value: Option<&Value>) -> Option<u32> {
    flex_i64(value).and_then(|n| u32::try_from(n).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn setups_become_commas_and_captures_are_dropped() {
        assert_eq!(move_for_server("Ee2 Md2"), "Ee2,Md2");
        assert_eq!(move_for_server("Ed2n Rc3x"), "Ed2n");
        assert_eq!(move_for_server("Ed2n Ed3n Rc4s Rc3x"), "Ed2n Ed3n Rc4s");
        assert_eq!(move_for_server("Ed2nn"), "Ed2nn");
        assert_eq!(move_for_server("pass"), "");
        assert_eq!(move_for_server("  "), "");
    }

    #[test]
    fn a_standard_game_is_golds_setup_with_silver_to_play() {
        let game = json_fixture(include_str!("../tests/fixtures/std-game.json"));
        let playing = playing_of(&game, &Ratings::default()).unwrap();
        assert_eq!(playing.moves.len(), 1);
        assert_eq!(move_for_server(&playing.moves[0]), playing.moves[0].replace(' ', ","));
        assert!(playing.moves[0].contains("Ee2"));
        assert_eq!(playing.stack_len, 2);
        assert!(playing.start.is_none());
        assert!(!playing.live);
        assert!(playing.rated);
        assert!(!playing.over);
        assert_eq!(playing.clock, "5d/1d12h/5d");
        assert_eq!(playing.reserves_ms[0], 432_000_000);
        assert_eq!(playing.reserves_ms[1], 403_177_586);
        assert_eq!(playing.gold, "Girolamo Cardano");
        assert!(!playing.clock_paused);
    }

    #[test]
    fn arena_uses_its_own_clock_and_server_timestamp() {
        let mut g = json_fixture(include_str!("../tests/fixtures/std-game.json"));
        g["clockStart"] = json!(0);
        g["playMode"] = json!("arena");
        g["arenaClock"] = json!({"startSec":300,"incSec":3});
        g["clockDisplayServerTime"] = json!(8000);
        g["lastMoveTime"] = json!(2000);
        let game = playing_of(&g, &Ratings::default()).unwrap();
        assert_eq!(game.clock, "5+3");
        assert_eq!(game.turn_elapsed_ms, 6000);
        assert!(game.live && !game.clock_paused);
    }

    #[test]
    fn comments_come_from_the_response_not_the_position() {
        let body = json!({
            "game": json_fixture(include_str!("../tests/fixtures/std-game.json")),
            "comments": [
                { "comment": "  ", "userId": "x", "moveNumber": 1 },
                { "comment": "good luck", "userId": "f4c8b4b8-0051-7032-2995-3381c4dfe297", "moveNumber": 1 }
            ]
        });
        let playing = playing_of(&body, &Ratings::default()).unwrap();
        assert_eq!(playing.comments.len(), 1);
        assert_eq!(playing.comments[0].text, "good luck");
        assert_eq!(playing.comments[0].move_number, 1);
    }

    fn json_fixture(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }
}
