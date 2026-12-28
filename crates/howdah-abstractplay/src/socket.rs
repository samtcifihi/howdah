//! The realtime channel.
//!
//! Abstract Play's websocket does not carry moves. A `game`, `chat`,
//! `arena_sync` or `arena_launch` message names a game, and the board
//! fetches it again. One connection is shared by every game this login
//! is sitting or holding a table in. `watchGames` is what keeps an arena
//! table from being abandoned (five minutes with no watcher).
//!
//! API Gateway drops a silent socket after ten minutes and a connection
//! after two hours. Presence is sent often enough to leave two minutes
//! before the idle timeout. Reconnects stay under the connect caps
//! (12 a minute, 80 an hour, 300 a day, per IP) with room for the
//! website on the same address: 6, 30 and 80. A live game spends that
//! budget quickly. With nothing live, a failed connect waits, instead of
//! trying again at once. No token waits fifteen seconds and does not
//! spend the budget.

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::Notify;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

use crate::META_GAME;
use crate::auth::{self, token_expiry};
use crate::http::Client;

/// API Gateway closes a socket that has been silent for this long.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// How often presence is sent. Two minutes short of [`IDLE_TIMEOUT`].
pub const KEEPALIVE: Duration = IDLE_TIMEOUT.saturating_sub(Duration::from_secs(2 * 60));
/// API Gateway ends a connection at two hours. Leave before that.
const SESSION_LIMIT: Duration = Duration::from_secs(110 * 60);
/// An arena table with no watcher is abandoned after this long.
pub const TABLE_TIMEOUT: Duration = Duration::from_secs(5 * 60);

const PER_MINUTE: usize = 6;
const PER_HOUR: usize = 30;
const PER_DAY: usize = 80;

/// How urgently a dropped socket should come back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    /// A live game is on. Spend the reconnect budget.
    Live,
    /// An arena table must be watched again before it is abandoned.
    Table,
    /// Correspondence only. Wait rather than retry at once.
    Quiet,
}

/// Connect attempts in the last day. The caps are below the server's,
/// so this process is not the whole of the IP's allowance.
#[derive(Clone, Debug, Default)]
pub struct ConnectBudget {
    at: Vec<Instant>,
}

impl ConnectBudget {
    pub fn record(&mut self, at: Instant) {
        let day = Duration::from_secs(24 * 60 * 60);
        self.at.retain(|t| at.saturating_duration_since(*t) < day);
        self.at.push(at);
    }

    /// The earliest `now` at which another connect is inside the caps.
    pub fn allowed_at(&self, now: Instant) -> Instant {
        let mut at = now;
        at = at.max(self.window(now, PER_MINUTE, Duration::from_secs(60)));
        at = at.max(self.window(now, PER_HOUR, Duration::from_secs(60 * 60)));
        at = at.max(self.window(now, PER_DAY, Duration::from_secs(24 * 60 * 60)));
        at
    }

    fn window(&self, now: Instant, cap: usize, window: Duration) -> Instant {
        let mut recent: Vec<Instant> =
            self.at.iter().copied().filter(|t| now.saturating_duration_since(*t) < window).collect();
        if recent.len() < cap {
            return now;
        }
        recent.sort();
        recent[recent.len() - cap] + window
    }
}

/// When to open the socket again. `failures` is how many attempts have
/// failed since the last session that stayed up; zero means immediately
/// (still subject to the budget).
pub fn connect_at(
    budget: &ConnectBudget,
    failed_at: Instant,
    failures: u32,
    pace: Pace,
    now: Instant,
) -> Instant {
    let earliest = budget.allowed_at(now).max(now);
    if failures == 0 {
        return earliest;
    }
    earliest.max(failed_at + reconnect_delay(failures, pace))
}

fn reconnect_delay(failures: u32, pace: Pace) -> Duration {
    match pace {
        Pace::Live => match failures {
            0 | 1 => Duration::from_secs(2),
            2 => Duration::from_secs(4),
            3 => Duration::from_secs(8),
            4 => Duration::from_secs(15),
            _ => Duration::from_secs(20),
        },
        // Two minutes inside the abandon window, so a retry still has a
        // minute to spare if it is slow to come up.
        Pace::Table => match failures {
            0 | 1 => Duration::from_secs(15),
            _ => TABLE_TIMEOUT.saturating_sub(Duration::from_secs(2 * 60)),
        },
        Pace::Quiet => match failures {
            0 | 1 => Duration::from_secs(15),
            2 => Duration::from_secs(2 * 60),
            _ => Duration::from_secs(10 * 60),
        },
    }
}

/// A message that means "look at this game again".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Incoming {
    Refresh(String),
}

/// `text` is one websocket message. Anything that isn't a game we watch
/// (presence, a different meta-game) is `None`.
pub fn parse_event(text: &str) -> Option<Incoming> {
    let value: Value = serde_json::from_str(text).ok()?;
    let verb = value.get("verb").and_then(Value::as_str)?;
    let payload = value.get("payload")?;
    let meta = payload.get("meta").or_else(|| payload.get("metaGame")).and_then(Value::as_str);
    if meta.is_some_and(|m| m != META_GAME) {
        return None;
    }
    let id = match verb {
        "game" | "chat" | "arena_sync" | "arena_launch" | "arena_table" => game_id(payload)?,
        _ => return None,
    };
    Some(Incoming::Refresh(id))
}

fn game_id(payload: &Value) -> Option<String> {
    ["id", "gameId", "tableId"].iter().find_map(|key| {
        payload.get(*key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
    })
}

pub fn subscribe_message(token: &str, ids: &[String]) -> String {
    json!({
        "action": "subscribe",
        "token": token,
        "invisible": false,
        "watchVersion": 1,
        "games": games_body(ids),
    })
    .to_string()
}

pub fn watch_message(ids: &[String]) -> String {
    json!({ "action": "watchGames", "games": games_body(ids) }).to_string()
}

pub fn presence_message() -> String {
    json!({ "action": "syncPresence" }).to_string()
}

fn games_body(ids: &[String]) -> Value {
    Value::Array(ids.iter().map(|id| json!({ "meta": META_GAME, "id": id })).collect())
}

fn encode_component(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub(crate) struct Hub {
    slots: Mutex<HashMap<String, Slot>>,
    /// The signed-in player's arena table, watched even with no board open
    /// so the server does not abandon it.
    pin: Mutex<Option<String>>,
    changed: Notify,
    connected: AtomicBool,
    started: Mutex<bool>,
}

#[derive(Default)]
struct Slot {
    live: bool,
    listeners: Vec<Weak<Notify>>,
}

struct Interest {
    ids: Vec<String>,
    pace: Pace,
    empty: bool,
}

impl Hub {
    pub(crate) fn new() -> Arc<Hub> {
        Arc::new(Hub {
            slots: Mutex::new(HashMap::new()),
            pin: Mutex::new(None),
            changed: Notify::new(),
            connected: AtomicBool::new(false),
            started: Mutex::new(false),
        })
    }

    pub(crate) fn poke(&self) {
        self.changed.notify_one();
    }

    fn interest(&self) -> Interest {
        let mut slots = lock(&self.slots);
        let mut ids = BTreeSet::new();
        let mut live = false;
        slots.retain(|id, slot| {
            slot.listeners.retain(|w| w.strong_count() > 0);
            if slot.listeners.is_empty() {
                return false;
            }
            ids.insert(id.clone());
            live |= slot.live;
            true
        });
        drop(slots);
        let mut table = false;
        if let Some(id) = lock(&self.pin).clone() {
            ids.insert(id);
            table = true;
        }
        let pace = if live {
            Pace::Live
        } else if table {
            Pace::Table
        } else {
            Pace::Quiet
        };
        let empty = ids.is_empty();
        Interest { ids: ids.into_iter().collect(), pace, empty }
    }

    fn notify_id(&self, id: &str) {
        let slots = lock(&self.slots);
        let Some(slot) = slots.get(id) else { return };
        for listener in &slot.listeners {
            if let Some(notify) = listener.upgrade() {
                notify.notify_one();
            }
        }
    }

    fn notify_all(&self) {
        let slots = lock(&self.slots);
        for slot in slots.values() {
            for listener in &slot.listeners {
                if let Some(notify) = listener.upgrade() {
                    notify.notify_one();
                }
            }
        }
    }
}

/// A game the socket is watching. Dropping it stops watching, unless
/// another seat or the pinned table still wants that id.
pub struct GameWatch {
    id: String,
    notify: Arc<Notify>,
    hub: Arc<Hub>,
}

impl GameWatch {
    /// Arena games reconnect faster. A correspondence game does not.
    pub fn set_live(&self, live: bool) {
        let mut slots = lock(&self.hub.slots);
        let Some(slot) = slots.get_mut(&self.id) else { return };
        if slot.live != live {
            slot.live = live;
            drop(slots);
            self.hub.changed.notify_one();
        }
    }

    /// Resolves when this game should be fetched again.
    pub async fn changed(&self) {
        self.notify.notified().await;
    }

    pub fn connected(&self) -> bool {
        self.hub.connected.load(Ordering::Relaxed)
    }
}

impl Drop for GameWatch {
    fn drop(&mut self) {
        let mut slots = lock(&self.hub.slots);
        if let Some(slot) = slots.get_mut(&self.id) {
            slot.listeners.retain(|w| w.upgrade().is_none_or(|n| !Arc::ptr_eq(&n, &self.notify)));
            if slot.listeners.is_empty() {
                slots.remove(&self.id);
            }
        }
        drop(slots);
        self.hub.changed.notify_one();
    }
}

impl Client {
    /// Watches `id` on the shared socket. `live` is the reconnect pace
    /// until [`GameWatch::set_live`] says otherwise.
    pub fn watch_game(&self, id: &str, live: bool) -> GameWatch {
        let id = id.trim().to_string();
        let notify = Arc::new(Notify::new());
        {
            let mut slots = lock(&self.hub.slots);
            let slot = slots.entry(id.clone()).or_default();
            slot.live |= live;
            slot.listeners.push(Arc::downgrade(&notify));
        }
        self.ensure_hub();
        self.hub.changed.notify_one();
        GameWatch { id, notify, hub: Arc::clone(&self.hub) }
    }

    /// The arena table this login is sitting, or none. Replaces the previous pin.
    pub fn set_table_pin(&self, id: Option<String>) {
        let id = id.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let mut pin = lock(&self.hub.pin);
        if *pin == id {
            return;
        }
        *pin = id;
        drop(pin);
        self.ensure_hub();
        self.hub.changed.notify_one();
    }

    fn ensure_hub(&self) {
        let mut started = lock(&self.hub.started);
        if *started {
            return;
        }
        *started = true;
        drop(started);
        let client = self.clone();
        tokio::spawn(async move { client.run_socket().await });
    }

    async fn run_socket(self) {
        let mut failures = 0u32;
        let mut failed_at = Instant::now();
        let mut budget = ConnectBudget::default();
        loop {
            self.wait_until_wanted().await;
            self.wait_for_turn(&budget, failures, failed_at).await;
            if self.hub.interest().empty {
                continue;
            }
            let Some(token) = self.socket_token().await else {
                // Not a connect attempt: the caps are for handshakes, and
                // a signed-out client has nothing to present.
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(15)) => {}
                    _ = self.hub.changed.notified() => {}
                }
                continue;
            };
            budget.record(Instant::now());
            match self.session(&token).await {
                Ok(()) => failures = 0,
                Err(()) => {
                    failures = failures.saturating_add(1);
                    failed_at = Instant::now();
                }
            }
        }
    }

    async fn wait_until_wanted(&self) {
        loop {
            if !self.hub.interest().empty {
                return;
            }
            self.hub.changed.notified().await;
        }
    }

    async fn wait_for_turn(&self, budget: &ConnectBudget, failures: u32, failed_at: Instant) {
        loop {
            let interest = self.hub.interest();
            if interest.empty {
                return;
            }
            let now = Instant::now();
            let when = connect_at(budget, failed_at, failures, interest.pace, now);
            let delay = when.saturating_duration_since(now);
            if delay.is_zero() {
                return;
            }
            tokio::select! {
                _ = tokio::time::sleep(delay) => return,
                _ = self.hub.changed.notified() => {}
            }
        }
    }

    /// The id token, refreshed when it is close to expiry. `None` when
    /// signed out, or when the refresh failed.
    async fn socket_token(&self) -> Option<String> {
        let current = self.token.lock().await.clone()?;
        if token_usable(&current) {
            return Some(current);
        }
        let refresh = self.refresh.lock().await.clone()?;
        let tokens = auth::refresh(&self.http, &refresh, self.site.client_id()).await.ok()?;
        *self.token.lock().await = Some(tokens.id_token.clone());
        if tokens.refresh_token.is_some() {
            *self.refresh.lock().await = tokens.refresh_token;
        }
        Some(tokens.id_token)
    }

    async fn session(&self, token: &str) -> Result<(), ()> {
        let url = format!("{}?token={}", self.site.ws_url(), encode_component(token));
        let (mut socket, _) = connect_async(&url).await.map_err(|_| ())?;
        self.hub.connected.store(true, Ordering::Relaxed);
        let _clear = ClearConnected(&self.hub.connected);
        let interest = self.hub.interest();
        if interest.empty {
            return Ok(());
        }
        send_text(&mut socket, subscribe_message(token, &interest.ids)).await?;
        self.hub.notify_all();
        let mut sent = interest.ids;
        let mut keepalive = tokio::time::interval(KEEPALIVE);
        keepalive.tick().await;
        let limit = tokio::time::sleep(SESSION_LIMIT);
        tokio::pin!(limit);
        loop {
            tokio::select! {
                _ = &mut limit => return Ok(()),
                _ = keepalive.tick() => {
                    send_text(&mut socket, presence_message()).await?;
                    let ids = self.hub.interest().ids;
                    if ids.is_empty() {
                        return Ok(());
                    }
                    send_text(&mut socket, watch_message(&ids)).await?;
                    sent = ids;
                }
                _ = self.hub.changed.notified() => {
                    if self.token.lock().await.is_none() {
                        return Err(());
                    }
                    let ids = self.hub.interest().ids;
                    if ids.is_empty() {
                        return Ok(());
                    }
                    if ids != sent {
                        send_text(&mut socket, watch_message(&ids)).await?;
                        sent = ids;
                    }
                }
                message = socket.next() => {
                    match message {
                        Some(Ok(Message::Text(text))) => {
                            if let Some(Incoming::Refresh(id)) = parse_event(text.as_str()) {
                                self.hub.notify_id(&id);
                            }
                        }
                        Some(Ok(Message::Binary(bytes))) => {
                            if let Ok(text) = std::str::from_utf8(&bytes)
                                && let Some(Incoming::Refresh(id)) = parse_event(text)
                            {
                                self.hub.notify_id(&id);
                            }
                        }
                        Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return Err(()),
                        Some(Ok(_)) => {}
                    }
                }
            }
        }
    }
}

struct ClearConnected<'a>(&'a AtomicBool);

impl Drop for ClearConnected<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

async fn send_text<S>(socket: &mut S, text: String) -> Result<(), ()>
where
    S: futures_util::Sink<Message> + Unpin,
{
    socket.send(Message::Text(text.into())).await.map_err(|_| ())
}

fn token_usable(token: &str) -> bool {
    match token_expiry(token) {
        Some(exp) => {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
            exp > now + 120
        }
        // No expiry we can read: try the token rather than dropping the socket.
        None => true,
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keepalive_leaves_a_minute_before_the_idle_timeout() {
        assert!(KEEPALIVE + Duration::from_secs(60) <= IDLE_TIMEOUT);
    }

    #[test]
    fn a_live_game_reconnects_quickly_until_the_minute_is_spent() {
        let mut budget = ConnectBudget::default();
        let start = Instant::now();
        for _ in 0..PER_MINUTE {
            budget.record(start);
        }
        let next = connect_at(&budget, start, 1, Pace::Live, start);
        assert!(next >= start + Duration::from_secs(60));
    }

    #[test]
    fn nothing_live_waits_instead_of_retrying() {
        let budget = ConnectBudget::default();
        let now = Instant::now();
        assert_eq!(
            connect_at(&budget, now, 1, Pace::Quiet, now).duration_since(now),
            Duration::from_secs(15)
        );
        assert_eq!(
            connect_at(&budget, now, 3, Pace::Quiet, now).duration_since(now),
            Duration::from_secs(600)
        );
    }

    #[test]
    fn a_table_is_watched_again_before_it_would_be_abandoned() {
        let budget = ConnectBudget::default();
        let now = Instant::now();
        let delay = connect_at(&budget, now, 5, Pace::Table, now).duration_since(now);
        assert!(delay + Duration::from_secs(60) <= TABLE_TIMEOUT);
    }

    #[test]
    fn the_first_connect_does_not_wait() {
        let budget = ConnectBudget::default();
        let now = Instant::now();
        assert_eq!(connect_at(&budget, now, 0, Pace::Quiet, now), now);
    }

    #[test]
    fn game_messages_name_the_game_and_other_verbs_do_not() {
        let game = r#"{"verb":"game","payload":{"meta":"arimaa","id":"abc"}}"#;
        assert_eq!(parse_event(game), Some(Incoming::Refresh("abc".into())));
        let launch = r#"{"verb":"arena_launch","payload":{"metaGame":"arimaa","gameId":"abc"}}"#;
        assert_eq!(parse_event(launch), Some(Incoming::Refresh("abc".into())));
        let table = r#"{"verb":"arena_table","payload":{"tableId":"abc","metaGame":"arimaa"}}"#;
        assert_eq!(parse_event(table), Some(Incoming::Refresh("abc".into())));
        let chess = r#"{"verb":"game","payload":{"meta":"chess","id":"abc"}}"#;
        assert_eq!(parse_event(chess), None);
        let presence = r#"{"verb":"connections","payload":{"type":"snapshot"}}"#;
        assert_eq!(parse_event(presence), None);
    }

    #[test]
    fn subscribe_lists_the_games_and_the_token() {
        let value: Value = serde_json::from_str(&subscribe_message("tok", &["abc".into()])).unwrap();
        assert_eq!(value["action"], "subscribe");
        assert_eq!(value["token"], "tok");
        assert_eq!(value["watchVersion"], 1);
        assert_eq!(value["invisible"], false);
        assert_eq!(value["games"][0]["meta"], "arimaa");
        assert_eq!(value["games"][0]["id"], "abc");
        let watch: Value = serde_json::from_str(&watch_message(&["abc".into()])).unwrap();
        assert_eq!(watch["action"], "watchGames");
        let presence: Value = serde_json::from_str(&presence_message()).unwrap();
        assert_eq!(presence["action"], "syncPresence");
    }
}
