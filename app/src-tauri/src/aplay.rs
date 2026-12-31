//! A seat at an Abstract Play game.
//!
//! The session is the same kind of match as an arimaa.com game: the user
//! is the human on their side, the opponent is remote, and a move they
//! commit stays outgoing until the server's list has it
//! ([`Session::outgoing_move`], [`Session::sync_remote`]). This task
//! fetches `get_game` when the shared websocket says the game changed,
//! and on a slow poll in case that connection drops. Arena games use
//! `submit_arena_move`; correspondence uses `submit_move`.
//!
//! Takebacks are not Abstract Play's teaching undo, so they are not asked.
//! Dicey and free-setup legality are the server's: a move it refuses comes
//! back as [`WatchView::refused`] and stays in the tree as a plan.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use howdah_abstractplay::{CHAT_MAX, Client, Playing, move_for_server, note_units, variant_label};
use howdah_arimaa::{Color, TimeControl, notation};
use tokio::sync::Notify;

use crate::abstractplay::ap_error;
use crate::backend::{emit, emit_moves};
use crate::dto::{ApiError, ChatLineView, WatchState, WatchView};
use crate::gameroom::{Target, WATCH_UPDATE};
use crate::session::{Player, RemoteClock, Session};

/// What [`Followed::resign`] and [`Followed::chat`] await.
pub type PlayFuture = Pin<Box<dyn Future<Output = Result<(), ApiError>> + Send>>;

/// The gameroom watch, or a seat at Abstract Play. Both speak
/// [`WatchView`] so the board's chat, clocks and resign are the same.
pub enum Followed {
    Room(crate::gameroom::Watch),
    Play(Seat),
}

impl Followed {
    pub fn view(&self) -> WatchView {
        match self {
            Followed::Room(watch) => watch.view(),
            Followed::Play(seat) => seat.view(),
        }
    }

    pub fn poke(&self) {
        match self {
            Followed::Room(watch) => watch.poke(),
            Followed::Play(seat) => seat.poke(),
        }
    }

    pub fn stop(&mut self) -> WatchView {
        match self {
            Followed::Room(watch) => watch.stop(),
            Followed::Play(seat) => seat.stop(),
        }
    }

    pub fn resign(&self) -> Result<PlayFuture, ApiError> {
        match self {
            Followed::Room(watch) => watch.resign().map(|fut| Box::pin(fut) as PlayFuture),
            Followed::Play(seat) => seat.resign(),
        }
    }

    pub fn chat(&self, text: &str) -> Result<PlayFuture, ApiError> {
        match self {
            Followed::Room(watch) => watch.chat(text).map(|fut| Box::pin(fut) as PlayFuture),
            Followed::Play(seat) => seat.chat(text),
        }
    }
}

/// One followed Abstract Play game.
pub struct Seat {
    view: Arc<Mutex<WatchView>>,
    task: Option<tauri::async_runtime::JoinHandle<()>>,
    sender: Option<tauri::async_runtime::JoinHandle<()>>,
    wake: Arc<Notify>,
    client: Client,
    id: String,
    seated: bool,
    snap: Arc<Mutex<Snap>>,
}

struct Snap {
    stack_len: usize,
    arena: bool,
    /// Arena, not over, and no moves yet: the countdown has not started
    /// (or has not been left). Closing the board withdraws the ready ping.
    launch: bool,
    chat_at: i64,
    players: [(String, String); 2],
}

impl Seat {
    pub fn view(&self) -> WatchView {
        lock(&self.view).clone()
    }

    pub fn belongs_to(&self, client: &Client) -> bool {
        self.client.same_session(client)
    }

    pub fn game_id(&self) -> String {
        lock(&self.view).gid.clone()
    }

    pub fn poke(&self) {
        self.wake.notify_one();
    }

    pub fn stop(&mut self) -> WatchView {
        self.stand_down();
        for task in [self.task.take(), self.sender.take()].into_iter().flatten() {
            task.abort();
        }
        let mut view = lock(&self.view);
        view.state = WatchState::Stopped;
        view.detail = None;
        view.chat_open = false;
        view.clone()
    }

    pub fn resign(&self) -> Result<PlayFuture, ApiError> {
        if !self.seated {
            return Err(ApiError::state("you're not playing this game"));
        }
        if lock(&self.view).state == WatchState::Ended {
            return Err(ApiError::state("the game is over"));
        }
        let client = self.client.clone();
        let id = self.id.clone();
        let snap = lock(&self.snap);
        let (stack_len, arena) = (snap.stack_len, snap.arena);
        Ok(Box::pin(async move { client.resign(&id, stack_len, arena).await.map_err(ap_error) }))
    }

    pub fn chat(&self, text: &str) -> Result<PlayFuture, ApiError> {
        if !lock(&self.view).chat_open {
            return Err(ApiError::state("the game's chat has closed"));
        }
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() {
            return Err(ApiError::illegal("type a message first"));
        }
        if note_units(&text) > CHAT_MAX {
            return Err(ApiError::illegal(format!("a chat message is at most {CHAT_MAX} characters")));
        }
        let client = self.client.clone();
        let id = self.id.clone();
        let snap = lock(&self.snap);
        let (chat_at, players) = (snap.chat_at, snap.players.clone());
        Ok(Box::pin(async move {
            client
                .submit_comment(
                    &id,
                    &text,
                    chat_at,
                    &[(&players[0].0, &players[0].1), (&players[1].0, &players[1].1)],
                )
                .await
                .map_err(ap_error)
        }))
    }

    /// Takes the ready ping back when the board goes away before the first
    /// move, so an arena countdown that has not started does not start.
    fn stand_down(&self) {
        if !self.seated {
            return;
        }
        let mut snap = lock(&self.snap);
        if !snap.launch {
            return;
        }
        snap.launch = false;
        let client = self.client.clone();
        let id = self.id.clone();
        drop(snap);
        if tokio::runtime::Handle::try_current().is_err() {
            return;
        }
        tauri::async_runtime::spawn(async move {
            let _ = client.arena_play_stand_down(&id).await;
        });
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        self.stand_down();
        for task in [self.task.take(), self.sender.take()].into_iter().flatten() {
            task.abort();
        }
    }
}

/// Opens `id` in `target`'s session and follows it. The signed-in player
/// (`me_id`, else `me_name`) sits as the human when they are in the game;
/// otherwise the board watches.
pub async fn open(
    client: Client,
    id: &str,
    me_id: Option<&str>,
    me_name: Option<&str>,
    target: Target,
) -> Result<Seat, ApiError> {
    let id = id.trim();
    if id.is_empty() {
        return Err(ApiError::illegal("that game has no id"));
    }
    let game = client.playing(id).await.map_err(ap_error)?;
    if game.id.is_empty() {
        return Err(ApiError::state("Abstract Play returned a game with no id"));
    }
    let mine = seated(&game, me_id, me_name);
    let (generation, animation) = {
        let mut session = lock(&target.session);
        let generation = begin(&mut session, &client, &game, mine)?;
        let animation = apply(&mut session, generation, &game)?;
        (generation, animation)
    };
    emit_moves(&target.events, &lock(&target.session), animation.earlier, animation.animation, None);
    target.controller.poke();

    let snap = Arc::new(Mutex::new(snap_of(&game)));
    let view = Arc::new(Mutex::new(watch_of(&game, mine)));
    emit(&target.events, WATCH_UPDATE, lock(&view).clone());
    let wake = Arc::new(Notify::new());
    let sender = mine.filter(|_| !game.over).map(|_| {
        let run = send_moves(
            target.clone(),
            generation,
            client.clone(),
            game.id.clone(),
            view.clone(),
            snap.clone(),
            wake.clone(),
        );
        tauri::async_runtime::spawn(run)
    });
    let task = {
        let run = follow(
            target,
            generation,
            client.clone(),
            game.id.clone(),
            view.clone(),
            snap.clone(),
            wake.clone(),
        );
        tauri::async_runtime::spawn(run)
    };
    wake.notify_one();
    Ok(Seat { view, task: Some(task), sender, wake, client, id: game.id, seated: mine.is_some(), snap })
}

fn seated(game: &Playing, me_id: Option<&str>, me_name: Option<&str>) -> Option<Color> {
    let id = me_id.map(str::trim).filter(|s| !s.is_empty());
    if let Some(id) = id {
        if id == game.gold_id {
            return Some(Color::Gold);
        }
        if id == game.silver_id {
            return Some(Color::Silver);
        }
        // An id that doesn't match is authoritative: don't guess by name.
        return None;
    }
    let name = me_name.map(str::trim).filter(|s| !s.is_empty()).map(|s| s.to_lowercase());
    let name = name.as_deref()?;
    if name == game.gold.to_lowercase() {
        Some(Color::Gold)
    } else if name == game.silver.to_lowercase() {
        Some(Color::Silver)
    } else {
        None
    }
}

/// Starts the match and returns its generation. The clock exists so the
/// server's remaining time can replace it; Abstract Play's own increment
/// is not applied locally.
fn begin(
    session: &mut Session,
    client: &Client,
    game: &Playing,
    mine: Option<Color>,
) -> Result<u64, ApiError> {
    let mut players =
        [Player::Remote { name: game.gold.clone() }, Player::Remote { name: game.silver.clone() }];
    if let Some(side) = mine {
        players[side.index()] = Player::Human;
    }
    let start = game
        .start
        .clone()
        .map(|position| howdah_arimaa::StartPosition { position, move_number: game.start_move.max(2) });
    let tc = "0/1d/100".parse::<TimeControl>().expect("0/1d/100").with_setup_minimum(Duration::ZERO);
    session.start_match_from(players, [Some(tc); 2], false, start.as_ref())?;
    if game.variants.iter().any(|v| v == "free") {
        session.enable_free_setup();
    }
    session.forbid_takeback_requests();
    let mut tags = vec![
        ("Site".into(), client.site().record_site().into()),
        ("GameId".into(), game.id.clone()),
        ("Gold".into(), game.gold.clone()),
        ("Silver".into(), game.silver.clone()),
        ("Rated".into(), if game.rated { "1" } else { "0" }.into()),
    ];
    if let Some(text) = &game.gold_rating {
        tags.push(("GoldRating".into(), text.clone()));
    }
    if let Some(text) = &game.silver_rating {
        tags.push(("SilverRating".into(), text.clone()));
    }
    if !game.variants.is_empty() {
        tags.push(("Variant".into(), variant_label(&game.variants)));
    }
    if !game.clock.is_empty() {
        tags.push(("TimeControl".into(), game.clock.clone()));
    }
    session.set_tags(tags);
    Ok(session.generation())
}

fn apply(
    session: &mut Session,
    generation: u64,
    game: &Playing,
) -> Result<crate::session::RemoteMoves, ApiError> {
    let animation = session.sync_remote(generation, &game.moves, game.times.last().copied().flatten())?;
    session.set_step_limit(game.step_limit);
    if !game.times.is_empty()
        && let Some(times) = game.times.iter().copied().collect::<Option<Vec<_>>>()
    {
        session.fill_move_times(generation, &times);
    }
    for (side, name, tag) in [(Color::Gold, &game.gold, "Gold"), (Color::Silver, &game.silver, "Silver")] {
        if session.set_remote_name(side, name) {
            session.set_tag(tag, name);
        }
    }
    // AP already deducted this turn's time from effectiveRemainingMs.
    // Howdah counts it from the original bank, so restore it exactly once.
    let mut reserves = game.reserves_ms;
    let elapsed = if game.clock_paused || game.over { 0 } else { game.turn_elapsed_ms };
    let mover = (game.moves.len()
        + usize::from(game.start.as_ref().is_some_and(|p| p.side_to_move() == Color::Silver)))
        % 2;
    // Windows' monotonic clock may not go back to the start of a postal turn.
    let elapsed = if Instant::now().checked_sub(millis(elapsed)).is_some() { elapsed } else { 0 };
    reserves[mover] = reserves[mover].saturating_add(elapsed);
    let _ = session.set_remote_clock(
        generation,
        RemoteClock {
            reserves: reserves.map(millis),
            turn_elapsed: millis(elapsed),
            game_elapsed: None,
            running: !game.over && !game.clock_paused,
            turn_started: None,
            game_started: None,
        },
    );
    if let Some(result) = game.result {
        session.finish_remote(generation, result, None)?;
    }
    Ok(animation)
}

fn millis(ms: i64) -> Duration {
    Duration::from_millis(u64::try_from(ms).unwrap_or(0))
}

fn snap_of(game: &Playing) -> Snap {
    Snap {
        stack_len: game.stack_len,
        arena: game.live,
        launch: game.live && !game.over && game.moves.is_empty(),
        chat_at: game.stack_len.saturating_sub(1) as i64,
        players: [(game.gold_id.clone(), game.gold.clone()), (game.silver_id.clone(), game.silver.clone())],
    }
}

fn watch_of(game: &Playing, mine: Option<Color>) -> WatchView {
    WatchView {
        gid: game.id.clone(),
        state: if game.over { WatchState::Ended } else { WatchState::Following },
        detail: mine.is_none().then(|| "Watching only. Moves are not sent.".into()),
        delayed: false,
        finished_id: None,
        side: mine,
        postal: !game.live,
        time_control: (!game.clock.is_empty()).then(|| game.clock.clone()),
        rated: game.rated,
        away: [false; 2],
        waiting: game.waiting,
        refused: None,
        chat: chat_of(game),
        chat_open: mine.is_some(),
    }
}

fn chat_of(game: &Playing) -> Vec<ChatLineView> {
    game.comments
        .iter()
        .map(|comment| ChatLineView {
            side: if comment.user_id == game.gold_id {
                Some(Color::Gold)
            } else if comment.user_id == game.silver_id {
                Some(Color::Silver)
            } else {
                None
            },
            label: None,
            text: comment.text.clone(),
        })
        .collect()
}

/// How long to wait for the socket before asking the server again.
/// A live game with no moves yet is the arena countdown, which stays
/// short even while the socket is up.
fn again_in(game: &Playing, connected: bool) -> Duration {
    if game.live && !game.over && game.moves.is_empty() {
        Duration::from_secs(3)
    } else if game.over {
        Duration::from_secs(120)
    } else if game.live {
        Duration::from_secs(if connected { 30 } else { 3 })
    } else {
        Duration::from_secs(if connected { 180 } else { 20 })
    }
}

async fn follow(
    target: Target,
    generation: u64,
    client: Client,
    id: String,
    view: Arc<Mutex<WatchView>>,
    snap: Arc<Mutex<Snap>>,
    wake: Arc<Notify>,
) {
    let live = {
        let v = lock(&view);
        !v.postal && v.state != WatchState::Ended
    };
    let socket = client.watch_game(&id, live);
    loop {
        let wait = {
            if lock(&target.session).generation() != generation {
                set_state(&target, &view, WatchState::Stopped, None);
                return;
            }
            match client.playing(&id).await {
                Ok(game) => {
                    // The session lock is not `Send`, so it ends before the ready ping.
                    let applied = {
                        let mut session = lock(&target.session);
                        if session.generation() != generation {
                            return;
                        }
                        match apply(&mut session, generation, &game) {
                            Ok(animation) => {
                                emit_moves(
                                    &target.events,
                                    &session,
                                    animation.earlier,
                                    animation.animation,
                                    None,
                                );
                                Ok(())
                            }
                            Err(e) => Err(e),
                        }
                    };
                    match applied {
                        Ok(_) => {
                            target.controller.poke();
                            *lock(&snap) = snap_of(&game);
                            publish(&target, &view, &game);
                            wake.notify_one();
                            socket.set_live(game.live && !game.over);
                            // Both seats have to say the board is up before an
                            // arena clock starts. A spectator does not.
                            let seated = lock(&view).side.is_some();
                            if seated && game.live && !game.over && game.moves.is_empty() {
                                let _ = client.arena_play_ready(&id).await;
                            }
                            again_in(&game, socket.connected())
                        }
                        Err(e) => {
                            set_state(&target, &view, WatchState::Failed, Some(e.message));
                            return;
                        }
                    }
                }
                Err(e) => {
                    let msg = ap_error(e).message;
                    let wait = if msg.to_ascii_lowercase().contains("rate limit")
                        || msg.to_ascii_lowercase().contains("too many requests")
                    {
                        Duration::from_secs(45)
                    } else {
                        Duration::from_secs(5)
                    };
                    set_state(&target, &view, WatchState::Reconnecting, Some(msg));
                    wait
                }
            }
        };
        tokio::select! {
            _ = socket.changed() => {}
            _ = tokio::time::sleep(wait) => {}
        }
    }
}

fn publish(target: &Target, view: &Mutex<WatchView>, game: &Playing) {
    let mut current = lock(view);
    if matches!(current.state, WatchState::Stopped | WatchState::Failed) {
        return;
    }
    let before = current.clone();
    if game.over {
        current.state = WatchState::Ended;
        if current.detail.as_deref() == Some("Watching only. Moves are not sent.") {
            current.detail = None;
        }
    } else if current.state == WatchState::Reconnecting {
        current.state = WatchState::Following;
        current.detail = None;
    }
    let chat = chat_of(game);
    if !(chat.is_empty() && !current.chat.is_empty()) {
        current.chat = chat;
    }
    current.postal = !game.live;
    current.waiting = game.waiting;
    if !game.clock.is_empty() {
        current.time_control = Some(game.clock.clone());
    }
    if *current != before {
        emit(&target.events, WATCH_UPDATE, current.clone());
    }
}

async fn send_moves(
    target: Target,
    generation: u64,
    client: Client,
    id: String,
    view: Arc<Mutex<WatchView>>,
    snap: Arc<Mutex<Snap>>,
    wake: Arc<Notify>,
) {
    let mut sent: Option<(crate::session::OutgoingMove, Instant)> = None;
    loop {
        match sent.as_ref().map(|(_, due)| *due) {
            None => wake.notified().await,
            Some(due) => {
                let _ = tokio::time::timeout_at(due.into(), wake.notified()).await;
            }
        }
        if matches!(lock(&view).state, WatchState::Ended | WatchState::Failed | WatchState::Stopped) {
            return;
        }
        let out = {
            let session = lock(&target.session);
            if session.generation() != generation {
                return;
            }
            session.outgoing_move()
        };
        let Some(out) = out else {
            sent = None;
            continue;
        };
        if sent.as_ref().is_some_and(|(last, due)| last == &out && Instant::now() < *due) {
            continue;
        }
        let text = move_for_server(&out.text);
        if text.is_empty() {
            refuse(&target, generation, &view, &out, "Abstract Play doesn't take that move".into());
            sent = None;
            continue;
        }
        let (stack_len, arena) = {
            let snap = lock(&snap);
            (snap.stack_len, snap.arena)
        };
        match client.submit_turn(&id, &text, stack_len, arena).await {
            Ok(()) => {
                sent = Some((out, Instant::now() + Duration::from_secs(8)));
                set_refused(&target, &view, None);
            }
            Err(howdah_abstractplay::Error::Api(message)) if retryable(&message) => {
                let delay = if message.to_ascii_lowercase().contains("rate limit")
                    || message.to_ascii_lowercase().contains("too many requests")
                {
                    Duration::from_secs(45)
                } else {
                    Duration::from_secs(2)
                };
                sent = Some((out, Instant::now() + delay));
            }
            Err(howdah_abstractplay::Error::Api(message)) => {
                let label = notation::move_label(out.ply);
                refuse(
                    &target,
                    generation,
                    &view,
                    &out,
                    format!("Abstract Play refused {label} {text}: {message}"),
                );
                sent = None;
            }
            Err(e) => {
                set_state(&target, &view, WatchState::Reconnecting, Some(ap_error(e).message));
                sent = Some((out, Instant::now() + Duration::from_secs(2)));
            }
        }
    }
}

fn retryable(message: &str) -> bool {
    let message = message.to_ascii_lowercase();
    message.contains("move number mismatch")
        || message.contains("not your turn")
        || message.contains("rate limit")
        || message.contains("too many requests")
}

fn refuse(
    target: &Target,
    generation: u64,
    view: &Mutex<WatchView>,
    out: &crate::session::OutgoingMove,
    message: String,
) {
    {
        let mut session = lock(&target.session);
        if session.move_refused(generation, out.node).is_ok() {
            emit_moves(&target.events, &session, Vec::new(), Vec::new(), None);
        }
    }
    target.controller.poke();
    set_refused(target, view, Some(message));
}

fn set_refused(target: &Target, view: &Mutex<WatchView>, refused: Option<String>) {
    let mut current = lock(view);
    if current.refused != refused {
        current.refused = refused;
        emit(&target.events, WATCH_UPDATE, current.clone());
    }
}

fn set_state(target: &Target, view: &Mutex<WatchView>, state: WatchState, detail: Option<String>) {
    let mut current = lock(view);
    if matches!(current.state, WatchState::Ended | WatchState::Failed | WatchState::Stopped)
        && matches!(state, WatchState::Following | WatchState::Reconnecting)
    {
        return;
    }
    if current.state == state && current.detail == detail {
        return;
    }
    current.state = state;
    current.detail = detail;
    if matches!(state, WatchState::Failed | WatchState::Stopped) {
        current.chat_open = false;
    }
    emit(&target.events, WATCH_UPDATE, current.clone());
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}
