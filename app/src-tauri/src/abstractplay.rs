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
mod saved;
use saved::Saved;

struct Account {
    client: Client,
    name: Option<String>,
    user_id: Option<String>,
    remembered: bool,
}

impl Account {
    fn new(site: Site) -> Self {
        Self {
            client: Client::on(site).expect("an HTTP client"),
            name: None,
            user_id: None,
            remembered: false,
        }
    }
}

pub struct AbstractPlay {
    account: Mutex<Account>,
    // A server change may not interleave with login, forget or logout.
    transition: tokio::sync::Mutex<()>,
    saved: Saved,
    saved_dev: Saved,
    desktop: bool,
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(f).await.map_err(|_| ApiError::state("Credential store unavailable."))?
}

impl AbstractPlay {
    pub fn new(path: Option<std::path::PathBuf>) -> AbstractPlay {
        let dev = path.as_ref().map(|p| p.with_file_name("abstractplay-dev-login.json"));
        AbstractPlay {
            account: Mutex::new(Account::new(Site::Production)),
            transition: tokio::sync::Mutex::new(()),
            desktop: path.is_some(),
            saved: Saved::new(path, Site::Production),
            saved_dev: Saved::new(dev, Site::Dev),
        }
    }

    fn account(&self) -> MutexGuard<'_, Account> {
        self.account.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn saved(&self, site: Site) -> Saved {
        if site == Site::Dev { self.saved_dev.clone() } else { self.saved.clone() }
    }

    pub fn status(&self) -> AbstractPlayStatus {
        let account = self.account();
        let site = account.client.site();
        let (saved_username, legacy) = self.saved(site).info();
        AbstractPlayStatus {
            username: account.name.clone(),
            user_id: account.user_id.clone(),
            saved_username,
            legacy,
            can_remember: self.desktop,
            discord_url: howdah_abstractplay::DISCORD_URL.to_string(),
            dev: site == Site::Dev,
        }
    }

    fn begin_change(&self) -> Result<tokio::sync::MutexGuard<'_, ()>, ApiError> {
        self.transition.try_lock().map_err(|_| ApiError::state("A login change is in progress."))
    }

    pub fn use_dev(&self, dev: bool) -> Result<AbstractPlayStatus, ApiError> {
        let _change = self.begin_change()?;
        let site = if dev { Site::Dev } else { Site::Production };
        {
            let mut account = self.account();
            if account.client.site() != site {
                if account.name.is_some() {
                    return Err(ApiError::state("Log out before switching servers."));
                }
                *account = Account::new(site);
            }
        }
        Ok(self.status())
    }

    pub async fn login(
        &self,
        username: &str,
        password: &str,
        remember: bool,
        dev: bool,
    ) -> Result<AbstractPlayStatus, ApiError> {
        let _change = self.begin_change()?;
        if !self.desktop {
            return Err(ApiError::state("Sign in from the desktop app."));
        }
        let username = username.trim();
        let site = self.client().site();
        if (site == Site::Dev) != dev || self.account().name.is_some() {
            return Err(ApiError::state("The Abstract Play login changed. Check the selected server."));
        }
        // Don't publish an authenticated client until persistence succeeded.
        // Previous boards keep only their old, signed-out client.
        let client = Client::on(site).map_err(ap_error)?;
        let store = self.saved(site);
        let logged = if password.is_empty() {
            let name = username.to_owned();
            let saved = store.clone();
            let token = blocking(move || saved.load(&name)).await?;
            client.resume(&token).await.map_err(ap_error)?
        } else {
            client.login(username, password).await.map_err(ap_error)?
        };
        let name = username.to_owned();
        // Replacing a login with a password sign-in retires the previous
        // refresh token. Resuming a remembered session still needs that token.
        let fresh = !password.is_empty();
        if remember {
            let retired = blocking(move || {
                let previous = if fresh { store.info().0.and_then(|n| store.load(&n).ok()) } else { None };
                let token =
                    logged.refresh_token.ok_or_else(|| ApiError::state("No refresh token to remember."))?;
                store.save(&name, &token)?;
                Ok(previous.filter(|p| p != &token))
            })
            .await?;
            if let Some(token) = retired {
                revoke(client.clone(), token);
            }
        }
        // A temporary password login must not delete an existing saved account.
        // Logging out after resuming a saved token must not revoke that token.
        *self.account() = Account {
            client,
            name: Some(logged.name),
            user_id: logged.user_id,
            remembered: remember || !fresh,
        };
        Ok(self.status())
    }

    pub async fn forget(&self, dev: bool) -> Result<AbstractPlayStatus, ApiError> {
        let _change = self.begin_change()?;
        let client = self.client();
        if (client.site() == Site::Dev) != dev || self.account().name.is_some() {
            return Err(ApiError::state("Check your server and log out first."));
        }
        let saved = self.saved(client.site());
        let token = blocking(move || {
            let token = saved.info().0.and_then(|name| saved.load(&name).ok());
            saved.forget()?;
            Ok(token)
        })
        .await?;
        if let Some(token) = token {
            revoke(client, token);
        }
        Ok(self.status())
    }

    pub async fn logout(&self) -> Result<(), ApiError> {
        let _change = self.begin_change()?;
        let old = {
            let mut account = self.account();
            let site = account.client.site();
            std::mem::replace(&mut *account, Account::new(site))
        };
        if let Some(token) = old.client.logout().await
            && !old.remembered
        {
            revoke(old.client, token);
        }
        Ok(())
    }

    pub(crate) fn identity(&self) -> (Client, Option<String>, Option<String>) {
        let account = self.account();
        (account.client.clone(), account.user_id.clone(), account.name.clone())
    }

    pub(crate) fn client(&self) -> Client {
        self.account().client.clone()
    }

    /// The homepage. Public lists need no login; the signed-in player's
    /// own rows are added when there is a login.
    pub async fn lobby(&self, refresh: bool) -> Result<AbstractPlayLobby, ApiError> {
        let client = self.client();
        if refresh {
            client.refresh_lists().await;
        }
        let snap = client.lobby().await.map_err(ap_error)?;
        let mut tables: Vec<_> = snap.tables.iter().map(table_view).collect();
        let (mine, my_challenges) = if client.signed_in() {
            let rows = client.my_rows().await.map_err(ap_error)?;

            // The table this login is sitting, watched so the server does
            // not abandon it. A failed lookup leaves the previous pin.
            if let Ok(table) = client.my_arena_table().await {
                if let Some(ref id) = table
                    && let Some(row) = tables.iter_mut().find(|t| t.id == *id && t.status == "seated")
                {
                    let (_, me, _) = self.identity();
                    if let Some(user) = me {
                        row.ready = client.table_ready(id, &user).await.ok();
                    }
                }
                client.set_table_pin(table);
            }
            (rows.games.iter().map(game_view).collect(), rows.challenges.iter().map(challenge_view).collect())
        } else {
            (Vec::new(), Vec::new())
        };
        if !self.client().same_session(&client) {
            return Err(ApiError::state("The Abstract Play login changed."));
        }
        Ok(AbstractPlayLobby {
            challenges: snap.challenges.iter().map(challenge_view).collect(),
            current: snap.current.iter().map(game_view).collect(),
            recent: snap.recent.iter().map(finished_view).collect(),
            tables,
            online: snap.online.iter().map(online_view).collect(),
            suggestions: snap
                .suggestions
                .iter()
                .map(|p| ApPlayerView {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    country: p.country.clone(),
                    last_seen_ms: p.last_seen_ms,
                    recent: p.recent,
                    rating: p.rating,
                    rd: p.rd,
                })
                .collect(),
            mine,
            my_challenges,
            ratings_known: snap.ratings_known,
        })
    }

    pub async fn archive(&self) -> Result<Vec<ApFinishedView>, ApiError> {
        Ok(self.client().archive().await.map_err(ap_error)?.iter().map(finished_view).collect())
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
        if arena && let Ok(table) = client.my_arena_table().await {
            client.set_table_pin(table);
        }
        Ok(())
    }

    /// Accepts or declines a correspondence challenge.
    pub async fn respond(&self, id: &str, standing: bool, accept: bool) -> Result<(), ApiError> {
        self.client().respond_challenge(id, standing, accept).await.map_err(ap_error)
    }

    // Pin each request to the account that owns the editor, even if
    // another window switches accounts before the command is handled.
    fn note_client(&self, dev: bool, user_id: &str) -> Result<Client, ApiError> {
        let (client, current, _) = self.identity();
        if current.as_deref() != Some(user_id) || (client.site() == Site::Dev) != dev {
            return Err(ApiError::state("The Abstract Play login changed. Reopen the note."));
        }
        Ok(client)
    }

    pub async fn player_note(&self, dev: bool, user_id: &str, subject_id: &str) -> Result<String, ApiError> {
        self.note_client(dev, user_id)?.player_note(subject_id).await.map_err(ap_error)
    }

    pub async fn set_player_note(
        &self,
        dev: bool,
        user_id: &str,
        subject_id: &str,
        note: &str,
    ) -> Result<(), ApiError> {
        self.note_client(dev, user_id)?.set_player_note(subject_id, note).await.map_err(ap_error)
    }

    pub async fn game_notes(&self, dev: bool, user_id: &str, id: &str) -> Result<ApGameNotes, ApiError> {
        let notes = self.note_client(dev, user_id)?.game_notes(id).await.map_err(ap_error)?;
        Ok(ApGameNotes {
            note: notes.note,
            gold: notes.gold,
            silver: notes.silver,
            gold_id: notes.gold_id,
            silver_id: notes.silver_id,
        })
    }

    pub async fn set_game_note(
        &self,
        dev: bool,
        user_id: &str,
        id: &str,
        note: &str,
    ) -> Result<(), ApiError> {
        self.note_client(dev, user_id)?.set_game_note(id, note).await.map_err(ap_error)
    }
}

// Local removal must still succeed offline or when AP disables revocation.
fn revoke(client: Client, token: String) {
    tokio::spawn(async move {
        let _ = client.revoke(&token).await;
    });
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
        gold_ms: g.gold.remaining_ms,
        silver_ms: g.silver.remaining_ms,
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
        live: g.live,
        ended_ms: g.ended_ms,
    }
}

fn table_view(t: &LiveTable) -> ApTableView {
    ApTableView {
        id: t.id.clone(),
        time_control: t.time_control.clone(),
        players: t.players.clone(),
        status: t.status.clone(),
        host_id: t.host_id.clone(),
        invite_id: t.invite_id.clone(),
        open: t.open,
        seats: t.seats.clone(),
        variants: variant_label(&t.variants),
        ready: None,
    }
}

fn online_view(p: &OnlinePlayer) -> ApPlayerView {
    ApPlayerView {
        id: p.id.clone(),
        name: p.name.clone(),
        country: p.country.clone(),
        last_seen_ms: None,
        recent: true,
        rating: p.rating,
        rd: p.rd,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_require_the_same_site_and_account() {
        let ap = AbstractPlay::new(None);
        assert!(ap.note_client(false, "u").is_err());
        ap.account().user_id = Some("u".into());
        assert!(ap.note_client(false, "u").is_ok());
        assert!(ap.note_client(true, "u").is_err());
        assert!(ap.note_client(false, "v").is_err());
    }

    #[tokio::test]
    async fn reject_stale_site_requests_and_bridge_sign_in_before_network_access() {
        let dir = tempfile::tempdir().unwrap();
        let ap = AbstractPlay::new(Some(dir.path().join("abstractplay-login.json")));
        assert!(ap.use_dev(true).unwrap().dev);
        assert!(ap.login("A", "placeholder", true, false).await.is_err());
        assert!(ap.forget(false).await.is_err());
        let change = ap.begin_change().unwrap();
        assert!(ap.use_dev(false).is_err());
        drop(change);
        assert!(ap.status().dev);
        let bridge = AbstractPlay::new(None);
        assert!(!bridge.status().can_remember);
        assert!(bridge.login("A", "placeholder", false, false).await.is_err());
    }
}
