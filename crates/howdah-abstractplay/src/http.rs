//! The JSON RPC client. Public queries need no token; authenticated ones
//! send the Cognito id token as a bearer token, which is what API
//! Gateway's Cognito authorizer checks.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::auth::{self, Tokens};
use crate::error::Error;
use crate::lobby::{self, LobbySnapshot};
use crate::replay;
use crate::{API_ROOT, META_GAME};

const TIMEOUT: Duration = Duration::from_secs(45);

/// A handle on Abstract Play. Cheap to clone; the token is shared.
#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    open_url: String,
    auth_url: String,
    token: Arc<Mutex<Option<String>>>,
}

/// The result of signing in, minus the id token (that stays in the client).
#[derive(Clone, Debug)]
pub struct LoggedIn {
    /// A name to show. The dashboard's own name when it has one, otherwise
    /// the Cognito login name.
    pub name: String,
    pub refresh_token: Option<String>,
}

impl Client {
    pub fn new() -> Result<Client, Error> {
        let http = reqwest::Client::builder()
            .user_agent("Howdah")
            .connect_timeout(Duration::from_secs(10))
            .timeout(TIMEOUT)
            .build()
            .map_err(|e| Error::Network(e.to_string()))?;
        Ok(Client {
            http,
            open_url: format!("{API_ROOT}query"),
            auth_url: format!("{API_ROOT}authQuery"),
            token: Arc::new(Mutex::new(None)),
        })
    }

    pub fn signed_in(&self) -> bool {
        self.token.try_lock().ok().and_then(|guard| guard.clone()).is_some()
    }

    /// The public lists for the homepage.
    pub async fn lobby(&self) -> Result<LobbySnapshot, Error> {
        let (challenges, current, recent, tables, users) = tokio::join!(
            self.open("standing_challenges", json!({ "metaGame": META_GAME })),
            self.open("games", json!({ "metaGame": META_GAME, "type": "current" })),
            self.open("recent_completed_games", json!({ "days": 21 })),
            self.open("list_arena_tables", json!({ "metaGame": META_GAME })),
            self.open("user_names", json!({})),
        );
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
        lobby::snapshot(&challenges?, &current?, &recent?, &tables?, &users?, now)
    }

    /// The record of one game. `completed` selects the finished copy; a
    /// game still in progress is `false`.
    pub async fn record(&self, id: &str, completed: bool) -> Result<String, Error> {
        let body = self
            .open(
                "get_game",
                json!({ "metaGame": META_GAME, "id": id, "cbit": if completed { 1 } else { 0 } }),
            )
            .await?;
        let game = body.get("game").unwrap_or(&body);
        replay::record_from_game(game)
    }

    /// Signs in. The password is not kept; `LoggedIn::refresh_token` is
    /// what a remembered login stores.
    pub async fn login(&self, username: &str, password: &str) -> Result<LoggedIn, Error> {
        let tokens = auth::login(&self.http, username, password).await?;
        self.finish(tokens).await
    }

    /// Signs back in with a stored refresh token.
    pub async fn resume(&self, refresh_token: &str) -> Result<LoggedIn, Error> {
        let tokens = auth::refresh(&self.http, refresh_token).await?;
        self.finish(tokens).await
    }

    pub async fn logout(&self) {
        *self.token.lock().await = None;
    }

    /// `me_dashboard`: the signed-in player's games and challenges.
    /// A list whose shape we don't recognise is empty, not an error, so a
    /// new field doesn't blank the homepage.
    pub async fn my_rows(&self) -> Result<MyRows, Error> {
        let body = self.auth("me_dashboard", json!({})).await?;
        let name = find_name(&body);
        let games = match body.get("activeGames") {
            Some(Value::Array(list)) => rows_current(list),
            _ => Vec::new(),
        };
        let challenges = match body.get("challenges") {
            Some(Value::Array(list)) => rows_challenges(list),
            _ => Vec::new(),
        };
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

    async fn finish(&self, tokens: Tokens) -> Result<LoggedIn, Error> {
        *self.token.lock().await = Some(tokens.id_token);
        let name = self.me_name().await.unwrap_or(tokens.username);
        Ok(LoggedIn { name, refresh_token: tokens.refresh_token })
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
}
