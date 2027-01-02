use crate::league::FixtureCompetition;
use indexmap::IndexSet;
use serde::{Deserialize, Serialize};

mod wire;

/// Row position is part of the save format. Only the dictionaries can coalesce entries.
#[derive(Debug, Clone, Default)]
pub struct StatsState {
    ids: IndexSet<Box<str>>,
    matches: IndexSet<MatchFacts<u32>>,
    players: Vec<PlayerRow>,
    teams: Vec<TeamRow>,
}

#[derive(Debug, Clone)]
struct PlayerRow {
    match_id: u32,
    player_id: u32,
    team_id: u32,
    opponent_team_id: u32,
    minutes_played: u8,
    goals: u8,
    assists: u8,
    shots: u8,
    shots_on_target: u8,
    passes_completed: u8,
    passes_attempted: u8,
    tackles_won: u8,
    interceptions: u8,
    fouls_committed: u8,
    yellow_cards: u8,
    red_cards: u8,
    rating: f32,
}

#[derive(Debug, Clone)]
struct TeamRow {
    match_id: u32,
    team_id: u32,
    opponent_team_id: u32,
    possession_pct: u8,
    shots: u16,
    shots_on_target: u16,
    passes_completed: u16,
    passes_attempted: u16,
    tackles_won: u16,
    interceptions: u16,
    fouls_committed: u16,
    yellow_cards: u8,
    red_cards: u8,
}

// A wrapped index would silently credit an unrelated player or match.
fn number(index: usize) -> u32 {
    assert!(u32::try_from(index).is_ok(), "history dictionary exhausted");
    index as u32
}

// Doubling a long career's player vector can cost as much as the entire history so far.
fn reserve_rows<T>(rows: &mut Vec<T>, additional: usize) {
    if additional > rows.capacity() - rows.len() {
        rows.reserve_exact(additional.max(rows.len() / 8));
    }
}

impl StatsState {
    /// The history these records make. Their order and any duplicates are kept, as saves need.
    pub fn from_records(
        player_matches: Vec<PlayerMatchStatsRecord>,
        team_matches: Vec<TeamMatchStatsRecord>,
    ) -> Self {
        let mut stats = Self {
            players: Vec::with_capacity(player_matches.len()),
            teams: Vec::with_capacity(team_matches.len()),
            ..Self::default()
        };
        for record in player_matches {
            stats.push_player(record);
        }
        for record in team_matches {
            stats.push_team(record);
        }
        stats
    }

    fn intern(&mut self, text: &str) -> u32 {
        let index = self
            .ids
            .get_index_of(text)
            .unwrap_or_else(|| self.ids.insert_full(text.into()).0);
        number(index)
    }

    fn text(&self, id: u32) -> &str {
        &self.ids[id as usize]
    }

    /// Adds one player's record of a match after the ones already here. A duplicate is kept.
    pub fn push_player(&mut self, record: PlayerMatchStatsRecord<impl AsRef<str>>) {
        let r = record.map_text(|text| self.intern(text.as_ref()));
        let match_id = number(self.matches.insert_full(r.facts()).0);
        reserve_rows(&mut self.players, 1);
        self.players.push(PlayerRow {
            match_id,
            player_id: r.player_id,
            team_id: r.team_id,
            opponent_team_id: r.opponent_team_id,
            minutes_played: r.minutes_played,
            goals: r.goals,
            assists: r.assists,
            shots: r.shots,
            shots_on_target: r.shots_on_target,
            passes_completed: r.passes_completed,
            passes_attempted: r.passes_attempted,
            tackles_won: r.tackles_won,
            interceptions: r.interceptions,
            fouls_committed: r.fouls_committed,
            yellow_cards: r.yellow_cards,
            red_cards: r.red_cards,
            rating: r.rating,
        });
    }

    /// Adds one club's record of a match after the ones already here. A duplicate is kept.
    pub fn push_team(&mut self, record: TeamMatchStatsRecord<impl AsRef<str>>) {
        let r = record.map_text(|text| self.intern(text.as_ref()));
        let match_id = number(self.matches.insert_full(r.facts()).0);
        reserve_rows(&mut self.teams, 1);
        self.teams.push(TeamRow {
            match_id,
            team_id: r.team_id,
            opponent_team_id: r.opponent_team_id,
            possession_pct: r.possession_pct,
            shots: r.shots,
            shots_on_target: r.shots_on_target,
            passes_completed: r.passes_completed,
            passes_attempted: r.passes_attempted,
            tackles_won: r.tackles_won,
            interceptions: r.interceptions,
            fouls_committed: r.fouls_committed,
            yellow_cards: r.yellow_cards,
            red_cards: r.red_cards,
        });
    }

    /// Every player's record of every match, in the order they were added. The names are borrowed.
    pub fn player_matches(&self) -> impl ExactSizeIterator<Item = PlayerMatchStatsRecord<&str>> {
        self.player_matches_from(0)
    }

    /// Slice before resolving names so incremental saves do no work for earlier rows.
    pub fn player_matches_from(
        &self,
        start: usize,
    ) -> impl ExactSizeIterator<Item = PlayerMatchStatsRecord<&str>> {
        self.players
            .get(start..)
            .unwrap_or_default()
            .iter()
            .map(|row| self.player_record(row))
    }

    /// One player's records, in the order they were added.
    pub fn matches_for_player(
        &self,
        player_id: &str,
    ) -> impl Iterator<Item = PlayerMatchStatsRecord<&str>> {
        let id = self.ids.get_index_of(player_id).map(number);
        self.players
            .iter()
            .filter(move |row| Some(row.player_id) == id)
            .map(|row| self.player_record(row))
    }

    /// Check membership in a peer group before looking up the other names on each row.
    pub fn player_matches_where(
        &self,
        include: impl Fn(&str) -> bool,
    ) -> impl Iterator<Item = PlayerMatchStatsRecord<&str>> {
        self.players
            .iter()
            .filter(move |row| include(self.text(row.player_id)))
            .map(|row| self.player_record(row))
    }

    /// The players' records of the matches `pick` has an answer for, each with that answer. It is
    /// asked by fixture id and season, and once for a match however many played in it.
    pub fn player_matches_in<T: Copy>(
        &self,
        pick: impl Fn(&str, u32) -> Option<T>,
    ) -> impl Iterator<Item = (T, PlayerMatchStatsRecord<&str>)> {
        let picked: Vec<Option<T>> = self
            .matches
            .iter()
            .map(|facts| pick(self.text(facts.fixture_id), facts.season))
            .collect();
        self.players.iter().filter_map(move |row| {
            let answer = picked[row.match_id as usize]?;
            Some((answer, self.player_record(row)))
        })
    }

    fn player_record(&self, row: &PlayerRow) -> PlayerMatchStatsRecord<&str> {
        let facts = &self.matches[row.match_id as usize];
        PlayerMatchStatsRecord {
            fixture_id: self.text(facts.fixture_id),
            season: facts.season,
            matchday: facts.matchday,
            date: self.text(facts.date),
            competition: facts.competition.clone(),
            player_id: self.text(row.player_id),
            team_id: self.text(row.team_id),
            opponent_team_id: self.text(row.opponent_team_id),
            home_team_id: self.text(facts.home_team_id),
            away_team_id: self.text(facts.away_team_id),
            home_goals: facts.home_goals,
            away_goals: facts.away_goals,
            minutes_played: row.minutes_played,
            goals: row.goals,
            assists: row.assists,
            shots: row.shots,
            shots_on_target: row.shots_on_target,
            passes_completed: row.passes_completed,
            passes_attempted: row.passes_attempted,
            tackles_won: row.tackles_won,
            interceptions: row.interceptions,
            fouls_committed: row.fouls_committed,
            yellow_cards: row.yellow_cards,
            red_cards: row.red_cards,
            rating: row.rating,
        }
    }

    /// Every club's record of every match, in the order they were added. The names are borrowed.
    pub fn team_matches(&self) -> impl ExactSizeIterator<Item = TeamMatchStatsRecord<&str>> {
        self.team_matches_from(0)
    }

    /// Slice before resolving names so incremental saves do no work for earlier rows.
    pub fn team_matches_from(
        &self,
        start: usize,
    ) -> impl ExactSizeIterator<Item = TeamMatchStatsRecord<&str>> {
        self.teams
            .get(start..)
            .unwrap_or_default()
            .iter()
            .map(|row| self.team_record(row))
    }

    /// One club's records, in the order they were added.
    pub fn matches_for_team(
        &self,
        team_id: &str,
    ) -> impl Iterator<Item = TeamMatchStatsRecord<&str>> {
        let id = self.ids.get_index_of(team_id).map(number);
        self.teams
            .iter()
            .filter(move |row| Some(row.team_id) == id)
            .map(|row| self.team_record(row))
    }

    fn team_record(&self, row: &TeamRow) -> TeamMatchStatsRecord<&str> {
        let facts = &self.matches[row.match_id as usize];
        let (goals_for, goals_against) = orient_score(
            row.team_id,
            facts.away_team_id,
            (facts.home_goals, facts.away_goals),
        );
        TeamMatchStatsRecord {
            fixture_id: self.text(facts.fixture_id),
            season: facts.season,
            matchday: facts.matchday,
            date: self.text(facts.date),
            competition: facts.competition.clone(),
            team_id: self.text(row.team_id),
            opponent_team_id: self.text(row.opponent_team_id),
            home_team_id: self.text(facts.home_team_id),
            away_team_id: self.text(facts.away_team_id),
            goals_for,
            goals_against,
            possession_pct: row.possession_pct,
            shots: row.shots,
            shots_on_target: row.shots_on_target,
            passes_completed: row.passes_completed,
            passes_attempted: row.passes_attempted,
            tackles_won: row.tackles_won,
            interceptions: row.interceptions,
            fouls_committed: row.fouls_committed,
            yellow_cards: row.yellow_cards,
            red_cards: row.red_cards,
        }
    }

    /// Adds `other`'s records after these, in their own order. A duplicate is kept.
    pub fn append(&mut self, other: StatsState) {
        if self.players.is_empty() && self.teams.is_empty() {
            *self = other;
            return;
        }

        // Only translate names and matches once, even for an entire imported season.
        let ids: Vec<_> = other
            .ids
            .into_iter()
            .map(|text| number(self.ids.insert_full(text).0))
            .collect();
        let id = |old: u32| ids[old as usize];
        let matches: Vec<_> = other
            .matches
            .into_iter()
            .map(|facts| {
                let remapped = MatchFacts {
                    fixture_id: id(facts.fixture_id),
                    date: id(facts.date),
                    home_team_id: id(facts.home_team_id),
                    away_team_id: id(facts.away_team_id),
                    ..facts
                };
                number(self.matches.insert_full(remapped).0)
            })
            .collect();
        reserve_rows(&mut self.players, other.players.len());
        self.players
            .extend(other.players.into_iter().map(|row| PlayerRow {
                match_id: matches[row.match_id as usize],
                player_id: id(row.player_id),
                team_id: id(row.team_id),
                opponent_team_id: id(row.opponent_team_id),
                ..row
            }));
        reserve_rows(&mut self.teams, other.teams.len());
        self.teams
            .extend(other.teams.into_iter().map(|row| TeamRow {
                match_id: matches[row.match_id as usize],
                team_id: id(row.team_id),
                opponent_team_id: id(row.opponent_team_id),
                ..row
            }));
    }

    /// Includes spare row slots and the text itself. Allocator rounding is platform dependent.
    pub fn estimated_bytes(&self) -> usize {
        // IndexSet stores a hash beside each value and a separate table of indices.
        // Allow two words per index for control bytes and empty buckets.
        fn set_bytes<T>(set: &IndexSet<T>) -> usize {
            set.capacity() * (size_of::<T>() + 3 * size_of::<usize>())
        }
        size_of::<Self>()
            + self.players.capacity() * size_of::<PlayerRow>()
            + self.teams.capacity() * size_of::<TeamRow>()
            + set_bytes(&self.ids)
            + set_bytes(&self.matches)
            + self.ids.iter().map(|text| text.len()).sum::<usize>()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlayerMatchStatsRecord<Text = String> {
    pub fixture_id: Text,
    pub season: u32,
    pub matchday: u32,
    pub date: Text,
    pub competition: FixtureCompetition,
    pub player_id: Text,
    pub team_id: Text,
    pub opponent_team_id: Text,
    pub home_team_id: Text,
    pub away_team_id: Text,
    pub home_goals: u8,
    pub away_goals: u8,
    pub minutes_played: u8,
    pub goals: u8,
    pub assists: u8,
    pub shots: u8,
    pub shots_on_target: u8,
    pub passes_completed: u8,
    pub passes_attempted: u8,
    pub tackles_won: u8,
    pub interceptions: u8,
    pub fouls_committed: u8,
    pub yellow_cards: u8,
    pub red_cards: u8,
    pub rating: f32,
}

impl<Text> PlayerMatchStatsRecord<Text> {
    fn map_text<'a, T>(&'a self, mut map: impl FnMut(&'a Text) -> T) -> PlayerMatchStatsRecord<T> {
        PlayerMatchStatsRecord {
            fixture_id: map(&self.fixture_id),
            season: self.season,
            matchday: self.matchday,
            date: map(&self.date),
            competition: self.competition.clone(),
            player_id: map(&self.player_id),
            team_id: map(&self.team_id),
            opponent_team_id: map(&self.opponent_team_id),
            home_team_id: map(&self.home_team_id),
            away_team_id: map(&self.away_team_id),
            home_goals: self.home_goals,
            away_goals: self.away_goals,
            minutes_played: self.minutes_played,
            goals: self.goals,
            assists: self.assists,
            shots: self.shots,
            shots_on_target: self.shots_on_target,
            passes_completed: self.passes_completed,
            passes_attempted: self.passes_attempted,
            tackles_won: self.tackles_won,
            interceptions: self.interceptions,
            fouls_committed: self.fouls_committed,
            yellow_cards: self.yellow_cards,
            red_cards: self.red_cards,
            rating: self.rating,
        }
    }
}

impl PlayerMatchStatsRecord<&str> {
    /// The same record with its own copy of each name, to outlive the history.
    pub fn into_owned(self) -> PlayerMatchStatsRecord {
        self.map_text(|text| (*text).to_owned())
    }
}

impl<Id: Copy> PlayerMatchStatsRecord<Id> {
    /// What this record says about the match itself.
    pub fn facts(&self) -> MatchFacts<Id> {
        MatchFacts {
            fixture_id: self.fixture_id,
            season: self.season,
            matchday: self.matchday,
            date: self.date,
            competition: self.competition.clone(),
            home_team_id: self.home_team_id,
            away_team_id: self.away_team_id,
            home_goals: self.home_goals,
            away_goals: self.away_goals,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TeamMatchStatsRecord<Text = String> {
    pub fixture_id: Text,
    pub season: u32,
    pub matchday: u32,
    pub date: Text,
    pub competition: FixtureCompetition,
    pub team_id: Text,
    pub opponent_team_id: Text,
    pub home_team_id: Text,
    pub away_team_id: Text,
    pub goals_for: u8,
    pub goals_against: u8,
    pub possession_pct: u8,
    pub shots: u16,
    pub shots_on_target: u16,
    pub passes_completed: u16,
    pub passes_attempted: u16,
    pub tackles_won: u16,
    pub interceptions: u16,
    pub fouls_committed: u16,
    pub yellow_cards: u8,
    pub red_cards: u8,
}

impl<Text> TeamMatchStatsRecord<Text> {
    fn map_text<'a, T>(&'a self, mut map: impl FnMut(&'a Text) -> T) -> TeamMatchStatsRecord<T> {
        TeamMatchStatsRecord {
            fixture_id: map(&self.fixture_id),
            season: self.season,
            matchday: self.matchday,
            date: map(&self.date),
            competition: self.competition.clone(),
            team_id: map(&self.team_id),
            opponent_team_id: map(&self.opponent_team_id),
            home_team_id: map(&self.home_team_id),
            away_team_id: map(&self.away_team_id),
            goals_for: self.goals_for,
            goals_against: self.goals_against,
            possession_pct: self.possession_pct,
            shots: self.shots,
            shots_on_target: self.shots_on_target,
            passes_completed: self.passes_completed,
            passes_attempted: self.passes_attempted,
            tackles_won: self.tackles_won,
            interceptions: self.interceptions,
            fouls_committed: self.fouls_committed,
            yellow_cards: self.yellow_cards,
            red_cards: self.red_cards,
        }
    }
}

impl TeamMatchStatsRecord<&str> {
    /// The same record with its own copy of each name, to outlive the history.
    pub fn into_owned(self) -> TeamMatchStatsRecord {
        self.map_text(|text| (*text).to_owned())
    }
}

// Only the away club reverses the score in either direction. Old saves can name a third club.
fn orient_score<Id: Eq>(team: Id, away: Id, goals: (u8, u8)) -> (u8, u8) {
    if team == away {
        (goals.1, goals.0)
    } else {
        goals
    }
}

impl<Id: Copy + Eq> TeamMatchStatsRecord<Id> {
    /// What this record says about the match itself: the score is the home and away one, not this
    /// club's first.
    pub fn facts(&self) -> MatchFacts<Id> {
        let (home_goals, away_goals) = orient_score(
            self.team_id,
            self.away_team_id,
            (self.goals_for, self.goals_against),
        );
        MatchFacts {
            fixture_id: self.fixture_id,
            season: self.season,
            matchday: self.matchday,
            date: self.date,
            competition: self.competition.clone(),
            home_team_id: self.home_team_id,
            away_team_id: self.away_team_id,
            home_goals,
            away_goals,
        }
    }
}

/// One fixture can have several accounts in an old save. Each distinct account must survive.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MatchFacts<Id> {
    pub fixture_id: Id,
    pub season: u32,
    pub matchday: u32,
    pub date: Id,
    pub competition: FixtureCompetition,
    pub home_team_id: Id,
    pub away_team_id: Id,
    pub home_goals: u8,
    pub away_goals: u8,
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAYER: &str = concat!(
        r#"{"fixture_id":"final","season":2030,"matchday":7,"date":"2030-06-01","competition":"Cup","#,
        r#""player_id":"keeper","team_id":"red","opponent_team_id":"blue","home_team_id":"red","#,
        r#""away_team_id":"blue","home_goals":3,"away_goals":1,"minutes_played":87,"goals":0,"#,
        r#""assists":1,"shots":2,"shots_on_target":1,"passes_completed":29,"passes_attempted":43,"#,
        r#""tackles_won":4,"interceptions":5,"fouls_committed":6,"yellow_cards":2,"red_cards":1,"rating":7.25}"#
    );
    const TEAM: &str = concat!(
        r#"{"fixture_id":"final","season":2030,"matchday":7,"date":"2030-06-01","competition":"Cup","#,
        r#""team_id":"blue","opponent_team_id":"red","home_team_id":"red","away_team_id":"blue","#,
        r#""goals_for":1,"goals_against":3,"possession_pct":41,"shots":18,"shots_on_target":9,"#,
        r#""passes_completed":423,"passes_attempted":588,"tackles_won":12,"interceptions":13,"#,
        r#""fouls_committed":14,"yellow_cards":3,"red_cards":0}"#
    );

    fn player() -> PlayerMatchStatsRecord {
        serde_json::from_str(PLAYER).unwrap()
    }

    fn team() -> TeamMatchStatsRecord {
        serde_json::from_str(TEAM).unwrap()
    }

    /// Given both kinds of record, when exported, then the old JSON bytes stay in field order.
    #[test]
    fn world_exports_keep_the_original_history_bytes() {
        let stats = StatsState::from_records(vec![player()], vec![team()]);
        let expected = format!(r#"{{"player_matches":[{PLAYER}],"team_matches":[{TEAM}]}}"#);
        assert_eq!(serde_json::to_string(&stats).unwrap(), expected);
    }

    /// Given an old world without team records, when read, then its player survives and teams default to empty.
    #[test]
    fn an_old_world_can_omit_the_team_history() {
        let json = format!(r#"{{"player_matches":[{PLAYER}]}}"#);
        let stats: StatsState = serde_json::from_str(&json).unwrap();
        assert_eq!(
            stats
                .player_matches()
                .map(|r| r.into_owned())
                .collect::<Vec<_>>(),
            vec![player()]
        );
        assert!(stats.team_matches().next().is_none());
    }

    /// Given rows differing only in day or score, when read, then both lists keep each original row in order.
    #[test]
    fn records_that_disagree_about_one_fixture_keep_their_own_facts() {
        let mut later = player();
        later.matchday = 8;
        let mut guest = player();
        guest.team_id = "guest".into();
        guest.opponent_team_id = "guest".into();
        let mut higher = team();
        higher.goals_against = 5;
        let players = vec![later, player(), guest, player()];
        let teams = vec![team(), higher, team()];
        let stats = StatsState::from_records(players.clone(), teams.clone());
        assert_eq!(
            stats
                .player_matches()
                .map(|r| r.into_owned())
                .collect::<Vec<_>>(),
            players
        );
        assert_eq!(
            stats
                .team_matches()
                .map(|r| r.into_owned())
                .collect::<Vec<_>>(),
            teams
        );
    }

    /// Given histories with overlapping names, when merged, then each list matches consecutive recording.
    #[test]
    fn appending_histories_preserves_both_record_orders() {
        let mut next = player();
        next.fixture_id = "earlier".into();
        next.player_id = "striker".into();
        next.date = "2029-09-24".into();
        next.home_team_id = "green".into();
        next.away_team_id = "gold".into();
        next.team_id = next.home_team_id.clone();
        next.opponent_team_id = next.away_team_id.clone();
        let mut club = team();
        club.fixture_id = next.fixture_id.clone();
        club.date = next.date.clone();
        club.home_team_id = next.home_team_id.clone();
        club.away_team_id = next.away_team_id.clone();
        club.team_id = next.away_team_id.clone();
        club.opponent_team_id = next.home_team_id.clone();
        club.goals_for = 6;
        let mut stats = StatsState::from_records(vec![player()], vec![team()]);
        stats.append(StatsState::from_records(
            vec![next.clone(), player()],
            vec![club.clone()],
        ));
        let expected = StatsState::from_records(vec![player(), next, player()], vec![team(), club]);
        assert_eq!(
            stats.player_matches().collect::<Vec<_>>(),
            expected.player_matches().collect::<Vec<_>>()
        );
        assert_eq!(
            stats.team_matches().collect::<Vec<_>>(),
            expected.team_matches().collect::<Vec<_>>()
        );
    }

    /// Given an old export with both lists, when imported and exported, then the bytes stay identical.
    #[test]
    fn both_lists_in_an_old_export_survive_import() {
        let json = format!(r#"{{"player_matches":[{PLAYER},{PLAYER}],"team_matches":[{TEAM}]}}"#);
        let stats: StatsState = serde_json::from_str(&json).unwrap();
        assert_eq!(serde_json::to_string(&stats).unwrap(), json);
    }

    /// Given a match in both directions, when recorded, then all rows share the same facts and names.
    #[test]
    fn both_clubs_and_the_player_share_one_match() {
        let mut home = team();
        std::mem::swap(&mut home.team_id, &mut home.opponent_team_id);
        std::mem::swap(&mut home.goals_for, &mut home.goals_against);
        let stats = StatsState::from_records(vec![player()], vec![team(), home]);
        assert_eq!(stats.matches.len(), 1);
        assert_eq!(stats.ids.len(), 5);
    }

    /// Given a full world season, when each result is appended, then history stays below 15 MB.
    #[test]
    fn a_season_of_match_history_fits_in_fifteen_megabytes() {
        // At the old 110 MB per season even a ten-season career used a gigabyte for history alone.
        const LIMIT: usize = 15_000_000;
        let mut stats = StatsState::default();
        let player = player();
        let team = team();
        for n in 0..9_600 {
            let fixture = format!("fixture-{n:028}");
            let home = format!("club-{:031}", (2 * n) % 512);
            let away = format!("club-{:031}", (2 * n + 1) % 512);
            let date = format!("2030-{:02}-{:02}", n / 28 % 12 + 1, n % 28 + 1);
            let mut players = Vec::new();
            let mut teams = Vec::new();
            for (side, opponent, scored, conceded) in [(&home, &away, 3, 1), (&away, &home, 1, 3)] {
                teams.push(TeamMatchStatsRecord {
                    fixture_id: fixture.clone(),
                    date: date.clone(),
                    home_team_id: home.clone(),
                    away_team_id: away.clone(),
                    team_id: side.clone(),
                    opponent_team_id: opponent.clone(),
                    goals_for: scored,
                    goals_against: conceded,
                    ..team.clone()
                });
                for slot in 0..11 {
                    players.push(PlayerMatchStatsRecord {
                        fixture_id: fixture.clone(),
                        date: date.clone(),
                        player_id: format!("{side}-{:02}", (slot + n / 256) % 25),
                        home_team_id: home.clone(),
                        away_team_id: away.clone(),
                        team_id: side.clone(),
                        opponent_team_id: opponent.clone(),
                        ..player.clone()
                    });
                }
            }
            stats.append(StatsState::from_records(players, teams));
        }
        assert_eq!(stats.player_matches().len(), 211_200);
        assert_eq!(stats.team_matches().len(), 19_200);
        assert_eq!(stats.matches.len(), 9_600);
        assert_eq!(stats.ids.len(), 9600 + 512 + 512 * 25 + 336);
        let bytes = stats.estimated_bytes();
        let text_bytes = (9600 + 512) * 36 + 512 * 25 * 39 + 336 * 10;
        let minimum = 211_200 * size_of::<PlayerRow>()
            + 19_200 * size_of::<TeamRow>()
            + 9_600 * size_of::<MatchFacts<u32>>()
            + text_bytes;
        assert!(bytes >= minimum, "the estimate omits part of the history");
        assert!(bytes < LIMIT, "{bytes} bytes for one season");
    }

    /// Given rows in both lists, when a save seeks past their ends, then neither list has a tail.
    #[test]
    fn a_save_longer_than_memory_has_no_matching_tail() {
        let stats = StatsState::from_records(vec![player()], vec![team()]);
        assert!(stats.player_matches_from(2).next().is_none());
        assert!(stats.team_matches_from(2).next().is_none());
    }

    /// Given a positional pair of arrays accepted by the old reader, when loaded, then both records survive.
    #[test]
    fn positional_history_still_loads() {
        let stats: StatsState = serde_json::from_str(&format!("[[{PLAYER}],[{TEAM}]]")).unwrap();
        assert_eq!(
            stats.player_matches().next().unwrap().into_owned(),
            player()
        );
        assert_eq!(stats.team_matches().next().unwrap().into_owned(), team());
    }

    /// Given a player who changes clubs, when looking up that player, then both spells appear in order.
    #[test]
    fn player_history_follows_the_player_across_clubs() {
        let mut other = player();
        other.player_id = "winger".into();
        let mut transferred = player();
        transferred.team_id = "green".into();
        let stats = StatsState::from_records(vec![player(), other, transferred], vec![]);
        let clubs = stats
            .matches_for_player("keeper")
            .map(|r| r.team_id)
            .collect::<Vec<_>>();
        assert_eq!(clubs, ["red", "green"]);
    }

    /// Given one fixture id used in two seasons, and another match, when the matches of one season of
    /// it are picked, then only that season's records come back, with the answer given for it.
    #[test]
    fn player_matches_are_picked_by_fixture_and_season() {
        let mut next_season = player();
        next_season.season = 2031;
        let mut semi_final = player();
        semi_final.fixture_id = "semi-final".into();
        let stats = StatsState::from_records(vec![next_season, semi_final, player()], vec![]);

        let picked: Vec<_> = stats
            .player_matches_in(|fixture, season| {
                ((fixture, season) == ("final", 2030)).then_some("cup")
            })
            .map(|(answer, record)| (answer, record.into_owned()))
            .collect();

        assert_eq!(picked, [("cup", player())]);
    }

    /// Given a club named on both sides of different rows, when looking it up, then only its own rows count.
    #[test]
    fn club_history_excludes_rows_that_name_the_club_as_opponent() {
        let mut other = team();
        other.team_id = "green".into();
        other.opponent_team_id = "blue".into();
        let stats = StatsState::from_records(vec![], vec![other, team()]);
        let rows = stats
            .matches_for_team("blue")
            .map(|r| r.into_owned())
            .collect::<Vec<_>>();
        assert_eq!(rows, vec![team()]);
    }

    /// Given a player with no records, when looking them up, then no other player's history is returned.
    #[test]
    fn an_unknown_player_has_no_matches() {
        let stats = StatsState::from_records(vec![player()], vec![]);
        assert!(stats.matches_for_player("absent").next().is_none());
    }
}
