//! An Abstract Play game, replayed into a Howdah record.
//!
//! The wire `state` is a JSON document (often itself a string) whose
//! `stack` is the position before each ply and the steps that were just
//! played. Player 1 is gold and player 2 is silver. A step is
//! `{ "type": "move", "from", "to" }` of one square; a setup placement is
//! `{ "type": "place", "what", "where" }`. Trap captures arrive as
//! `destroy` and are left for Howdah's own rules, which fill in a missing
//! capture token.
//!
//! A game that starts from the empty board is a normal game. A game that
//! already has pieces (Endless Endgame) is a set position, so its first
//! step is labelled `2g` or `2s`: Howdah has no move number before the
//! two setups.

use std::collections::HashMap;

use howdah_arimaa::{Color, Dir, GameRecord, GameResult, GameTree, Piece, Square, WinReason};
use serde_json::Value;

use crate::error::Error;
use crate::lobby::variant_label;
use crate::ratings::Ratings;
use std::time::Duration;

/// The Howdah record of `game`, which is either a `get_game` document's
/// `game` object or that object already unwrapped. The record round-trips
/// through [`GameRecord`], so a board can load it. `site` is the host the
/// game was fetched from (`play.abstractplay.com` or the dev host).
/// Ratings, when `ratings` has them, are the text Abstract Play shows for
/// the variants actually being played.
pub fn record_from_game(game: &Value, ratings: &Ratings, site: &str) -> Result<String, Error> {
    let id = text(game, "id").unwrap_or("").to_string();
    let players = game.get("players").and_then(Value::as_array).cloned().unwrap_or_default();
    let (gold, silver) = player_names(&players)?;
    let variants = strings(game.get("variants"));
    let state = state_of(game)?;
    let frames = state
        .get("stack")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::Data("the game has no move stack".into()))?;
    if frames.is_empty() {
        return Err(Error::Data("the game has no move stack".into()));
    }

    let tree = replay(frames, game, &state)?;
    let mut record = GameRecord { tree, tags: Vec::new() };
    record.set_tag("Site", site);
    if !id.is_empty() {
        record.set_tag("GameId", id);
    }
    record.set_tag("Gold", gold);
    record.set_tag("Silver", silver);
    if let Some(text) = ratings.text_for(&player_id(&players, 0), &variants) {
        record.set_tag("GoldRating", &text);
    }
    if let Some(text) = ratings.text_for(&player_id(&players, 1), &variants) {
        record.set_tag("SilverRating", &text);
    }
    if let Some(rated) = game.get("rated").and_then(Value::as_bool) {
        record.set_tag("Rated", if rated { "1" } else { "0" });
    }
    if !variants.is_empty() {
        record.set_tag("Variant", variant_label(&variants));
    }
    let clock = crate::play::clock_label(game);
    if !clock.is_empty() {
        record.set_tag("TimeControl", clock);
    }
    if let Some(result) = record.tree.main_game().result() {
        record.set_tag("Result", result_tag(result.winner));
        record.set_tag("ResultCode", result.reason.letter().to_string());
    } else if let Some(winner) = winner_color(game.get("winner").or_else(|| state.get("winner"))) {
        record.set_tag("Result", result_tag(winner));
    }
    Ok(record.to_record())
}

/// The moves of `game`, in Howdah notation, and where the game started.
/// `stack_len` is the server's frame count: the `moveNumber` to send with
/// the next move. `side` is who moves next, when the game is not over.
pub fn played(game: &Value) -> Result<Played, Error> {
    let state = state_of(game)?;
    let frames = state
        .get("stack")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::Data("the game has no move stack".into()))?;
    if frames.is_empty() {
        return Err(Error::Data("the game has no move stack".into()));
    }
    let tree = replay(frames, game, &state)?;
    let game_played = tree.main_game();
    let times = tree.main_line().into_iter().skip(1).map(|id| tree[id].annotation().elapsed()).collect();
    let die = frames.last().and_then(|frame| frame["die"]["steps"].as_u64()).filter(|n| (1..=4).contains(n));
    let opening = frames.len() == 1 && game_played.start_position().is_some();
    let step_limit = die.map(|n| n as u8).or(opening.then_some(2));
    let start = game_played.start_position().cloned();
    let start_move = if start.is_some() { 2 } else { 0 };
    let side = game_played.result().is_none().then(|| game_played.current_position().side_to_move());
    Ok(Played {
        times,
        step_limit,
        moves: game_played.moves().iter().map(|m| m.notation()).filter(|n| n != "pass").collect(),
        start,
        start_move,
        result: game_played.result(),
        stack_len: frames.len(),
        side,
    })
}

/// What [`played`] read off a game.
#[derive(Clone, Debug)]
pub struct Played {
    pub times: Vec<Option<Duration>>,
    pub step_limit: Option<u8>,
    pub moves: Vec<String>,
    pub start: Option<howdah_arimaa::Position>,
    /// `2` when `start` is set (Endless Endgame's first step is `2g` or
    /// `2s`), otherwise `0`.
    pub start_move: u32,
    pub result: Option<GameResult>,
    pub stack_len: usize,
    /// Who is to move. `None` once the game has a result.
    pub side: Option<Color>,
}

fn timestamp(frame: &Value) -> Option<i64> {
    let value = frame.get("_timestamp")?;
    value
        .as_i64()
        .or_else(|| chrono::DateTime::parse_from_rfc3339(value.as_str()?).ok().map(|t| t.timestamp_millis()))
}

fn replay(frames: &[Value], game: &Value, state: &Value) -> Result<GameTree, Error> {
    let start_board = board_of(&frames[0])?;
    let start_side = player_color(flex_player(&frames[0], "currplayer")?)?;
    let start = position_of(&start_board, start_side)?;
    let mut tree = if start_board.is_empty() && start_side == Color::Gold {
        GameTree::new()
    } else {
        // Set positions are after the setups, so the first step is move 2.
        GameTree::from_position(start, 2).map_err(|e| Error::Data(e.to_string()))?
    };

    if strings(game.get("variants")).iter().any(|v| v == "free") {
        tree.enable_free_setup();
    }
    tree.set_repetition_immobilization(false);
    let mut at = GameTree::ROOT;
    for (i, frame) in frames.iter().enumerate().skip(1) {
        let results = frame.get("_results").and_then(Value::as_array);
        let Some(results) = results else { continue };
        let notation =
            notation_of(tree[at].position(), results).map_err(|e| Error::Data(format!("ply {i}: {e}")))?;
        if notation.is_empty() {
            continue;
        }
        at = tree
            .add_notation(at, &notation)
            .map_err(|e| Error::Data(format!("ply {i} ({notation}): {e}")))?;
        // Arena's first clock starts only after both boards are ready.
        let start = if i == 1 && text(game, "playMode") == Some("arena") {
            game["arenaClockStartAt"].as_i64()
        } else {
            timestamp(&frames[i - 1])
        };
        if let Some((before, after)) = start.zip(timestamp(frame))
            && let Ok(ms) = u64::try_from(after.saturating_sub(before))
            && let Ok(note) = tree.annotation_mut(at)
        {
            note.set_elapsed_ms(Duration::from_millis(ms));
        }
        if let Some(server) = frame.get("board") {
            let side = flex_player(frame, "currplayer")
                .ok()
                .and_then(|p| player_color(p).ok())
                .unwrap_or(tree[at].position().side_to_move());
            let expected = position_of(&board_of_value(server)?, side)?;
            if !tree[at].position().same_board(&expected) {
                return Err(Error::Data(format!(
                    "ply {i} ({notation}) did not land on the server's position"
                )));
            }
        }
    }
    if tree[at].result().is_none()
        && let Some(result) = external_result(game, state)
    {
        tree.end_line(at, result).map_err(|e| Error::Data(e.to_string()))?;
    }
    Ok(tree)
}

fn notation_of(start: &howdah_arimaa::Position, results: &[Value]) -> Result<String, Error> {
    let mut board: HashMap<Square, Piece> = start.pieces().collect();
    let mut places = Vec::new();
    let mut steps = Vec::new();
    for result in results {
        let kind = result.get("type").and_then(Value::as_str).unwrap_or("");
        match kind {
            "place" => {
                let what = field(result, "what")?;
                let sq = square(field(result, "where")?)?;
                let piece = Piece::from_letter(what.chars().next().unwrap_or('?'))
                    .ok_or_else(|| Error::Data(format!("unknown piece {what:?}")))?;
                // AP writes uppercase piece kinds for both hands.
                let piece = Piece::new(start.side_to_move(), piece.kind);
                places.push(format!("{piece}{sq}"));
                board.insert(sq, piece);
            }
            "move" => {
                let from = square(field(result, "from")?)?;
                let to = square(field(result, "to")?)?;
                let dir = dir_between(from, to)
                    .ok_or_else(|| Error::Data(format!("step {from} to {to} is not one square")))?;
                let piece = board
                    .get(&from)
                    .copied()
                    .ok_or_else(|| Error::Data(format!("nothing on {from} to move")))?;
                steps.push(format!("{piece}{from}{}", dir.letter()));
                board.remove(&from);
                board.insert(to, piece);
            }
            // Howdah applies the trap itself and accepts a missing token.
            "destroy" | "eog" | "winners" | "roll" | "announce" | "resigned" | "timeout" | "draw"
            | "drawagreed" => {}
            "" => return Err(Error::Data("a step has no type".into())),
            other => return Err(Error::Data(format!("unknown step type {other:?}"))),
        }
    }
    if !places.is_empty() && !steps.is_empty() {
        return Err(Error::Data("a ply mixes placements and steps".into()));
    }
    let tokens = if places.is_empty() { steps } else { places };
    Ok(tokens.join(" "))
}

fn dir_between(from: Square, to: Square) -> Option<Dir> {
    let file = to.file() as i8 - from.file() as i8;
    let rank = to.rank() as i8 - from.rank() as i8;
    match (file, rank) {
        (0, 1) => Some(Dir::N),
        (0, -1) => Some(Dir::S),
        (1, 0) => Some(Dir::E),
        (-1, 0) => Some(Dir::W),
        _ => None,
    }
}

fn external_result(game: &Value, state: &Value) -> Option<GameResult> {
    let winner = winner_color(game.get("winner").or_else(|| state.get("winner")))?;
    let kind = game.get("gameEndKind").and_then(Value::as_str).unwrap_or("");
    let reason = match kind {
        "resign" | "resigned" | "resignation" => WinReason::Resignation,
        "timeout" | "time" | "timeloss" => WinReason::Timeout,
        "abandon" | "abandoned" | "forfeit" => WinReason::Forfeit,
        _ => {
            let results = state["stack"].as_array()?.last()?["_results"].as_array()?;
            let has = |kind: &str| results.iter().any(|r| r["type"] == kind);
            if has("resigned") {
                WinReason::Resignation
            } else if has("timeout") {
                WinReason::Timeout
            }
            // A roll of one can leave a player with only pushes available.
            // Standard Arimaa would still allow a move in that position.
            else if has("eog") && strings(game.get("variants")).iter().any(|v| v == "dicey") {
                WinReason::Immobilization
            } else {
                return None;
            }
        }
    };
    Some(GameResult { winner, reason })
}

fn result_tag(winner: Color) -> &'static str {
    match winner {
        Color::Gold => "1-0",
        Color::Silver => "0-1",
    }
}

fn winner_color(value: Option<&Value>) -> Option<Color> {
    let list = value?.as_array()?;
    let players: Vec<u8> = list.iter().filter_map(Value::as_u64).map(|n| n as u8).collect();
    match players.as_slice() {
        [1] => Some(Color::Gold),
        [2] => Some(Color::Silver),
        _ => None,
    }
}

fn player_id(players: &[Value], index: usize) -> String {
    players.get(index).and_then(|p| p.get("id")).and_then(Value::as_str).unwrap_or("").to_string()
}

fn player_names(players: &[Value]) -> Result<(String, String), Error> {
    let name = |i: usize, side: &str| -> Result<String, Error> {
        players
            .get(i)
            .and_then(|p| p.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .ok_or_else(|| Error::Data(format!("the game has no {side} player")))
    };
    Ok((name(0, "gold")?, name(1, "silver")?))
}

fn state_of(game: &Value) -> Result<Value, Error> {
    match game.get("state") {
        Some(Value::String(text)) => {
            serde_json::from_str(text).map_err(|e| Error::Data(format!("the game state is not JSON: {e}")))
        }
        Some(value @ Value::Object(_)) => Ok(value.clone()),
        _ => Err(Error::Data("the game has no state".into())),
    }
}

fn board_of(frame: &Value) -> Result<Vec<(Square, Piece)>, Error> {
    board_of_value(frame.get("board").unwrap_or(&Value::Null))
}

fn board_of_value(board: &Value) -> Result<Vec<(Square, Piece)>, Error> {
    let cells = board
        .get("value")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::Data("a position has no board".into()))?;
    let mut pieces = Vec::with_capacity(cells.len());
    for cell in cells {
        let pair = cell.as_array().ok_or_else(|| Error::Data("a board cell is not a pair".into()))?;
        let sq = square(pair.first().and_then(Value::as_str).unwrap_or(""))?;
        let spec =
            pair.get(1).and_then(Value::as_array).ok_or_else(|| Error::Data(format!("{sq} has no piece")))?;
        let letter = spec.first().and_then(Value::as_str).unwrap_or("");
        let player =
            spec.get(1).and_then(Value::as_u64).ok_or_else(|| Error::Data(format!("{sq} has no owner")))?
                as u8;
        let proto = Piece::from_letter(letter.chars().next().unwrap_or('?'))
            .ok_or_else(|| Error::Data(format!("unknown piece {letter:?} on {sq}")))?;
        pieces.push((sq, Piece::new(player_color(player)?, proto.kind)));
    }
    Ok(pieces)
}

fn position_of(pieces: &[(Square, Piece)], side: Color) -> Result<howdah_arimaa::Position, Error> {
    howdah_arimaa::Position::from_pieces(side, pieces.iter().map(|(sq, piece)| (*piece, *sq)))
        .map_err(|e| Error::Data(e.to_string()))
}

fn player_color(player: u8) -> Result<Color, Error> {
    match player {
        1 => Ok(Color::Gold),
        2 => Ok(Color::Silver),
        other => Err(Error::Data(format!("player {other} is not gold or silver"))),
    }
}

fn flex_player(value: &Value, key: &str) -> Result<u8, Error> {
    match value.get(key) {
        Some(Value::Number(n)) => Ok(n.as_u64().unwrap_or(0) as u8),
        Some(Value::String(s)) => s.parse().map_err(|_| Error::Data(format!("player {s:?} is not a number"))),
        _ => Err(Error::Data(format!("missing {key}"))),
    }
}

fn square(text: &str) -> Result<Square, Error> {
    text.parse().map_err(|_| Error::Data(format!("invalid square {text:?}")))
}

fn field<'a>(value: &'a Value, key: &str) -> Result<&'a str, Error> {
    value.get(key).and_then(Value::as_str).ok_or_else(|| Error::Data(format!("a step has no {key}")))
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

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ratings::Ratings;
    use serde_json::json;

    fn game(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    fn replayed(text: &str) -> String {
        record_from_game(&game(text), &Ratings::default(), "play.abstractplay.com").unwrap()
    }

    #[test]
    fn a_standard_game_replays_its_setup() {
        let record = replayed(include_str!("../tests/fixtures/std-game.json"));
        assert!(record.contains("[Site \"play.abstractplay.com\"]"), "{record}");
        assert!(record.contains("[Gold \"Girolamo Cardano\"]"), "{record}");
        assert!(record.contains("[Silver \"ses747\"]"), "{record}");
        assert!(record.contains("Ee2"), "{record}");
        assert!(record.contains("[TimeControl \"5d/1d12h/5d\"]"), "{record}");
        assert!(record.contains("1g "), "{record}");
        // Still in the setups: silver has not placed.
        assert!(!record.contains("1s "), "{record}");
    }

    #[test]
    fn free_dicey_setups_round_trip_and_retain_times() {
        let mut g = json!({
            "variants":["free","dicey"],"players":[{"name":"A"},{"name":"B"}],
            "state":{"stack":[
                {"currplayer":1,"board":{"value":[]},"_timestamp":"2026-01-01T00:00:00Z"},
                {"currplayer":2,"board":{"value":[["a4",["R",1]],["c3",["D",1]]]},
                 "_results":[{"type":"place","what":"R","where":"a4"},{"type":"place","what":"D","where":"c3"}],
                 "_timestamp":"2026-01-01T00:12:00Z"},
                {"currplayer":1,"board":{"value":[["a4",["R",1]],["h5",["R",2]]]},
                 "_results":[{"type":"place","what":"R","where":"h5"},{"type":"destroy","where":"c3"},{"type":"roll"}],
                 "_timestamp":"2026-01-01T00:24:00Z","die":{"steps":1}},
                {"currplayer":2,"board":{"value":[["a5",["R",1]],["h5",["R",2]]]},
                 "_results":[{"type":"move","from":"a4","to":"a5"},{"type":"announce"},{"type":"roll"}],
                 "_timestamp":"2026-01-01T00:29:00Z","die":{"steps":3}}
            ]}
        });
        let p = played(&g).unwrap();
        assert_eq!(p.moves[1], "rh5");
        assert_eq!(p.step_limit, Some(3));
        assert_eq!(p.times[2], Some(Duration::from_secs(300)));
        let record = record_from_game(&g, &Ratings::default(), "play.abstractplay.com").unwrap();
        let parsed = GameRecord::parse(&record).unwrap();
        assert_eq!(parsed.tree.main_game().ply_count(), 3);
        assert!(parsed.tree.free_setup());
        g["variants"] = json!([]);
        assert!(played(&g).is_err());
    }

    #[test]
    fn standard_silver_placements_use_the_owner_even_for_uppercase_kinds() {
        let mut g = game(include_str!("../tests/fixtures/std-game.json"));
        let mut state = state_of(&g).unwrap();
        let places: Vec<_> = howdah_arimaa::starting_setup(Color::Silver).iter().map(|p|
            json!({"type":"place","what":p.piece.to_string().to_uppercase(),"where":p.square.to_string()})
        ).collect();
        state["stack"].as_array_mut().unwrap().push(json!({"currplayer":1,"_results":places}));
        g["state"] = state;
        let p = played(&g).unwrap();
        assert_eq!(p.side, Some(Color::Gold));
        assert!(p.moves[1].contains("ee7"));
    }

    #[test]
    fn a_rating_is_the_number_abstract_play_shows_for_these_variants() {
        let book = Ratings::parse(&json!({
            "highest": [{
                "user": "079d1f5f-e260-423d-b151-be95b152bf6d",
                "game": "arimaa (#setup)",
                "glicko": { "rating": 1600.0, "rd": 50.0, "ratingLow": 1500.4 }
            }]
        }));
        let record = record_from_game(
            &game(include_str!("../tests/fixtures/std-game.json")),
            &book,
            "play.abstractplay.com",
        )
        .unwrap();
        assert!(record.contains("[GoldRating \"1500 (50)\"]"), "{record}");
        assert!(record.contains("[SilverRating \"500 (350)\"]"), "{record}");
    }

    #[test]
    fn an_endless_endgame_replays_onto_the_servers_squares() {
        let record = replayed(include_str!("../tests/fixtures/eee-game.json"));
        assert!(record.contains("[Variant \"Endless Endgame\"]"), "{record}");
        assert!(record.contains("[Gold \"Heli\"]"), "{record}");
        assert!(record.contains("[Silver \"clyring\"]"), "{record}");
        assert!(record.contains("[Result \"0-1\"]"), "{record}");
        // The first step is a set-position move, after the setups Howdah always numbers.
        assert!(record.contains("[Position "), "{record}");
        assert!(record.contains("2g "), "{record}");
        let parsed = GameRecord::parse(&record).expect("the record loads");
        assert!(parsed.tree.main_game().ply_count() > 10);
        let played = played(&game(include_str!("../tests/fixtures/eee-game.json"))).unwrap();
        assert!(played.start.is_some());
        assert_eq!(played.start_move, 2);
        assert!(played.result.is_some());
        assert!(played.stack_len > played.moves.len());
    }
}
