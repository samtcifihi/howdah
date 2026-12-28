//! The JSON RPC client. Public queries need no token; authenticated ones
//! send the Cognito id token as a bearer token, which is what API
//! Gateway's Cognito authorizer checks.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::auth::{self, Tokens};
use crate::error::Error;
use crate::lobby::{self, LobbySnapshot};
use crate::ratings::{self, Ratings};
use crate::replay;
use crate::{API_ROOT, DEV_API_ROOT, DEV_COGNITO_CLIENT_ID, DEV_COGNITO_POOL_ID, META_GAME};

const TIMEOUT: Duration = Duration::from_secs(45);

/// Which Abstract Play server a client talks to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Site {
    Production,
    /// `play.dev.abstractplay.com`.
    Dev,
}

impl Site {
    pub fn api_root(self) -> &'static str {
        match self {
            Site::Production => API_ROOT,
            Site::Dev => DEV_API_ROOT,
        }
    }

    pub fn pool_id(self) -> &'static str {
        match self {
            Site::Production => crate::COGNITO_POOL_ID,
            Site::Dev => DEV_COGNITO_POOL_ID,
        }
    }

    pub fn client_id(self) -> &'static str {
        match self {
            Site::Production => crate::COGNITO_CLIENT_ID,
            Site::Dev => DEV_COGNITO_CLIENT_ID,
        }
    }

    /// The `Site` tag of a record fetched from this server.
    pub fn record_site(self) -> &'static str {
        match self {
            Site::Production => "play.abstractplay.com",
            Site::Dev => "play.dev.abstractplay.com",
        }
    }

    /// The websocket the website uses for this server.
    pub fn ws_url(self) -> &'static str {
        match self {
            Site::Production => "wss://2ce8ziwh86.execute-api.us-east-1.amazonaws.com/prod",
            Site::Dev => "wss://qwmw4fb0l6.execute-api.us-east-1.amazonaws.com/dev",
        }
    }
}

/// A handle on Abstract Play. Cheap to clone; the token and the ratings
/// cache are shared.
#[derive(Clone)]
pub struct Client {
    pub(crate) http: reqwest::Client,
    pub(crate) site: Site,
    open_url: String,
    auth_url: String,
    pub(crate) token: Arc<Mutex<Option<String>>>,
    /// Kept in memory so the socket can renew an id token. It is written
    /// to disk only when the user asks to be remembered, which the app
    /// decides.
    pub(crate) refresh: Arc<Mutex<Option<String>>>,
    ratings: Arc<Mutex<RatingCache>>,
    pub(crate) hub: Arc<crate::socket::Hub>,
}

struct RatingCache {
    book: Ratings,
    until: Option<Instant>,
}

/// The result of signing in, minus the id token (that stays in the client).
#[derive(Clone, Debug)]
pub struct LoggedIn {
    /// A name to show. The dashboard's own name when it has one, otherwise
    /// the Cognito login name.
    pub name: String,
    /// Cognito `sub`, which is a player's id on a game. Absent when the
    /// token has none; seating then falls back to the name.
    pub user_id: Option<String>,
    pub refresh_token: Option<String>,
}

/// A game's private note, and who is sitting, so a board can edit both.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameNotes {
    pub note: String,
    pub gold: String,
    pub silver: String,
    pub gold_id: String,
    pub silver_id: String,
}

impl Client {
    /// A client for the production server.
    pub fn new() -> Result<Client, Error> {
        Self::on(Site::Production)
    }

    pub fn on(site: Site) -> Result<Client, Error> {
        let http = reqwest::Client::builder()
            .user_agent("Howdah")
            .connect_timeout(Duration::from_secs(10))
            .timeout(TIMEOUT)
            .build()
            .map_err(|e| Error::Network(e.to_string()))?;
        let root = site.api_root();
        Ok(Client {
            http,
            site,
            open_url: format!("{root}query"),
            auth_url: format!("{root}authQuery"),
            token: Arc::new(Mutex::new(None)),
            refresh: Arc::new(Mutex::new(None)),
            ratings: Arc::new(Mutex::new(RatingCache { book: Ratings::default(), until: None })),
            hub: crate::socket::Hub::new(),
        })
    }

    pub fn site(&self) -> Site {
        self.site
    }

    pub fn signed_in(&self) -> bool {
        self.token.try_lock().ok().and_then(|guard| guard.clone()).is_some()
    }

    /// The public lists for the homepage. A ratings failure leaves the
    /// lists in place and `ratings_known` false.
    pub async fn lobby(&self) -> Result<LobbySnapshot, Error> {
        let (challenges, current, recent, tables, users, book) = tokio::join!(
            self.open("standing_challenges", json!({ "metaGame": META_GAME })),
            self.open("games", json!({ "metaGame": META_GAME, "type": "current" })),
            self.open("recent_completed_games", json!({ "days": 21 })),
            self.open("list_arena_tables", json!({ "metaGame": META_GAME })),
            self.open("user_names", json!({})),
            self.ratings_book(),
        );
        let users = users?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
        let mut snap = lobby::snapshot(&challenges?, &current?, &recent?, &tables?, &users, now)?;
        book.decorate(&mut snap, &lobby::name_ids(&users));
        snap.ratings_known = book.known();
        Ok(snap)
    }

    /// The record of one game. `completed` selects the finished copy; a
    /// game still in progress is `false`.
    pub async fn record(&self, id: &str, completed: bool) -> Result<String, Error> {
        let pars = json!({ "metaGame": META_GAME, "id": id, "cbit": if completed { 1 } else { 0 } });
        let (body, book) = tokio::join!(self.open("get_game", pars), self.ratings_book());
        let body = body?;
        let game = body.get("game").unwrap_or(&body);
        replay::record_from_game(game, &book, self.site.record_site())
    }

    /// The game as a seat sees it: moves, clocks, comments and whether it
    /// has ended. The authenticated document is preferred, because comments
    /// and the private note ride on it.
    pub async fn playing(&self, id: &str) -> Result<crate::play::Playing, Error> {
        let (body, book) = tokio::join!(self.load_raw(id), async { self.ratings_book().await });
        crate::play::playing_of(&body?, &book)
    }

    /// The note on a game, and the two seats. Tries the signed-in copy
    /// first (that is the one that carries the note), then the public
    /// copy, for a game in progress and then a finished one.
    pub async fn game_notes(&self, id: &str) -> Result<GameNotes, Error> {
        let game = self.load_game(id).await?;
        let players = game.get("players").and_then(Value::as_array);
        let field = |index: usize, key: &str| -> String {
            players
                .and_then(|list| list.get(index))
                .and_then(|player| player.get(key))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        Ok(GameNotes {
            note: game.get("note").and_then(Value::as_str).unwrap_or("").to_string(),
            gold: field(0, "name"),
            silver: field(1, "name"),
            gold_id: field(0, "id"),
            silver_id: field(1, "id"),
        })
    }

    /// Saves the signed-in player's note on a game. The website shows a
    /// small counter, but the server does not enforce it, so this doesn't
    /// either. An empty note clears it.
    pub async fn set_game_note(&self, id: &str, note: &str) -> Result<(), Error> {
        self.auth("update_note", json!({ "gameId": id, "note": note })).await?;
        Ok(())
    }

    /// Signs in. The password is not kept; `LoggedIn::refresh_token` is
    /// what a remembered login stores.
    pub async fn login(&self, username: &str, password: &str) -> Result<LoggedIn, Error> {
        let tokens =
            auth::login(&self.http, username, password, self.site.pool_id(), self.site.client_id()).await?;
        self.finish(tokens).await
    }

    /// Signs back in with a stored refresh token.
    pub async fn resume(&self, refresh_token: &str) -> Result<LoggedIn, Error> {
        let tokens = auth::refresh(&self.http, refresh_token, self.site.client_id()).await?;
        self.finish(tokens).await
    }

    pub async fn logout(&self) {
        *self.token.lock().await = None;
        *self.refresh.lock().await = None;
        self.hub.poke();
    }

    /// `me_dashboard`: the signed-in player's games and challenges.
    /// A list whose shape we don't recognise is empty, not an error, so a
    /// new field doesn't blank the homepage.
    pub async fn my_rows(&self) -> Result<MyRows, Error> {
        let body = self.auth("me_dashboard", json!({})).await?;
        let name = find_name(&body);
        let mut games = match body.get("activeGames") {
            Some(Value::Array(list)) => rows_current(list),
            _ => Vec::new(),
        };
        let challenges = match body.get("challenges") {
            Some(Value::Array(list)) => rows_challenges(list),
            _ => Vec::new(),
        };
        let book = self.ratings_book().await;
        book.fill_current(&mut games);
        Ok(MyRows { name, games, challenges })
    }

    /// Sends a challenge or creates an arena table. `query` is
    /// `new_challenge` or `create_arena_table`.
    pub async fn challenge(&self, query: &str, pars: &Value) -> Result<Value, Error> {
        self.auth(query, pars.clone()).await
    }

    /// Accepts or declines a correspondence challenge (`challenge_response`).
    pub async fn respond_challenge(&self, id: &str, standing: bool, accept: bool) -> Result<(), Error> {
        self.auth(
            "challenge_response",
            json!({
                "response": accept,
                "id": id,
                "standing": standing,
                "metaGame": META_GAME,
                "comment": "",
            }),
        )
        .await?;
        Ok(())
    }

    /// The signed-in player's private note about `subject_id`. Empty when
    /// they have none. Notes about oneself are refused by the server.
    pub async fn player_note(&self, subject_id: &str) -> Result<String, Error> {
        let body = self.auth("get_player_note", json!({ "subjectId": subject_id })).await?;
        Ok(body.get("note").and_then(Value::as_str).unwrap_or("").to_string())
    }

    /// Saves or, with an empty note, clears that note. The limit is
    /// [`crate::PLAYER_NOTE_MAX_BYTES`] UTF-8 bytes.
    pub async fn set_player_note(&self, subject_id: &str, note: &str) -> Result<(), Error> {
        if note.len() > crate::PLAYER_NOTE_MAX_BYTES {
            return Err(Error::Data(format!(
                "a player note is at most {} bytes",
                crate::PLAYER_NOTE_MAX_BYTES
            )));
        }
        self.auth("update_player_note", json!({ "subjectId": subject_id, "note": note })).await?;
        Ok(())
    }

    /// Sends a move. Arena games go to `submit_arena_move`; correspondence
    /// to `submit_move` with `moveNumber` (the stack length before the
    /// move). `movement` is [`crate::move_for_server`], or `resign`.
    pub async fn submit_turn(
        &self,
        id: &str,
        movement: &str,
        move_number: usize,
        arena: bool,
    ) -> Result<(), Error> {
        if arena {
            self.auth(
                "submit_arena_move",
                json!({ "metaGame": META_GAME, "id": id, "move": movement, "cbit": 0 }),
            )
            .await?;
        } else {
            self.auth(
                "submit_move",
                json!({
                    "id": id,
                    "metaGame": META_GAME,
                    "move": movement,
                    "draw": "",
                    "cbit": 0,
                    "moveNumber": move_number,
                }),
            )
            .await?;
        }
        Ok(())
    }

    /// Resigns. The result comes back on the next read of the game.
    pub async fn resign(&self, id: &str, move_number: usize, arena: bool) -> Result<(), Error> {
        self.submit_turn(id, "resign", move_number, arena).await
    }

    /// Tells Abstract Play this board is up, so an arena countdown can
    /// start. Both seats must call it. A game that has already started,
    /// or a seat that isn't playing, comes back as an error and is the
    /// caller's to ignore.
    pub async fn arena_play_ready(&self, id: &str) -> Result<(), Error> {
        self.auth("arena_play_ready", json!({ "metaGame": META_GAME, "id": id })).await?;
        Ok(())
    }

    /// Withdraws this seat's ready ping. Closing the board during the
    /// arena countdown, before the clock is running, calls it.
    pub async fn arena_play_stand_down(&self, id: &str) -> Result<(), Error> {
        self.auth("arena_play_stand_down", json!({ "metaGame": META_GAME, "id": id })).await?;
        Ok(())
    }

    /// The arena table this login is sitting, if any. The id is the
    /// game's id once the table starts.
    pub async fn my_arena_table(&self) -> Result<Option<String>, Error> {
        let body = self.auth("get_my_arena_table", json!({})).await?;
        Ok(table_id(&body))
    }

    /// Sends a chat line. Longer than [`crate::CHAT_MAX`] UTF-16 code units
    /// is refused here; the server would cut it.
    pub async fn submit_comment(
        &self,
        id: &str,
        comment: &str,
        move_number: i64,
        players: &[(&str, &str)],
    ) -> Result<(), Error> {
        let comment = comment.trim();
        if comment.is_empty() {
            return Err(Error::Data("type a message first".into()));
        }
        if crate::note_units(comment) > crate::CHAT_MAX {
            return Err(Error::Data(format!("a chat message is at most {} characters", crate::CHAT_MAX)));
        }
        let players: Vec<Value> =
            players.iter().map(|(id, name)| json!({ "id": id, "name": name })).collect();
        self.auth(
            "submit_comment",
            json!({
                "id": id,
                "metaGame": META_GAME,
                "comment": comment,
                "moveNumber": move_number,
                "players": players,
            }),
        )
        .await?;
        Ok(())
    }

    async fn ratings_book(&self) -> Ratings {
        {
            let guard = self.ratings.lock().await;
            if guard.until.is_some_and(|until| Instant::now() < until) {
                return guard.book.clone();
            }
        }
        let fetched = self.fetch_ratings().await;
        let mut guard = self.ratings.lock().await;
        if guard.until.is_some_and(|until| Instant::now() < until) {
            return guard.book.clone();
        }
        match fetched {
            Ok(book) => {
                guard.until = Some(Instant::now() + Duration::from_secs(ratings::RATINGS_TTL_SECS));
                guard.book = book.clone();
                book
            }
            Err(_) => {
                guard.until = Some(Instant::now() + Duration::from_secs(ratings::RATINGS_RETRY_SECS));
                guard.book.clone()
            }
        }
    }

    async fn fetch_ratings(&self) -> Result<Ratings, Error> {
        let response =
            self.http.get(ratings::RATINGS_URL).send().await.map_err(|e| Error::Network(e.to_string()))?;
        let status = response.status();
        let text = response.text().await.map_err(|e| Error::Network(e.to_string()))?;
        if !status.is_success() {
            return Err(Error::Api(if text.is_empty() { status.to_string() } else { text }));
        }
        let value: Value = serde_json::from_str(&text).map_err(|e| Error::Data(e.to_string()))?;
        Ok(Ratings::parse(&value))
    }

    /// `get_game` for a note. The authenticated document is preferred,
    /// because the note is not on the public one.
    async fn load_game(&self, id: &str) -> Result<Value, Error> {
        let body = self.load_raw(id).await?;
        game_body(body).ok_or_else(|| Error::Data("the game was not found".into()))
    }

    /// `get_game`, keeping the top-level fields (comments sit beside `game`).
    async fn load_raw(&self, id: &str) -> Result<Value, Error> {
        let mut last = Error::Data("the game was not found".into());
        let signed_in = self.signed_in();
        for cbit in [0, 1] {
            let pars = json!({ "metaGame": META_GAME, "id": id, "cbit": cbit });
            let attempts = if signed_in { vec![true, false] } else { vec![false] };
            for authenticated in attempts {
                let result = if authenticated {
                    self.auth("get_game", pars.clone()).await
                } else {
                    self.open("get_game", pars.clone()).await
                };
                match result {
                    Ok(body) => {
                        if game_body(body.clone()).is_some() {
                            return Ok(body);
                        }
                    }
                    Err(e) => last = e,
                }
            }
        }
        Err(last)
    }

    async fn finish(&self, tokens: Tokens) -> Result<LoggedIn, Error> {
        *self.token.lock().await = Some(tokens.id_token);
        *self.refresh.lock().await = tokens.refresh_token.clone();
        let name = self.me_name().await.unwrap_or(tokens.username);
        Ok(LoggedIn { name, user_id: tokens.user_id, refresh_token: tokens.refresh_token })
    }

    async fn me_name(&self) -> Option<String> {
        let body = self.auth("me_profile", json!({})).await.ok()?;
        find_name(&body)
    }

    async fn open(&self, query: &str, pars: Value) -> Result<Value, Error> {
        self.post(&self.open_url.clone(), query, pars, None).await
    }

    async fn auth(&self, query: &str, pars: Value) -> Result<Value, Error> {
        let token = self
            .token
            .lock()
            .await
            .clone()
            .ok_or_else(|| Error::Api("not signed in to Abstract Play".into()))?;
        self.post(&self.auth_url.clone(), query, pars, Some(token)).await
    }

    async fn post(
        &self,
        url: &str,
        query: &str,
        pars: Value,
        bearer: Option<String>,
    ) -> Result<Value, Error> {
        let mut request = self.http.post(url).json(&json!({ "query": query, "pars": pars }));
        if let Some(token) = bearer {
            request = request.bearer_auth(token);
        }
        let response = request.send().await.map_err(|e| Error::Network(e.to_string()))?;
        let status = response.status();
        let text = response.text().await.map_err(|e| Error::Network(e.to_string()))?;
        let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if !status.is_success() || lone_message_error(&value) {
            let message = value.get("message").and_then(Value::as_str).unwrap_or(if text.is_empty() {
                status.as_str()
            } else {
                text.as_str()
            });
            return Err(Error::Api(message.to_string()));
        }
        Ok(value)
    }
}

/// The signed-in player's rows on the homepage.
#[derive(Clone, Debug, Default)]
pub struct MyRows {
    pub name: Option<String>,
    pub games: Vec<crate::lobby::CurrentGame>,
    pub challenges: Vec<crate::lobby::Challenge>,
}

fn rows_current(list: &[Value]) -> Vec<crate::lobby::CurrentGame> {
    lobby::snapshot(
        &json!([]),
        &Value::Array(list.to_vec()),
        &json!({ "items": [] }),
        &json!({ "tables": [] }),
        &json!([]),
        0,
    )
    .map(|snapshot| snapshot.current)
    .unwrap_or_default()
}

fn rows_challenges(list: &[Value]) -> Vec<crate::lobby::Challenge> {
    lobby::snapshot(
        &Value::Array(list.to_vec()),
        &json!([]),
        &json!({ "items": [] }),
        &json!({ "tables": [] }),
        &json!([]),
        0,
    )
    .map(|snapshot| snapshot.challenges)
    .unwrap_or_default()
}

fn game_body(body: Value) -> Option<Value> {
    let game = match body.get("game") {
        Some(game) if !game.is_null() => game.clone(),
        _ => body,
    };
    if game.get("players").is_some() || game.get("state").is_some() || game.get("id").is_some() {
        Some(game)
    } else {
        None
    }
}

/// A body whose only field is `message` is how the API reports a failure.
/// Writes that succeeded also answer with only a message, and that
/// message says so (`Successfully added challenge`).
fn lone_message_error(value: &Value) -> bool {
    let Some(message) =
        value.as_object().filter(|o| o.len() == 1).and_then(|o| o.get("message")).and_then(Value::as_str)
    else {
        return false;
    };
    !message.to_ascii_lowercase().contains("success")
}

fn table_id(body: &Value) -> Option<String> {
    let table = body.get("table").filter(|v| !v.is_null());
    let source = table.unwrap_or(body);
    ["tableId", "id", "gameId"].iter().find_map(|key| {
        source.get(*key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
    })
}

fn find_name(value: &Value) -> Option<String> {
    let direct = value.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    if let Some(name) = direct {
        return Some(name.to_string());
    }
    let object = value.as_object()?;
    for key in ["profile", "user", "me", "player", "settings"] {
        if let Some(name) = object.get(key).and_then(find_name) {
            return Some(name);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_success_message_is_not_read_as_an_error() {
        assert!(!lone_message_error(&json!({ "message": "Successfully added challenge" })));
        assert!(lone_message_error(&json!({ "message": "Unknown type undefined" })));
        assert!(!lone_message_error(&json!({ "games": [] })));
    }

    #[test]
    fn an_arena_table_id_comes_from_the_table() {
        assert_eq!(table_id(&json!({ "table": { "tableId": "abc" } })).as_deref(), Some("abc"));
        assert_eq!(table_id(&json!({ "table": null })), None);
        assert_eq!(table_id(&json!({ "gameId": "abc" })).as_deref(), Some("abc"));
    }
}
