//! Daily ratings from Abstract Play's statistics run.
//!
//! The website reads [`RATINGS_URL`]. Production and the dev server share
//! that file. A row's displayed number is the conservative Glicko
//! (`rating − 2×RD`), rounded, with the rounded deviation in parentheses:
//! `1432 (53)`. The raw Glicko and the old Elo `rating` are not shown.
//!
//! Unrated variants have no pool. They are replaced by the default of
//! their group, which for setup is `#setup`. Free setup is unrated, so
//! Free Setup with Dicey moves uses the Standard Setup Dicey pool
//! (`arimaa (#setup|dicey)`).

use std::collections::HashMap;

use serde_json::Value;

use crate::lobby::{CurrentGame, LobbySnapshot, Seat};

/// The daily summary the website's ratings come from.
pub const RATINGS_URL: &str = "https://records.abstractplay.com/_summary-ratings.json";

/// How long a successful download is reused. The file is several
/// megabytes; a lobby refresh must not fetch it again.
pub const RATINGS_TTL_SECS: u64 = 12 * 60 * 60;

/// How soon to try again after a failed download. The lobby still loads.
pub const RATINGS_RETRY_SECS: u64 = 10 * 60;

/// The pool key Abstract Play uses for these variants.
///
/// `free` is dropped (it is never rated). A setup-group variant stays
/// (`eee`); otherwise the group's default `#setup` is inserted. `dicey`
/// and any other non-empty uid stay. The uids are sorted, which is how
/// the key is built (`arimaa (dicey|eee)`, not the order they were chosen).
pub fn rating_pool<S: AsRef<str>>(variants: &[S]) -> String {
    let mut uids: Vec<&str> =
        variants.iter().map(AsRef::as_ref).filter(|v| !v.is_empty() && *v != "free").collect();
    if !uids.iter().any(|v| *v == "eee" || *v == "#setup") {
        uids.push("#setup");
    }
    uids.sort_unstable();
    uids.dedup();
    format!("arimaa ({})", uids.join("|"))
}

/// The number Abstract Play prints, and the deviation beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Glicko {
    pub low: i32,
    pub rd: i32,
}

impl Glicko {
    /// `1432 (53)`, matching the website's `formatGlickoLowWithRd`.
    pub fn text(self) -> String {
        format!("{} ({})", self.low, self.rd)
    }
}

/// Arimaa rows from one download of the summary, keyed by user and pool.
#[derive(Clone, Debug, Default)]
pub struct Ratings {
    by_user: HashMap<(String, String), Glicko>,
}

impl Ratings {
    /// Reads `highest`, or `ratings.highest` when the daily file still has
    /// its `generated` and `tier` wrapper. Rows for other games are ignored.
    /// A missing `ratingLow` is `rating − 2×rd`. Rounding matches `Math.round`
    /// for the positive numbers these ratings are.
    pub fn parse(value: &Value) -> Ratings {
        let Some(rows) = highest_rows(value) else {
            return Ratings::default();
        };
        let mut by_user = HashMap::new();
        for row in rows {
            let Some(game) = row.get("game").and_then(Value::as_str) else { continue };
            if !game.starts_with("arimaa") {
                continue;
            }
            let Some(user) = row.get("user").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
                continue;
            };
            let Some(glicko) = row.get("glicko") else { continue };
            let Some(rd) = number(glicko.get("rd")) else { continue };
            let Some(low) = number(glicko.get("ratingLow"))
                .or_else(|| number(glicko.get("rating")).map(|rating| rating - 2.0 * rd))
            else {
                continue;
            };
            by_user.insert(
                (user.to_string(), game.to_string()),
                Glicko { low: js_round(low), rd: js_round(rd) },
            );
        }
        Ratings { by_user }
    }

    /// Whether this download contained any Arimaa row.
    pub fn known(&self) -> bool {
        !self.by_user.is_empty()
    }

    /// The rating for `user` in the pool these variants map to.
    pub fn get(&self, user: &str, variants: &[String]) -> Option<&Glicko> {
        self.by_user.get(&(user.to_string(), rating_pool(variants)))
    }

    // AP's batchRatings.ts starts new pools at 1200 with RD 350.
    // A missing download is different from a player with no games.
    pub fn display(&self, user: &str, variants: &[String]) -> Option<Glicko> {
        self.get(user, variants)
            .copied()
            .or_else(|| (self.known() && !user.is_empty()).then_some(Glicko { low: 500, rd: 350 }))
    }

    pub fn text_for(&self, user: &str, variants: &[String]) -> Option<String> {
        self.display(user, variants).map(|g| g.text())
    }

    /// Fills ratings on the public lists. Online players are sorted by the
    /// default-variants rating, highest first; ties sort by name. Suggested players get that same rating, so a
    /// page does not depend on them being online. `by_name` (lower-case
    /// name to id) covers a finished game whose seats have names but no ids.
    pub fn decorate(&self, snap: &mut LobbySnapshot, by_name: &HashMap<String, String>) {
        for player in &mut snap.online {
            if let Some(glicko) = self.display(&player.id, &[]) {
                player.rating = Some(glicko.low);
                player.rd = Some(glicko.rd);
            }
        }
        for player in &mut snap.suggestions {
            if let Some(glicko) = self.display(&player.id, &[]) {
                player.rating = Some(glicko.low);
                player.rd = Some(glicko.rd);
            }
        }
        snap.online.sort_by(|a, b| {
            match (a.rating, b.rating) {
                (Some(x), Some(y)) => y.cmp(&x),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            }
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.id.cmp(&b.id))
        });
        for game in &mut snap.current {
            fill_seat(self, &mut game.gold, &game.variants, by_name);
            fill_seat(self, &mut game.silver, &game.variants, by_name);
        }
        self.fill_finished(&mut snap.recent, by_name);
    }

    pub(crate) fn fill_finished(&self, games: &mut [crate::FinishedGame], by_name: &HashMap<String, String>) {
        for game in games {
            for (id, name) in [(&mut game.gold_id, &game.gold), (&mut game.silver_id, &game.silver)] {
                if id.is_empty()
                    && let Some(found) = by_name.get(&name.to_lowercase())
                {
                    id.clone_from(found);
                }
            }
            game.gold_rating = lookup(self, &game.gold_id, &game.gold, &game.variants, by_name);
            game.silver_rating = lookup(self, &game.silver_id, &game.silver, &game.variants, by_name);
        }
    }

    /// Ratings for the signed-in player's own games, which are not part of
    /// the public snapshot. Those rows carry ids.
    pub fn fill_current(&self, games: &mut [CurrentGame]) {
        let names = HashMap::new();
        for game in games {
            fill_seat(self, &mut game.gold, &game.variants, &names);
            fill_seat(self, &mut game.silver, &game.variants, &names);
        }
    }
}

fn highest_rows(value: &Value) -> Option<&Vec<Value>> {
    value
        .get("highest")
        .or_else(|| value.get("ratings").and_then(|ratings| ratings.get("highest")))
        .and_then(Value::as_array)
}

fn fill_seat(ratings: &Ratings, seat: &mut Seat, variants: &[String], by_name: &HashMap<String, String>) {
    seat.rating = lookup(ratings, &seat.id, &seat.name, variants, by_name);
}

fn lookup(
    ratings: &Ratings,
    id: &str,
    name: &str,
    variants: &[String],
    by_name: &HashMap<String, String>,
) -> Option<String> {
    let found = if id.is_empty() { by_name.get(&name.to_lowercase()).map(String::as_str) } else { Some(id) };
    ratings.text_for(found?, variants)
}

fn number(value: Option<&Value>) -> Option<f64> {
    value?.as_f64()
}

/// `Math.round` for a non-negative finite number: half away from zero,
/// which is also what `f64::round` does on that side.
fn js_round(n: f64) -> i32 {
    n.round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lobby::{self, name_ids};
    use serde_json::json;

    #[test]
    fn pools_replace_an_unrated_variant_with_its_groups_default() {
        assert_eq!(rating_pool(&[] as &[&str]), "arimaa (#setup)");
        assert_eq!(rating_pool(&["free"]), "arimaa (#setup)");
        assert_eq!(rating_pool(&["dicey"]), "arimaa (#setup|dicey)");
        assert_eq!(rating_pool(&["free", "dicey"]), "arimaa (#setup|dicey)");
        assert_eq!(rating_pool(&["eee"]), "arimaa (eee)");
        assert_eq!(rating_pool(&["eee", "dicey"]), "arimaa (dicey|eee)");
        assert_eq!(rating_pool(&["free", "eee"]), "arimaa (eee)");
    }

    #[test]
    fn the_displayed_rating_is_the_low_and_the_deviation() {
        let book = Ratings::parse(&json!({
            "highest": [
                {
                    "user": "u1",
                    "game": "arimaa (#setup)",
                    "rating": 1389,
                    "glicko": { "rating": 1537.26, "rd": 52.61, "ratingLow": 1432.05 }
                },
                {
                    "user": "u2",
                    "game": "arimaa (dicey|eee)",
                    "glicko": { "rating": 1500.0, "rd": 40.2 }
                },
                { "user": "u1", "game": "chess", "glicko": { "rating": 1800.0, "rd": 10.0, "ratingLow": 1780.0 } }
            ]
        }));
        let shown = book.get("u1", &[]).unwrap();
        assert_eq!((shown.low, shown.rd, shown.text()), (1432, 53, "1432 (53)".to_string()));
        // No exported ratingLow: 1500 − 2×40.2 = 1419.6, which rounds to 1420.
        let other = book.get("u2", &["eee".into(), "dicey".into()]).unwrap();
        assert_eq!((other.low, other.rd), (1420, 40));
        assert!(book.get("u1", &["eee".into()]).is_none());
        assert_eq!(book.text_for("u1", &["eee".into()]).as_deref(), Some("500 (350)"));
        assert_eq!(Ratings::default().text_for("u1", &[]), None);
        assert!(book.known());
    }

    #[test]
    fn lists_take_the_pool_for_the_variants_being_played() {
        let users = json!([
            {"id": "u1", "name": "Ada", "stars": ["arimaa"], "lastSeen": 1_000_000},
            {"id": "u2", "name": "Bea", "stars": ["arimaa"], "lastSeen": 1_000_000}
        ]);
        let current = json!([{
            "metaGame": "arimaa",
            "id": "g",
            "players": [{"id": "u1", "name": "Ada"}, {"id": "u2", "name": "Bea"}],
            "variants": ["free", "dicey"],
            "toMove": "1"
        }]);
        let recent = json!({
            "items": [{
                "metaGame": "arimaa",
                "id": "f",
                "players": [{"name": "Ada"}, {"name": "Bea"}],
                "variants": ["eee"],
                "winner": [1],
                "gameEnded": 5
            }]
        });
        let mut snap = lobby::snapshot(
            &json!([]),
            &current,
            &recent,
            &json!({ "tables": [] }),
            &users,
            1_000_000 + 1_000,
        )
        .unwrap();
        let book = Ratings::parse(&json!({
            "highest": [
                {"user": "u1", "game": "arimaa (#setup)", "glicko": {"rating": 1600.0, "rd": 30.0, "ratingLow": 1540.2}},
                {"user": "u2", "game": "arimaa (#setup)", "glicko": {"rating": 1500.0, "rd": 40.0, "ratingLow": 1420.0}},
                {"user": "u1", "game": "arimaa (#setup|dicey)", "glicko": {"rating": 1700.0, "rd": 25.0, "ratingLow": 1650.4}},
                {"user": "u1", "game": "arimaa (eee)", "glicko": {"rating": 1550.0, "rd": 20.0, "ratingLow": 1510.0}}
            ]
        }));
        book.decorate(&mut snap, &name_ids(&users));
        assert_eq!(snap.online[0].name, "Ada");
        assert_eq!((snap.online[0].rating, snap.online[0].rd), (Some(1540), Some(30)));
        assert_eq!(snap.online[1].name, "Bea");
        let ada = snap.suggestions.iter().find(|p| p.id == "u1").unwrap();
        assert_eq!((ada.rating, ada.rd), (Some(1540), Some(30)));
        // Free + dicey is the standard-setup dicey pool, not the default one.
        assert_eq!(snap.current[0].gold.rating.as_deref(), Some("1650 (25)"));
        // The finished row has no ids; the name still finds the player.
        assert_eq!(snap.recent[0].gold_rating.as_deref(), Some("1510 (20)"));
        assert!(book.known());
    }

    #[test]
    fn the_daily_file_wraps_the_list() {
        let row = json!({
            "user": "u1",
            "game": "arimaa (#setup)",
            "glicko": { "rating": 1600.0, "rd": 30.0, "ratingLow": 1540.0 }
        });
        let bare = Ratings::parse(&json!({ "highest": [row.clone()] }));
        let wrapped = Ratings::parse(&json!({
            "generated": "2026-12-27T06:06:05.639Z",
            "tier": "ratings",
            "ratings": { "highest": [row] }
        }));
        assert_eq!(bare.text_for("u1", &[]), wrapped.text_for("u1", &[]));
        assert!(wrapped.known());
        assert!(!Ratings::parse(&json!({ "tier": "ratings", "ratings": {} })).known());
    }
}
