use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The scale every manager's reputation is created on: the generator's opening draw (uniform over
/// it), a stand-in's coaching-based standing and a retired player's.
///
/// `Manager::rating` still reads reputation over the 300–900 club scale. Moving it onto this one
/// lifts every AI club's management quality and changes the match side (measured on #1167:
/// substitutions down about 4.5% a season on three seeds), so it waits for the PR that gives
/// reputation its season-to-season movement and its 100..=900 bounds.
pub const CREATED_REPUTATION: std::ops::RangeInclusive<u32> = 200..=700;

fn default_fan_approval() -> u8 {
    50
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct Manager {
    pub id: String,
    pub first_name: String,
    pub last_name: String,
    pub date_of_birth: String,
    pub nationality: String,
    #[serde(default)]
    pub football_nation: String,
    #[serde(default)]
    pub birth_country: Option<String>,
    pub reputation: u32,
    pub satisfaction: u8, // 0 to 100
    #[serde(default = "default_fan_approval")]
    pub fan_approval: u8, // 0 to 100 — fan sentiment
    pub team_id: Option<String>,

    // Board warning stage at current club: 0 = none, 1 = warning, 2 = final warning.
    // Reset to 0 on hire so warnings don't carry over between clubs.
    #[serde(default)]
    pub warning_stage: u8,

    // Career stats (cumulative)
    pub career_stats: ManagerCareerStats,

    // Employment history
    pub career_history: Vec<ManagerCareerEntry>,

    /// A stand-in: an assistant manager covering a vacant post until the club appoints someone.
    /// Never a market candidate, and archived when the permanent appointment arrives.
    #[serde(default)]
    pub interim: bool,

    /// What they are called when it differs from their name ("Pep" for Josep Guardiola i Sala).
    #[serde(default)]
    pub known_as: Option<String>,
    /// The one name to show for them: `known_as` if set, else first and last name. Kept up to
    /// date by [`Manager::new`], [`Manager::set_known_as`] and the loaders, so a reader renders
    /// it as it is and never decides between the names itself.
    #[serde(default)]
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, TS)]
pub struct ManagerCareerStats {
    pub matches_managed: u32,
    pub wins: u32,
    pub draws: u32,
    pub losses: u32,
    pub trophies: u32,
    pub best_finish: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ManagerCareerEntry {
    pub team_id: String,
    pub team_name: String,
    pub start_date: String,
    pub end_date: Option<String>,
    pub matches: u32,
    pub wins: u32,
    pub draws: u32,
    pub losses: u32,
    pub best_league_position: Option<u32>,
    /// The board stint this spell is (`BoardState::stints`). None for a spell kept from before
    /// stints were; the board adopts the manager's open one on load.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub stint_id: Option<u64>,
}

impl ManagerCareerEntry {
    pub fn open(team_id: String, team_name: String, start_date: String) -> Self {
        Self {
            team_id,
            team_name,
            start_date,
            end_date: None,
            matches: 0,
            wins: 0,
            draws: 0,
            losses: 0,
            best_league_position: None,
            stint_id: None,
        }
    }
}

impl Manager {
    pub fn new(
        id: String,
        first_name: String,
        last_name: String,
        date_of_birth: String,
        nationality: String,
    ) -> Self {
        let football_nation = crate::identity::normalize_football_nation_code(&nationality);
        let birth_country = crate::identity::derive_birth_country_code(&nationality);
        Self {
            id,
            first_name,
            last_name,
            date_of_birth,
            nationality,
            football_nation,
            birth_country,
            reputation: 500,
            satisfaction: 100,
            fan_approval: 50,
            team_id: None,
            warning_stage: 0,
            career_stats: ManagerCareerStats::default(),
            career_history: Vec::new(),
            interim: false,
            known_as: None,
            display_name: String::new(),
        }
        .with_display_name_refreshed()
    }

    fn with_display_name_refreshed(mut self) -> Self {
        self.refresh_display_name();
        self
    }

    /// Sets what they are called; blank means nothing in particular.
    pub fn set_known_as(&mut self, known_as: Option<String>) {
        self.known_as = known_as;
        self.refresh_display_name();
    }

    /// Tidies `known_as` and recomputes `display_name` from the names it depends on. Every way a
    /// record enters the game (a setter, a world file, a save) ends here, so a blank known-as
    /// can never survive as a blank display name.
    pub fn refresh_display_name(&mut self) {
        self.known_as = crate::identity::tidy_known_as(self.known_as.take());
        self.display_name = crate::identity::display_name(
            self.known_as.as_deref(),
            &self.first_name,
            &self.last_name,
        );
    }

    pub fn hire(&mut self, team_id: String) {
        self.team_id = Some(team_id);
        self.warning_stage = 0;
    }

    /// Saves from before `career_history` existed can hold a club with no open entry, so leaving
    /// that club would leave no trace of it and `career_stage` would read the manager as one who
    /// never had a club. Open the missing entry so the tenure that is about to end is recorded.
    pub fn ensure_open_career_entry(&mut self, team_id: &str, team_name: &str, date: &str) {
        if self.career_history.iter().any(|e| e.end_date.is_none()) {
            return;
        }
        self.career_history.push(ManagerCareerEntry::open(
            team_id.to_string(),
            team_name.to_string(),
            date.to_string(),
        ));
    }

    /// His open stint at `team_id`: the career entry for his spell at that club now. None for a
    /// club he is not in charge of, or a record kept from before stints were (an old save).
    pub fn current_stint(&self, team_id: &str) -> Option<&ManagerCareerEntry> {
        self.career_history
            .iter()
            .find(|entry| entry.team_id == team_id && entry.end_date.is_none())
    }

    /// The club of his most recent stint, open or closed: the last club he managed. None for a
    /// manager with no stint on record (one who never had a club, or an old save's record).
    ///
    /// The latest start date wins. Two stints that start the same day are told apart by their
    /// chronology: the open one is the later, then the one that ended later; if even that ties, the
    /// one listed later (a history is appended to as it happens).
    pub fn last_club(&self) -> Option<&str> {
        self.career_history
            .iter()
            .max_by(|left, right| {
                left.start_date
                    .cmp(&right.start_date)
                    .then_with(|| left.end_date.is_none().cmp(&right.end_date.is_none()))
                    .then_with(|| left.end_date.cmp(&right.end_date))
            })
            .map(|entry| entry.team_id.as_str())
    }

    /// [`Self::current_stint`], to update.
    pub fn current_stint_mut(&mut self, team_id: &str) -> Option<&mut ManagerCareerEntry> {
        self.career_history
            .iter_mut()
            .find(|entry| entry.team_id == team_id && entry.end_date.is_none())
    }

    pub fn fire(&mut self, date: &str) {
        if let Some(entry) = self
            .career_history
            .iter_mut()
            .find(|e| e.end_date.is_none())
        {
            entry.end_date = Some(date.to_string());
        }
        self.team_id = None;
        self.warning_stage = 0;
    }

    pub fn full_name(&self) -> String {
        format!("{} {}", self.first_name, self.last_name)
    }

    // Rating thresholds depend on the original single-precision calculation.
    pub fn win_rate(&self) -> Option<f32> {
        let stats = &self.career_stats;
        (stats.matches_managed > 0)
            .then(|| stats.wins as f32 / stats.matches_managed as f32 * 100.0)
    }

    /// A player-OVR-style overall rating (≈30–95) summarising the manager's
    /// standing, track record, and experience. Drives AI squad-management quality
    /// (rotation aggressiveness) and can be surfaced in the UI like a player's OVR.
    ///
    /// Blend: 50% reputation, 30% track record (win rate + trophies), 20%
    /// experience (matches managed). A fresh mid-reputation manager sits near 50;
    /// a decorated, experienced one approaches the high 80s.
    ///
    /// Reputation is normalised against the 300–900 club-reputation domain (the
    /// same scale `management_quality` uses) because AI managers inherit their
    /// club's reputation; a narrower domain would saturate every elite club at
    /// the top and flatten the rotation gradient.
    pub fn rating(&self) -> u8 {
        let reputation = ((f64::from(self.reputation) - 300.0) / 600.0).clamp(0.0, 1.0);
        let experience = (f64::from(self.career_stats.matches_managed) / 250.0).clamp(0.0, 1.0);
        let win_rate = (f64::from(self.win_rate().unwrap_or_default()) / 100.0).clamp(0.0, 1.0);
        let trophies = (f64::from(self.career_stats.trophies) / 10.0).clamp(0.0, 1.0);
        let track_record = 0.7 * win_rate + 0.3 * trophies;
        let score = 0.50 * reputation + 0.30 * track_record + 0.20 * experience;
        (30.0 + 65.0 * score).round() as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Given a new manager, when the career is read, then there is no percentage yet.
    #[test]
    fn an_unplayed_career_has_no_win_rate() {
        assert_eq!(manager().win_rate(), None);
    }

    /// Given one defeat, when the career is read, then zero is a measured rate.
    #[test]
    fn a_winless_career_has_a_zero_win_rate() {
        let mut boss = manager();
        boss.career_stats.matches_managed = 1;
        boss.career_stats.losses = 1;
        assert_eq!(boss.win_rate(), Some(0.0));
    }

    /// Given a score just below a half, when the career is rated, then it still rounds down.
    #[test]
    fn the_rating_keeps_the_original_career_precision() {
        let mut boss = manager();
        boss.reputation = 522;
        boss.career_stats.matches_managed = 30;
        boss.career_stats.wins = 13;
        assert_eq!(boss.rating(), 49);
    }

    fn manager() -> Manager {
        Manager::new(
            "m1".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "GB".to_string(),
        )
    }

    /// Given a manager whose career lists a later stint at "b" before an earlier one at "a", both
    ///      closed, and a manager with no stint at all
    /// When their last club is read
    /// Then the first's is "b", the most recent by start date whatever the list order, and the
    ///      second has none
    #[test]
    fn the_last_club_is_the_most_recent_stints() {
        let mut m = manager();
        let mut later = ManagerCareerEntry::open("b".into(), "B".into(), "2023-07-01".into());
        later.end_date = Some("2025-03-01".into());
        let mut earlier = ManagerCareerEntry::open("a".into(), "A".into(), "2019-07-01".into());
        earlier.end_date = Some("2023-06-30".into());
        m.career_history = vec![later, earlier];

        assert_eq!(m.last_club(), Some("b"));
        assert_eq!(manager().last_club(), None);
    }

    /// Given two stints that start the same day, the later one listed first: one closed at "a", one
    ///      still open at "b"
    /// When his last club is read
    /// Then it is "b", the open stint, whatever the order of the list
    #[test]
    fn stints_starting_the_same_day_are_told_apart_by_which_is_open() {
        let mut m = manager();
        let open = ManagerCareerEntry::open("b".into(), "B".into(), "2024-07-01".into());
        let mut closed = ManagerCareerEntry::open("a".into(), "A".into(), "2024-07-01".into());
        closed.end_date = Some("2024-07-01".into());
        m.career_history = vec![open.clone(), closed.clone()];
        assert_eq!(m.last_club(), Some("b"));

        m.career_history = vec![closed, open];
        assert_eq!(m.last_club(), Some("b"));
    }

    /// Given a manager with and without a known-as name (#557)
    /// When their display name is read
    /// Then it is the known-as name when set, else the full name, and a blank known-as is none.
    #[test]
    fn the_display_name_is_the_known_as_name_or_the_full_name() {
        let mut m = manager();
        assert_eq!(m.display_name, "Test Manager");

        m.set_known_as(Some("Pep Guardiola".into()));
        assert_eq!(m.display_name, "Pep Guardiola");
        assert_eq!(m.full_name(), "Test Manager");

        m.set_known_as(Some("   ".into()));
        assert_eq!(m.known_as, None);
        assert_eq!(m.display_name, "Test Manager");
    }

    /// Given a manager whose spell at "old" has ended and who now manages "new"
    /// When his current stint is asked for at each club
    /// Then "new" answers his open spell there, and "old" (closed) and "other" (never his) none
    #[test]
    fn the_current_stint_is_the_open_spell_at_that_club() {
        let mut m = manager();
        let mut old = ManagerCareerEntry::open("old".into(), "Old".into(), "2020-07-01".into());
        old.end_date = Some("2024-05-30".into());
        m.career_history.push(old);
        m.career_history.push(ManagerCareerEntry::open(
            "new".into(),
            "New".into(),
            "2024-07-01".into(),
        ));

        assert_eq!(
            m.current_stint("new")
                .map(|entry| entry.start_date.as_str()),
            Some("2024-07-01")
        );
        assert!(m.current_stint("old").is_none());
        assert!(m.current_stint("other").is_none());
    }

    #[test]
    fn rating_for_fresh_mid_reputation_manager_is_mid_range() {
        // Mid of the 300–900 reputation domain, no career → sits around the middle.
        let mut m = manager();
        m.reputation = 600;
        let r = m.rating();
        assert!((45..=55).contains(&r), "expected mid-range rating, got {r}");
    }

    #[test]
    fn rating_rises_with_reputation_experience_and_success() {
        let mut elite = manager();
        elite.reputation = 800;
        elite.career_stats.matches_managed = 250;
        elite.career_stats.wins = 150; // 60% win rate
        elite.career_stats.trophies = 8;

        let mut journeyman = manager();
        journeyman.reputation = 250;
        journeyman.career_stats.matches_managed = 20;
        journeyman.career_stats.wins = 4; // 20% win rate

        let elite_rating = elite.rating();
        let journeyman_rating = journeyman.rating();

        assert!(
            elite_rating > journeyman_rating,
            "elite ({elite_rating}) should outrate journeyman ({journeyman_rating})"
        );
        assert!(
            elite_rating >= 80,
            "decorated manager should be high, got {elite_rating}"
        );
        assert!(
            (30..=99).contains(&elite_rating) && (30..=99).contains(&journeyman_rating),
            "ratings stay in the OVR-like band"
        );
    }
}
