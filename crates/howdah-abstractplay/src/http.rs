//! The JSON RPC client. Public queries need no token; authenticated ones
//! send the Cognito id token as a bearer token, which is what API
//! Gateway's Cognito authorizer checks.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::auth::{self, Tokens, token_expiry};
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
    // Refresh and logout serialize with one another across all clones.
    credentials: Arc<Mutex<Option<Credentials>>>,
    active: Arc<std::sync::atomic::AtomicBool>,
    ratings: Arc<Mutex<RatingCache>>,
    offers: Arc<Mutex<Option<(Instant, Value)>>>,
    active_directory: Arc<Mutex<Option<(Instant, Value)>>>,
    directory: Arc<Mutex<Option<(Instant, Value)>>>,
    recent: Arc<Mutex<Option<(Instant, Value)>>>,
    pub(crate) hub: Arc<crate::socket::Hub>,
}

struct Credentials {
    subject: String,
    id: String,
    refresh: Option<String>,
}

struct RatingCache {
    book: Ratings,
    until: Option<Instant>,
}

/// The result of signing in, minus the id token (that stays in the client).
#[derive(Clone)]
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
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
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
            credentials: Arc::new(Mutex::new(None)),
            active: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            ratings: Arc::new(Mutex::new(RatingCache { book: Ratings::default(), until: None })),
            offers: Arc::default(),
            active_directory: Arc::default(),
            directory: Arc::default(),
            recent: Arc::default(),
            hub: crate::socket::Hub::new(),
        })
    }

    pub fn site(&self) -> Site {
        self.site
    }

    pub fn signed_in(&self) -> bool {
        self.active.load(std::sync::atomic::Ordering::Acquire)
    }

    pub fn same_session(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.credentials, &other.credentials)
    }

    // AP limits full directory scans to 30/day and recent results to
    // 400/day. Never repeat either on the fast Arena table refresh.
    async fn cached_list(
        &self,
        cache: &Mutex<Option<(Instant, Value)>>,
        seconds: u64,
        query: &str,
        pars: Value,
    ) -> Result<Value, Error> {
        let mut slot = cache.lock().await;
        if let Some((until, value)) = slot.as_ref()
            && Instant::now() < *until
        {
            return Ok(value.clone());
        }
        let value = self.open(query, pars).await?;
        *slot = Some((Instant::now() + Duration::from_secs(seconds), value.clone()));
        Ok(value)
    }

    async fn directory(&self) -> Result<Value, Error> {
        let (all, active) = tokio::join!(
            self.cached_list(&self.directory, 3600, "user_names", json!({"all":true})),
            self.active_users(),
        );
        match (all, active) {
            (Ok(mut all), Ok(active)) => {
                // The normal query omits anyone offline for over 30 days.
                if let (Some(rows), Some(latest)) = (all.as_array_mut(), active.as_array()) {
                    let ids: std::collections::HashSet<_> =
                        latest.iter().filter_map(|p| p["id"].as_str()).collect();
                    rows.retain(|p| p["id"].as_str().is_none_or(|id| !ids.contains(id)));
                    rows.extend_from_slice(latest);
                }
                Ok(all)
            }
            (Ok(rows), _) | (_, Ok(rows)) => Ok(rows),
            (Err(e), _) => Err(e),
        }
    }

    async fn active_users(&self) -> Result<Value, Error> {
        self.cached_list(&self.active_directory, 300, "user_names", json!({})).await
    }

    /// A lightweight check for direct Arena invitations while elsewhere in Howdah.
    pub async fn arena_invitations(&self, me: &str) -> Result<Vec<String>, Error> {
        let tables = self.open("list_arena_tables", json!({"metaGame": META_GAME})).await?;
        Ok(lobby::parse_tables(&tables)?
            .into_iter()
            .filter(|t| {
                !t.open
                    && t.invite_id.as_deref() == Some(me)
                    && t.status == "waiting"
                    && !t.seats.iter().any(|id| id == me)
            })
            .map(|t| t.id)
            .collect())
    }

    /// An explicit Refresh should show newly posted offers and results
    /// immediately. The full historical directory keeps its hourly limit.
    pub async fn refresh_lists(&self) {
        *self.offers.lock().await = None;
        *self.active_directory.lock().await = None;
        *self.recent.lock().await = None;
    }

    /// The public lists for the homepage. A ratings failure leaves the
    /// lists in place and `ratings_known` false.
    pub async fn lobby(&self) -> Result<LobbySnapshot, Error> {
        let (challenges, current, recent, tables, users, book) = tokio::join!(
            self.cached_list(&self.offers, 210, "standing_challenges", json!({ "metaGame": META_GAME })),
            self.open("games", json!({ "metaGame": META_GAME, "type": "current" })),
            self.cached_list(&self.recent, 240, "recent_completed_games", json!({ "days": 21 })),
            self.open("list_arena_tables", json!({ "metaGame": META_GAME })),
            self.directory(),
            self.ratings_book(),
        );
        let users = users?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
        let mut snap = lobby::snapshot(&challenges?, &current?, &recent?, &tables?, &users, now)?;
        book.decorate(&mut snap, &lobby::name_ids(&users));
        snap.ratings_known = book.known();
        Ok(snap)
    }

    /// Only accept offers from the current lists. This also checks the
    /// variant and rating in native code, before sending a response.
    pub async fn can_accept(&self, id: &str, standing: bool) -> Result<(), Error> {
        let body = if standing {
            self.open("standing_challenges", json!({"metaGame":META_GAME})).await?
        } else {
            self.auth("me_dashboard", json!({})).await?
        };
        let list = if standing { &body } else { &body["challengesReceived"] };
        let offers = lobby::parse_challenges(list.as_array().map(Vec::as_slice).unwrap_or_default());
        let offer = offers
            .iter()
            .find(|c| c.id == id)
            .ok_or_else(|| Error::Data("That challenge is no longer available.".into()))?;
        if offer.rated && offer.variants.iter().any(|v| v == "free") {
            return Err(Error::Data("Free setup cannot be rated.".into()));
        }
        Ok(())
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
        let (body, book) = tokio::join!(self.load_raw(id), self.ratings_book());
        crate::play::playing_of(&body?, &book)
    }

    /// The private note and seats from the signed-in copy of a game.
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

    pub async fn logout(&self) -> Option<String> {
        self.active.store(false, std::sync::atomic::Ordering::Release);
        self.hub.stop();
        self.credentials.lock().await.take().and_then(|c| c.refresh)
    }

    pub async fn revoke(&self, refresh: &str) -> Result<(), Error> {
        auth::revoke(&self.http, refresh, self.site.client_id()).await
    }

    /// Reads and socket handshakes both need a current token, even if
    /// the only thing open is the lobby. Only one renewal can run.
    pub(crate) async fn id_token(&self) -> Result<String, Error> {
        let signed_out = || Error::Api("not signed in to Abstract Play".into());
        let mut guard = self.credentials.lock().await;
        let c = guard.as_mut().filter(|_| self.signed_in()).ok_or_else(signed_out)?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
        if token_expiry(&c.id).is_none_or(|exp| exp <= now + 120) {
            let refresh = c.refresh.as_deref().ok_or_else(|| Error::Api("Please log in again.".into()))?;
            let next = auth::refresh(&self.http, refresh, self.site.client_id()).await?;
            next.check_pool(self.site.pool_id())?;
            if next.user_id.as_deref() != Some(c.subject.as_str()) {
                return Err(Error::Api("The Abstract Play account changed. Please log in again.".into()));
            }
            if !self.signed_in() {
                return Err(signed_out());
            }
            c.id = next.id_token;
            c.refresh = next.refresh_token;
        }
        Ok(c.id.clone())
    }

    /// `me_dashboard`: the signed-in player's games and challenges.
    /// A list whose shape we don't recognise is empty, not an error, so a
    /// new field doesn't blank the homepage.
    pub async fn my_rows(&self) -> Result<MyRows, Error> {
        let body = self.auth("me_dashboard", json!({})).await?;
        let mut rows = dashboard(&body);
        self.ratings_book().await.fill_current(&mut rows.games);
        Ok(rows)
    }

    /// The Arimaa archive, requested on demand rather than on every lobby poll.
    pub async fn archive(&self) -> Result<Vec<crate::FinishedGame>, Error> {
        let (body, book) = tokio::join!(
            self.open("games", json!({"metaGame":META_GAME,"type":"completed"})),
            self.ratings_book()
        );
        let mut games = lobby::parse_recent(&body?)?;
        let ids = self.directory().await.map(|users| lobby::name_ids(&users)).unwrap_or_default();
        book.fill_finished(&mut games, &ids);
        Ok(games)
    }

    pub async fn table_ready(&self, id: &str, me: &str) -> Result<bool, Error> {
        let table = self.auth("get_arena_table", json!({"tableId":id})).await?;
        table["seats"]
            .as_array()
            .and_then(|list| list.iter().find(|p| p["userId"] == me))
            .and_then(|p| p["ready"].as_bool())
            .ok_or_else(|| Error::Data("Missing arena seat".into()))
    }

    /// Only the table and challenge actions offered by the lobby.
    pub async fn lobby_action(&self, action: &str, id: &str, standing: bool) -> Result<(), Error> {
        let table = json!({"tableId":id});
        if matches!(action, "join" | "ready") {
            let current = self.auth("get_arena_table", table.clone()).await?;
            validate_table(&current, id)?;
        }
        let (query, pars) = match action {
            "join" => ("join_arena_table", table),
            "leave" => ("leave_arena_table", table),
            "cancel" => ("cancel_arena_table", table),
            "ready" | "unready" => ("set_arena_ready", json!({"tableId":id,"ready":action=="ready"})),
            "withdraw" => {
                ("challenge_revoke", json!({"id":id,"metaGame":META_GAME,"standing":standing,"comment":""}))
            }
            _ => return Err(Error::Data("Unknown lobby action".into())),
        };
        self.auth(query, pars).await?;
        if action == "withdraw" && standing {
            *self.offers.lock().await = None;
        }
        if action == "join" {
            self.set_table_pin(Some(id.to_string()));
        }
        if matches!(action, "leave" | "cancel") {
            self.set_table_pin(None);
        }
        Ok(())
    }

    /// Sends a challenge or creates an arena table. `query` is
    /// `new_challenge` or `create_arena_table`.
    pub async fn challenge(&self, query: &str, pars: &Value) -> Result<Value, Error> {
        let result = self.auth(query, pars.clone()).await?;
        if query == "new_challenge" {
            *self.offers.lock().await = None;
        }
        Ok(result)
    }

    /// Accepts or declines a correspondence challenge (`challenge_response`).
    pub async fn respond_challenge(&self, id: &str, standing: bool, accept: bool) -> Result<(), Error> {
        if accept {
            self.can_accept(id, standing).await?;
        }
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
        if standing {
            *self.offers.lock().await = None;
        }
        Ok(())
    }

    /// The signed-in player's private note about `subject_id`. Empty when
    /// they have none. Notes about oneself are refused by the server.
    pub async fn player_note(&self, subject_id: &str) -> Result<String, Error> {
        let body = self.auth("get_player_note", json!({ "subjectId": subject_id })).await?;
        match body.get("note") {
            Some(Value::String(text)) => Ok(text.clone()),
            Some(Value::Null) => Ok(String::new()),
            _ => Err(Error::Data("Missing player note response.".into())),
        }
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

    /// Only a signed-in read can distinguish an empty note from a failed login.
    /// AP checks completed games too when cbit is zero.
    async fn load_game(&self, id: &str) -> Result<Value, Error> {
        let body = self.auth("get_game", json!({"metaGame":META_GAME, "id":id,"cbit":0})).await?;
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
        tokens.check_pool(self.site.pool_id())?;
        // Let AP validate the token and confirm the account before a board
        // can use it or the app can remember it.
        let profile =
            self.post(&self.auth_url, "me_profile", json!({}), Some(tokens.id_token.clone())).await?;
        let subject = confirm_profile(&profile, tokens.user_id.as_deref())?;
        let name = find_name(&profile).unwrap_or(tokens.username);
        *self.credentials.lock().await = Some(Credentials {
            subject: subject.into(),
            id: tokens.id_token,
            refresh: tokens.refresh_token.clone(),
        });
        self.active.store(true, std::sync::atomic::Ordering::Release);
        Ok(LoggedIn { name, user_id: tokens.user_id, refresh_token: tokens.refresh_token })
    }

    async fn open(&self, query: &str, pars: Value) -> Result<Value, Error> {
        self.post(&self.open_url.clone(), query, pars, None).await
    }

    async fn auth(&self, query: &str, pars: Value) -> Result<Value, Error> {
        let token = self.id_token().await?;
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
        if let Some(token) = bearer.as_deref() {
            request = request.bearer_auth(token);
        }
        let response = request.send().await.map_err(|e| Error::Network(e.to_string()))?;
        let status = response.status();
        let text = response.text().await.map_err(|e| Error::Network(e.to_string()))?;
        rpc_response(status, &text, bearer.as_deref())
    }
}

/// The authenticated route uses API Gateway's non-proxy Lambda integration.
/// AP can send its own statusCode and a JSON-encoded body inside the response.
/// Check both statuses. Public queries can return direct JSON.
fn rpc_response(status: reqwest::StatusCode, text: &str, bearer: Option<&str>) -> Result<Value, Error> {
    let invalid = || Error::Api("Abstract Play returned an invalid response.".into());
    let value: Value = serde_json::from_str(text).map_err(|_| invalid())?;
    let (ok, body) = if let Some(code) = value.get("statusCode") {
        let code = code.as_u64().filter(|code| (100..=599).contains(code)).ok_or_else(invalid)?;
        let body = match value.get("body").ok_or_else(invalid)? {
            Value::String(encoded) => serde_json::from_str(encoded).map_err(|_| invalid())?,
            decoded => decoded.clone(),
        };
        ((200..300).contains(&code), body)
    } else {
        (!lone_message_error(&value), value)
    };
    if !status.is_success() || !ok {
        // Never forward an arbitrary HTML/proxy response or an echoed JWT.
        let message = body
            .get("message")
            .and_then(Value::as_str)
            .filter(|s| {
                s.len() <= 512
                    && bearer.is_none_or(|token| !s.contains(token))
                    && !s.contains("eyJ")
                    && !s.to_lowercase().contains("bearer ")
            })
            .unwrap_or("Abstract Play could not complete the request.");
        return Err(Error::Api(message.to_owned()));
    }
    Ok(body)
}

fn confirm_profile<'a>(profile: &'a Value, expected: Option<&str>) -> Result<&'a str, Error> {
    let subject = profile["id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .ok_or_else(|| Error::Api("Abstract Play did not return an account profile.".into()))?;
    if Some(subject) != expected {
        return Err(Error::Api("The Abstract Play profile does not match the Cognito account.".into()));
    }
    Ok(subject)
}

/// The signed-in player's rows on the homepage.
#[derive(Clone, Debug, Default)]
pub struct MyRows {
    pub name: Option<String>,
    pub games: Vec<crate::lobby::CurrentGame>,
    pub challenges: Vec<crate::lobby::Challenge>,
}

fn dashboard(body: &Value) -> MyRows {
    let games = body
        .get("games")
        .or_else(|| body.get("activeGames"))
        .and_then(Value::as_array)
        .map(|list| lobby::parse_current(list))
        .unwrap_or_default();
    let mut challenges = Vec::new();
    for key in ["challengesReceived", "challengesIssued", "standingChallenges", "challenges"] {
        if let Some(list) = body.get(key).and_then(Value::as_array) {
            let mut parsed = lobby::parse_challenges(list);
            if key == "challengesReceived" || key == "challengesIssued" {
                for c in &mut parsed {
                    c.standing = false;
                }
            }
            challenges.extend(parsed);
        }
    }
    MyRows { name: find_name(body), games, challenges }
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

fn validate_table(table: &Value, id: &str) -> Result<(), Error> {
    if table["metaGame"] != META_GAME || table["tableId"] != id || !table["variants"].is_array() {
        return Err(Error::Data("This Arimaa table is no longer available.".into()));
    }
    if table["variants"].as_array().is_some_and(|v| v.iter().any(|item| item == "free")) {
        return Err(Error::Data("Free setup is correspondence only.".into()));
    }
    Ok(())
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

    // AP's frontend parses this Lambda result before reading profile data.
    fn envelope(code: u16, body: Value) -> String {
        json!({"statusCode": code, "body": body.to_string(), "headers": {"content-type": "application/json"}})
            .to_string()
    }

    #[test]
    fn a_wrapped_profile_confirms_only_the_expected_cognito_subject() {
        let payload = json!({"id": "ada-id", "name": "Ada", "activeGames": []});
        for raw in [envelope(200, payload.clone()), payload.to_string()] {
            let profile = rpc_response(reqwest::StatusCode::OK, &raw, Some("fake-token")).unwrap();
            assert_eq!(confirm_profile(&profile, Some("ada-id")).unwrap(), "ada-id");
            assert_eq!(find_name(&profile).as_deref(), Some("Ada"));
            assert!(confirm_profile(&profile, Some("different-id")).is_err());
            assert!(confirm_profile(&profile, None).is_err());
        }
        let empty = rpc_response(reqwest::StatusCode::OK, &envelope(200, json!({})), None).unwrap();
        assert!(confirm_profile(&empty, Some("ada-id")).is_err());
    }

    #[test]
    fn wrapped_rpc_lists_and_writes_are_unwrapped() {
        for payload in [
            json!([{"id":"a","name":"Ada"}]),
            json!({"games": [], "challengesReceived": []}),
            json!({"message": "Successfully added challenge"}),
        ] {
            let result = rpc_response(reqwest::StatusCode::OK, &envelope(200, payload.clone()), None);
            assert_eq!(result.unwrap(), payload);
        }
    }

    #[test]
    fn rpc_errors_check_both_statuses_and_never_expose_credentials() {
        use reqwest::StatusCode;
        let failure = envelope(400, json!({"message":"Not your turn"}));
        assert_eq!(rpc_response(StatusCode::OK, &failure, None).unwrap_err().to_string(), "Not your turn");
        let misleading = envelope(500, json!({"message":"Successfully added challenge"}));
        assert!(rpc_response(StatusCode::OK, &misleading, None).is_err());
        let success = envelope(200, json!({"id":"ada-id"}));
        assert!(rpc_response(StatusCode::FORBIDDEN, &success, None).is_err());
        let echoed = envelope(401, json!({"message":"Invalid credential: fake-token"}));
        let error = rpc_response(StatusCode::OK, &echoed, Some("fake-token")).unwrap_err();
        assert!(!error.to_string().contains("fake-token"));
        for malformed in [
            "not json",
            r#"{"statusCode":200,"body":"not json"}"#,
            r#"{"statusCode":"200","body":"{}"}"#,
            r#"{"statusCode":200}"#,
        ] {
            assert!(rpc_response(StatusCode::OK, malformed, None).is_err());
        }
    }

    #[test]
    fn recheck_arena_table_before_joining_or_readying() {
        let mut table = json!({"tableId":"a","metaGame":"arimaa","variants":[]});
        assert!(validate_table(&table, "a").is_ok());
        assert!(validate_table(&table, "b").is_err());
        table["variants"] = json!(["free", "dicey"]);
        assert!(validate_table(&table, "a").is_err());
    }

    #[test]
    fn dashboard_distinguishes_direct_and_standing_offers_and_zero_based_turns() {
        let seats = json!([{"id":"a","name":"Ada"},{"id":"b","name":"Bob"}]);
        let rows = dashboard(&json!({
            "games":[
                {"id":"g","players":seats,"toMove":"0"},
                {"id":"s","players":seats,"toMove":1,"playMode":"arena"},
                {"id":"end","players":seats,"toMove":""},
                {"id":"other","players":seats,"metaGame":"chess"}
            ],
            "challengesReceived":[{"id":"r","challenger":seats[0],"challengees":[seats[1]],"players":[seats[0]]}],
            "challengesIssued":[{"id":"i","challenger":seats[1],"challengees":[seats[0]]}],
            "standingChallenges":[{"id":"o","challenger":seats[1]}]
        }));
        assert_eq!(rows.games.len(), 2);
        assert_eq!(rows.games[0].gold_to_move, Some(true));
        assert_eq!(rows.games[1].gold_to_move, Some(false));
        assert!(rows.games[1].live);
        assert_eq!(rows.challenges.len(), 3);
        assert_eq!(rows.challenges[0].opponent_id.as_deref(), Some("b"));
        assert!(!rows.challenges[0].standing && !rows.challenges[1].standing);
        assert!(rows.challenges[2].standing);
    }

    #[tokio::test]
    async fn logout_invalidates_every_clone() {
        let client = Client::new().unwrap();
        let board = client.clone();
        *client.credentials.lock().await =
            Some(Credentials { subject: "Ada".into(), id: "test".into(), refresh: Some("saved".into()) });
        client.active.store(true, std::sync::atomic::Ordering::Release);
        assert!(board.signed_in());
        assert_eq!(client.logout().await.as_deref(), Some("saved"));
        assert!(!board.signed_in());
        assert!(board.id_token().await.is_err());
        assert!(board.credentials.lock().await.is_none());
        assert!(!board.same_session(&Client::on(Site::Dev).unwrap()));
    }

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
