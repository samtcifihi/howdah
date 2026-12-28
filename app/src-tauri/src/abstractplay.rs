//! Abstract Play for the app: the login, the lobby lists, and turning a
//! fetched game into a record a board can open. Playing a game (sending
//! moves, clocks, chat) is [`crate::aplay`].

use std::sync::{Mutex, MutexGuard};

use howdah_abstractplay::{
    Challenge, ChallengeDraft, Client, CurrentGame, FinishedGame, LiveTable, OnlinePlayer, Preset, Seating,
    SetupChoice, Site, variant_label,
};

use crate::dto::{
    AbstractPlayChallengeInput, AbstractPlayLobby, AbstractPlayStatus, ApChallengeView, ApFinishedView,
    ApGameNotes, ApGameView, ApPlayerView, ApTableView, ApiError, ErrorKind,
};
use crate::gameroom::SavedLogin;

const REFRESH_NOTE: &str = "A Cognito refresh token, obfuscated not encrypted. The password is not stored.";

pub struct AbstractPlay {
    client: Mutex<Client>,
    name: Mutex<Option<String>>,
    /// Cognito `sub` for the signed-in player, when the token has one.
    user_id: Mutex<Option<String>>,
    saved: SavedLogin,
    saved_dev: SavedLogin,
    dev: Mutex<bool>,
}

impl AbstractPlay {
    /// `saved` is the production login file; `saved_dev` is the dev
    /// server's. They are never written into each other.
    pub fn new(saved: SavedLogin, saved_dev: SavedLogin) -> AbstractPlay {
        AbstractPlay {
            client: Mutex::new(Client::new().expect("an HTTP client")),
            name: Mutex::new(None),
            user_id: Mutex::new(None),
            saved,
            saved_dev,
            dev: Mutex::new(false),
        }
    }

    pub fn status(&self) -> AbstractPlayStatus {
        let dev = self.is_dev();
        AbstractPlayStatus {
            username: self.name().clone(),
            saved_username: self.saved(dev).username(),
            discord_url: howdah_abstractplay::DISCORD_URL.to_string(),
            dev,
        }
    }

    /// Points later calls at the dev server, or back at production. The
    /// in-memory login is dropped; the other server's saved login is left
    /// where it is.
    pub fn use_dev(&self, dev: bool) -> AbstractPlayStatus {
        if self.is_dev() != dev {
            *self.dev() = dev;
            let site = if dev { Site::Dev } else { Site::Production };
            *self.client_mut() = Client::on(site).expect("an HTTP client");
            *self.name() = None;
            *self.user_id_mut() = None;
        }
        self.status()
    }

    /// Signs in. An empty password uses the saved refresh token for that
    /// username. With `remember`, the refresh token is saved (obfuscated,
    /// not the password); without it, any saved login is forgotten.
    pub async fn login(
        &self,
        username: &str,
        password: &str,
        remember: bool,
    ) -> Result<AbstractPlayStatus, ApiError> {
        let username = username.trim();
        let saved = self.saved(self.is_dev()).load();
        let client = self.client();
        let logged = if password.is_empty() {
            match &saved {
                Some((user, token)) if user == username => client.resume(token).await.map_err(ap_error)?,
                _ => return Err(ApiError::illegal("enter a username and password")),
            }
        } else if username.is_empty() {
            return Err(ApiError::illegal("enter a username and password"));
        } else {
            client.login(username, password).await.map_err(ap_error)?
        };
        if remember {
            let Some(token) = &logged.refresh_token else {
                return Err(ApiError::state(
                    "Abstract Play didn't return a refresh token, so this login can't be remembered",
                ));
            };
            self.saved(self.is_dev())
                .save_with_note(username, token, REFRESH_NOTE)
                .map_err(|e| ApiError::state(format!("signed in, but the login could not be saved: {e}")))?;
        } else {
            self.saved(self.is_dev()).forget();
        }
        *self.name() = Some(logged.name);
        *self.user_id_mut() = logged.user_id;
        Ok(self.status())
    }

    pub async fn logout(&self) -> Result<(), ApiError> {
        let client = self.client();
        client.set_table_pin(None);
        client.logout().await;
        *self.name() = None;
        *self.user_id_mut() = None;
        Ok(())
    }

    /// The homepage. Public lists need no login; the signed-in player's
    /// own rows are added when there is a login.
    pub async fn lobby(&self) -> Result<AbstractPlayLobby, ApiError> {
        let client = self.client();
        let snap = client.lobby().await.map_err(ap_error)?;
        let (mine, my_challenges) = if client.signed_in() {
            let rows = client.my_rows().await.map_err(ap_error)?;
            if let Some(name) = rows.name {
                *self.name() = Some(name);
            }
            // The table this login is sitting, watched so the server does
            // not abandon it. A failed lookup leaves the previous pin.
            if let Ok(table) = client.my_arena_table().await {
                client.set_table_pin(table);
            }
            (rows.games.iter().map(game_view).collect(), rows.challenges.iter().map(challenge_view).collect())
        } else {
            (Vec::new(), Vec::new())
        };
        Ok(AbstractPlayLobby {
            challenges: snap.challenges.iter().map(challenge_view).collect(),
            current: snap.current.iter().map(game_view).collect(),
            recent: snap.recent.iter().map(finished_view).collect(),
            tables: snap.tables.iter().map(table_view).collect(),
            online: snap.online.iter().map(online_view).collect(),
            suggestions: snap
                .suggestions
                .iter()
                .map(|p| ApPlayerView {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    country: String::new(),
                    rating: p.rating,
                    rd: p.rd,
                })
                .collect(),
            mine,
            my_challenges,
            ratings_known: snap.ratings_known,
        })
    }

    /// The Howdah record of one game, to open on a board.
    pub async fn record(&self, id: &str, completed: bool) -> Result<String, ApiError> {
        self.client().record(id, completed).await.map_err(ap_error)
    }

    pub async fn challenge(&self, input: &AbstractPlayChallengeInput) -> Result<(), ApiError> {
        let draft = draft_from(input)?;
        let arena = draft.preset.is_arena();
        let request = howdah_abstractplay::request(&draft).map_err(ap_error)?;
        let client = self.client();
        client.challenge(request.query(), request.body()).await.map_err(ap_error)?;
        if arena {
            if let Ok(table) = client.my_arena_table().await {
                client.set_table_pin(table);
            }
        }
        Ok(())
    }

    /// Accepts or declines a correspondence challenge.
    pub async fn respond(&self, id: &str, standing: bool, accept: bool) -> Result<(), ApiError> {
        self.client().respond_challenge(id, standing, accept).await.map_err(ap_error)
    }

    pub async fn player_note(&self, subject_id: &str) -> Result<String, ApiError> {
        self.client().player_note(subject_id).await.map_err(ap_error)
    }

    pub async fn set_player_note(&self, subject_id: &str, note: &str) -> Result<(), ApiError> {
        self.client().set_player_note(subject_id, note).await.map_err(ap_error)
    }

    pub async fn game_notes(&self, id: &str) -> Result<ApGameNotes, ApiError> {
        let notes = self.client().game_notes(id).await.map_err(ap_error)?;
        Ok(ApGameNotes {
            note: notes.note,
            gold: notes.gold,
            silver: notes.silver,
            gold_id: notes.gold_id,
            silver_id: notes.silver_id,
        })
    }

    pub async fn set_game_note(&self, id: &str, note: &str) -> Result<(), ApiError> {
        self.client().set_game_note(id, note).await.map_err(ap_error)
    }

    fn is_dev(&self) -> bool {
        *self.dev()
    }

    fn dev(&self) -> MutexGuard<'_, bool> {
        self.dev.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn saved(&self, dev: bool) -> &SavedLogin {
        if dev { &self.saved_dev } else { &self.saved }
    }

    pub(crate) fn client(&self) -> Client {
        self.client_mut().clone()
    }

    /// The signed-in player's Cognito `sub`, when we have one.
    pub(crate) fn user_id(&self) -> Option<String> {
        self.user_id_mut().clone()
    }

    /// The name the lobby shows for the signed-in player.
    pub(crate) fn username(&self) -> Option<String> {
        self.name().clone()
    }

    fn client_mut(&self) -> MutexGuard<'_, Client> {
        self.client.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn name(&self) -> MutexGuard<'_, Option<String>> {
        self.name.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn user_id_mut(&self) -> MutexGuard<'_, Option<String>> {
        self.user_id.lock().unwrap_or_else(|e| e.into_inner())
    }
}

pub(crate) fn ap_error(e: howdah_abstractplay::Error) -> ApiError {
    let kind = match e {
        howdah_abstractplay::Error::Network(_) => ErrorKind::Network,
        howdah_abstractplay::Error::Data(_) => ErrorKind::Illegal,
        howdah_abstractplay::Error::Api(_) => ErrorKind::State,
    };
    ApiError::new(kind, format!("abstractplay.com: {e}"))
}

fn draft_from(input: &AbstractPlayChallengeInput) -> Result<ChallengeDraft, ApiError> {
    let preset = match input.preset.as_str() {
        "bullet" => Preset::Bullet,
        "blitz" => Preset::Blitz,
        "rapid" => Preset::Rapid,
        "live" => Preset::Live,
        "fast" => Preset::Fast,
        "medium" => Preset::Medium,
        "apat" => Preset::Apat,
        "slow" => Preset::Slow,
        "custom" => Preset::Custom,
        other => return Err(ApiError::illegal(format!("unknown time control {other}"))),
    };
    let seating = match input.seating.as_str() {
        "random" => Seating::Random,
        "gold" => Seating::Gold,
        "silver" => Seating::Silver,
        other => return Err(ApiError::illegal(format!("unknown color {other}"))),
    };
    let setup = match input.setup.as_str() {
        "default" => SetupChoice::Default,
        "eee" => SetupChoice::Eee,
        "free" => SetupChoice::Free,
        other => return Err(ApiError::illegal(format!("unknown setup {other}"))),
    };
    Ok(ChallengeDraft {
        preset,
        custom: input.custom.clone(),
        seating,
        duration: input.duration,
        opponent_id: input.opponent_id.clone().filter(|s| !s.trim().is_empty()),
        setup,
        dicey: input.dicey,
        hard: input.hard,
        no_explore: input.no_explore,
        teaching: input.teaching,
        rated: input.rated,
        notes: input.notes.clone(),
    })
}

fn game_view(g: &CurrentGame) -> ApGameView {
    ApGameView {
        id: g.id.clone(),
        gold: g.gold.name.clone(),
        silver: g.silver.name.clone(),
        gold_id: g.gold.id.clone(),
        silver_id: g.silver.id.clone(),
        gold_clock: g.gold.clock(),
        silver_clock: g.silver.clock(),
        gold_to_move: g.gold_to_move,
        variants: variant_label(&g.variants),
        moves: g.moves,
        gold_rating: g.gold.rating.clone(),
        silver_rating: g.silver.rating.clone(),
        live: g.live,
    }
}

fn challenge_view(c: &Challenge) -> ApChallengeView {
    ApChallengeView {
        id: c.id.clone(),
        challenger: c.challenger.clone(),
        challenger_id: c.challenger_id.clone(),
        opponent: c.opponent.clone(),
        opponent_id: c.opponent_id.clone(),
        variants: variant_label(&c.variants),
        rated: c.rated,
        standing: c.standing,
        duration: c.duration,
        notes: c.notes.clone(),
        seating: match c.seating.as_str() {
            "s1" => "Challenger plays Gold".to_string(),
            "s2" => "Challenger plays Silver".to_string(),
            _ => "Random colors".to_string(),
        },
        clock: c.clock.clone(),
        hard: c.hard,
        teaching: c.teaching,
        no_explore: c.no_explore,
    }
}

fn finished_view(g: &FinishedGame) -> ApFinishedView {
    ApFinishedView {
        id: g.id.clone(),
        gold: g.gold.clone(),
        silver: g.silver.clone(),
        gold_id: g.gold_id.clone(),
        silver_id: g.silver_id.clone(),
        gold_rating: g.gold_rating.clone(),
        silver_rating: g.silver_rating.clone(),
        result: match g.gold_won {
            Some(true) => "1-0".to_string(),
            Some(false) => "0-1".to_string(),
            None if g.end == "draw" => "1/2-1/2".to_string(),
            None => g.end.clone(),
        },
        variants: variant_label(&g.variants),
        moves: g.moves,
        end: g.end.clone(),
    }
}

fn table_view(t: &LiveTable) -> ApTableView {
    ApTableView {
        id: t.id.clone(),
        time_control: t.time_control.clone(),
        players: t.players.clone(),
        status: t.status.clone(),
    }
}

fn online_view(p: &OnlinePlayer) -> ApPlayerView {
    ApPlayerView {
        id: p.id.clone(),
        name: p.name.clone(),
        country: p.country.clone(),
        rating: p.rating,
        rd: p.rd,
    }
}
