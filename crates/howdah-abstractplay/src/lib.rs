//! Client for Arimaa on [Abstract Play](https://play.abstractplay.com).
//!
//! Abstract Play's API is a JSON RPC: `POST` a `{ "query", "pars" }`
//! document to the public `query` route, or to `authQuery` with a Cognito
//! token. This crate speaks that for the `arimaa` meta-game only. It has
//! no UI dependencies.
//!
//! The server is the authority for a game played there. [`replay`] turns a
//! fetched game into a Howdah record by replaying the server's step list,
//! so a board can show it. [`play`] is the same game as a seat: the moves
//! to show, and [`move_for_server`] for the notation a submitted move uses.
//! The app follows the game and sends the moves. A websocket says when
//! to fetch again; the move itself still arrives by `get_game`.
//!
//! Ratings come from the daily statistics file ([`ratings`]), not from a
//! query. Production and the dev server are the same shape of API with
//! different hosts; [`Site`] picks one.
//!
//! Requests are not spaced: this is an API sized for the site's own
//! client, and one lobby refresh is a handful of calls. Nothing here is
//! called from CI.

mod auth;
mod challenge;
mod clock;
mod error;
mod http;
mod lobby;
mod play;
mod ratings;
mod replay;
mod socket;

pub use auth::{Tokens, login, refresh};
pub use challenge::{
    ChallengeDraft, ChallengeRequest, NOTES_MAX, PRESETS, Preset, Seating, SetupChoice, draft_from_preset,
    note_units, request,
};
pub use clock::{format_clock, format_hours, format_remaining};
pub use error::Error;
pub use http::{Client, GameNotes, LoggedIn, MyRows, Site};
pub use lobby::{
    Challenge, CurrentGame, DirectoryPlayer, FinishedGame, LiveTable, LobbySnapshot, OnlinePlayer, Seat,
    variant_label,
};
pub use play::{CHAT_MAX, ChatComment, Playing, move_for_server, playing_of};
pub use ratings::{RATINGS_URL, Ratings, rating_pool};
pub use replay::{Played, played, record_from_game};
pub use socket::GameWatch;

/// Abstract Play's production API, the same one the website uses.
pub const API_ROOT: &str = "https://7n1lziet28.execute-api.us-east-1.amazonaws.com/prod/";

/// The dev server's API (`play.dev.abstractplay.com`).
pub const DEV_API_ROOT: &str = "https://alyhqu85me.execute-api.us-east-1.amazonaws.com/dev/";

/// Cognito user pool and app client of `play.abstractplay.com`.
pub const COGNITO_REGION: &str = "us-east-1";
pub const COGNITO_POOL_ID: &str = "us-east-1_YCjgSZHJm";
pub const COGNITO_CLIENT_ID: &str = "2isan3ctk1aabt2v6r6aptlpg";

/// Cognito user pool and app client of `play.dev.abstractplay.com`.
pub const DEV_COGNITO_POOL_ID: &str = "us-east-1_2zrzbEjoU";
pub const DEV_COGNITO_CLIENT_ID: &str = "14mpql1tmvntup4p2anm4jt782";

/// The meta-game this crate asks for. Howdah does not offer Abstract
/// Play's other games.
pub const META_GAME: &str = "arimaa";

/// Discord entry the site itself links to (it stays valid if the invite
/// behind it changes).
pub const DISCORD_URL: &str = "https://discord.abstractplay.com/";

/// How recently `lastSeen` must be for a player to count as online.
/// Abstract Play's own presence is a websocket; this is the poll stand-in.
pub const ONLINE_WINDOW_MS: i64 = 10 * 60 * 1000;

/// Opponent suggestions: seen in this long, or in a game we can see.
pub const SUGGEST_WINDOW_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// A private player note, in UTF-8 bytes. The server counts the same way
/// (`Buffer.byteLength`) and refuses anything longer.
pub const PLAYER_NOTE_MAX_BYTES: usize = 2000;
