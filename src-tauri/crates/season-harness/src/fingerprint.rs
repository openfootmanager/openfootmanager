//! A world reduced to what a replay must reproduce, for comparing two runs.
//!
//! The whole `Game` is here, in its `Debug` form, except what this file leaves out by name. `Debug`
//! and not JSON: the game's JSON is a reader's copy, which hides ratings and skips the archives, the
//! cash journal and the boards. A field added inside one of the game's types is covered as soon as
//! it exists, and one added to `Game` itself does not compile until [`write_world`] says what to do
//! with it.
//!
//! What is left out or rewritten, and why:
//! * `career_token` and `revision` count installs and writes in one process, not the career.
//! * The ids of bids, loan offers and unkeyed cash posts are minted at random. Each becomes a number
//!   by first appearance ([`Ids`]), wherever it is repeated, so which record points at which still
//!   counts.
//! * Hash maps and sets are written in key order. One that is not (a new field) makes two runs of
//!   one seed disagree, so it is noticed rather than missed.
//!
//! A change that adds a field moves every hash. To compare it with its base, name the field as
//! `Type.field` for the run that has it ([`Trail::without`]); do not add it to the list above, which
//! is for good.
//!
//! [`fingerprint`] is one moment. A rollover clears the season's stats and its news, so comparing
//! only how two runs end misses them: [`Trail`] fingerprints the world as the season is played.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Debug;
use std::hash::{DefaultHasher, Hash, Hasher};

use domain::finance::CashPost;
use domain::message::InboxMessage;
use domain::news::NewsArticle;
use domain::player::Player;
use domain::stats::StatsState;
use domain::team::Team;
use ofm_core::end_of_season::EndOfSeasonSummary;
use ofm_core::game::{DayStart, Game};

use crate::driver::SeasonObserver;

/// The whole world, one line per record, in a fixed order. See the module for what is left out.
pub fn fingerprint(game: &Game) -> String {
    let mut lines = Vec::new();
    write_world(game, &mut |section, line| {
        lines.push(format!("{section} {line}"))
    });
    lines.join("\n")
}

/// Hands `write` every line of the world with the field of `Game` it comes from. Each field is
/// written under its own name and at least once, even when it is empty: that is how
/// [`Trail::without`] leaves out one and not its neighbour, and knows a name that is none.
///
/// `Game` is taken apart with no `..`, so a new field is a compile error here.
fn write_world(game: &Game, write: &mut dyn FnMut(&'static str, String)) {
    let Game {
        clock,
        manager,
        manager_id,
        managers,
        teams,
        players,
        staff,
        messages,
        news,
        competitions,
        national_teams,
        followed_region_ids,
        followed_competition_ids,
        league,
        scouting_assignments,
        youth_scouting_assignments,
        scouted_players,
        board_objectives,
        season_context,
        days_since_last_job_offer,
        available_staff_market_last_activity_date,
        vacant_team_days,
        world_history,
        edition_archive,
        retired_players,
        calendar_fingerprint,
        day_start,
        retired_managers,
        archived_messages,
        custom_tactics,
        legacy_tactics_imported,
        gate_settled_from,
        last_season_rollover_on,
        last_season_rollover_journal_len,
        // Counted per process, not part of the career.
        career_token: _,
        revision: _,
        emitted_events,
        extra_translations,
        package_lockfile,
        seed,
        legacy_world_cup_draw,
        cash_journal,
        cash_journal_dirty_ids,
        squad_floor_top_ups,
        board,
        world_year,
    } = game;
    let mut ids = Ids::of(game);

    macro_rules! whole {
        ($($field:ident),* $(,)?) => {
            $(write(stringify!($field), format!("{:?}", $field));)*
        };
    }
    macro_rules! listed {
        ($($field:ident),* $(,)?) => {
            $(each(stringify!($field), $field, write);)*
        };
    }

    let vacant_team_days = in_key_order(vacant_team_days);
    let extra_translations = in_key_order(extra_translations);
    whole!(
        clock,
        manager_id,
        followed_region_ids,
        followed_competition_ids,
        season_context,
        days_since_last_job_offer,
        available_staff_market_last_activity_date,
        vacant_team_days,
        calendar_fingerprint,
        gate_settled_from,
        last_season_rollover_on,
        last_season_rollover_journal_len,
        extra_translations,
        package_lockfile,
        seed,
        legacy_tactics_imported,
        legacy_world_cup_draw,
        manager,
        board,
        world_history,
        world_year,
    );
    write_day_start(day_start, write);
    listed!(managers, competitions, league, national_teams);
    let players = players.iter().map(|player| player_line(player, &mut ids));
    each_line("players", players, write);
    each_line("teams", teams.iter().map(team_line), write);
    let messages = messages
        .iter()
        .map(|message| message_line(message, &mut ids));
    each_line("messages", messages, write);
    let archived = archived_messages
        .iter()
        .map(|message| message_line(message, &mut ids));
    each_line("archived_messages", archived, write);
    each_line("news", news.iter().map(news_line), write);
    listed!(
        staff,
        scouting_assignments,
        youth_scouting_assignments,
        scouted_players,
        board_objectives,
        retired_players,
        retired_managers,
        custom_tactics,
        squad_floor_top_ups,
    );
    each("edition_archive", edition_archive.iter(), write);
    write_cash_journal(cash_journal, cash_journal_dirty_ids, &mut ids, write);
    write_events(emitted_events, &mut ids, write);
}

fn write_day_start(day: &Option<DayStart>, write: &mut dyn FnMut(&'static str, String)) {
    let shown = day.as_ref().map(|day| {
        let mut shown: Vec<_> = day.bracket_fixtures.iter().collect();
        shown.sort_unstable();
        (&day.date, shown)
    });
    write("day_start", format!("{shown:?}"));
}

/// The journal's posts are all of it: its set of clubs is an index of them.
fn write_cash_journal(
    posts: &[CashPost],
    unsaved: &[String],
    ids: &mut Ids,
    write: &mut dyn FnMut(&'static str, String),
) {
    let posts = posts.iter().map(|post| {
        let id = ids.rewrite(&post.id);
        format!("{:?}", CashPost { id, ..post.clone() })
    });
    each_line("cash_journal", posts, write);
    let unsaved = unsaved.iter().map(|id| ids.rewrite(id));
    each_line("cash_journal_dirty_ids", unsaved, write);
}

/// The game keeps these in the order of their text, random ids included, so they are put in order
/// again once those are numbers.
fn write_events(
    announced: &BTreeSet<String>,
    ids: &mut Ids,
    write: &mut dyn FnMut(&'static str, String),
) {
    ids.number_orphans(announced);
    let mut events: Vec<String> = announced.iter().map(|event| ids.rewrite(event)).collect();
    events.sort_unstable();
    each("emitted_events", &events, write);
}

fn each<T: Debug>(
    field: &'static str,
    records: impl IntoIterator<Item = T>,
    write: &mut dyn FnMut(&'static str, String),
) {
    let lines = records.into_iter().map(|record| format!("{record:?}"));
    each_line(field, lines, write);
}

/// Every line, then how many there were, so an empty list is written too.
fn each_line(
    field: &'static str,
    lines: impl Iterator<Item = String>,
    write: &mut dyn FnMut(&'static str, String),
) {
    let mut count = 0;
    for line in lines {
        write(field, line);
        count += 1;
    }
    write(field, format!("{count} in all"));
}

fn in_key_order<V>(map: &HashMap<String, V>) -> BTreeMap<&String, &V> {
    map.iter().collect()
}

/// A player, his bids' and loan offers' random ids as numbers.
fn player_line(player: &Player, ids: &mut Ids) -> String {
    if player.transfer_offers.is_empty() && player.loan_offers.is_empty() {
        return format!("{player:?}");
    }
    let mut player = player.clone();
    for offer in &mut player.transfer_offers {
        offer.id = ids.rewrite(&offer.id);
    }
    for offer in &mut player.loan_offers {
        offer.id = ids.rewrite(&offer.id);
    }
    format!("{player:?}")
}

fn team_line(team: &Team) -> String {
    let mut team = team.clone();
    let roles = std::mem::take(&mut team.player_roles);
    format!("{team:?} roles{:?}", in_key_order(&roles))
}

fn news_line(article: &NewsArticle) -> String {
    let mut article = article.clone();
    let params = std::mem::take(&mut article.i18n_params);
    format!("{article:?} params{:?}", in_key_order(&params))
}

/// A message, the random id of the bid it is about as the number that bid has.
fn message_line(message: &InboxMessage, ids: &mut Ids) -> String {
    let mut message = message.clone();
    message.id = ids.rewrite(&message.id);
    let params = std::mem::take(&mut message.i18n_params);
    let mut notes = Vec::new();
    if let Some(report) = &mut message.context.delegated_renewal_report {
        for case in &mut report.cases {
            notes.push(std::mem::take(&mut case.note_params));
        }
    }
    let notes: Vec<_> = notes.iter().map(in_key_order).collect();
    format!(
        "{message:?} params{:?} notes{notes:?}",
        in_key_order(&params)
    )
}

/// Numbers for the ids minted at random, by first appearance.
///
/// A random id and one derived from the seed are both UUIDs, so the ones that belong to somebody or
/// to a fixture are collected first and written as they are.
struct Ids<'a> {
    seeded: HashSet<&'a str>,
    numbers: HashMap<String, usize>,
}

impl<'a> Ids<'a> {
    fn of(game: &'a Game) -> Self {
        let mut seeded = HashSet::new();
        seeded.extend(game.players.iter().map(|player| player.id.as_str()));
        seeded.extend(
            game.retired_players
                .iter()
                .map(|retired| retired.id.as_str()),
        );
        seeded.extend(game.teams.iter().map(|team| team.id.as_str()));
        seeded.extend(game.staff.iter().map(|member| member.id.as_str()));
        seeded.extend(game.managers.iter().map(|manager| manager.id.as_str()));
        seeded.extend(
            game.retired_managers
                .iter()
                .map(|manager| manager.id.as_str()),
        );
        seeded.insert(game.manager.id.as_str());
        for competition in &game.competitions {
            seeded.insert(competition.id.as_str());
            seeded.extend(competition.fixtures.iter().map(|f| f.id.as_str()));
        }
        for national in &game.national_teams {
            seeded.extend(national.fixtures.iter().map(|f| f.id.as_str()));
        }
        for edition in game.edition_archive.iter() {
            seeded.extend(edition.fixtures.iter().map(|f| f.id.as_str()));
        }
        Self {
            seeded,
            numbers: HashMap::new(),
        }
    }

    /// `text` with every random id in it as its number, a new number for a new id.
    fn rewrite(&mut self, text: &str) -> String {
        let Self { seeded, numbers } = self;
        replace_random(text, seeded, |id| {
            let next = numbers.len();
            let number = *numbers.entry(id.to_string()).or_insert(next);
            format!("<random {number}>")
        })
    }

    /// Numbers the ids that only `events` still hold, their bid or letter being gone.
    ///
    /// The events are in the order of their text, so by first appearance the numbers would follow
    /// the random ids. They go by what each id is in instead. Two ids found in the same places can
    /// change numbers without changing what is written, and which events share an id always counts.
    fn number_orphans(&mut self, events: &BTreeSet<String>) {
        let mut found_in: HashMap<String, Vec<String>> = HashMap::new();
        for event in events {
            let mut orphans = BTreeSet::new();
            replace_random(event, &self.seeded, |id| {
                if !self.numbers.contains_key(id) {
                    orphans.insert(id.to_string());
                }
                String::new()
            });
            for orphan in orphans {
                let place = replace_random(event, &self.seeded, |id| match self.numbers.get(id) {
                    Some(number) => format!("<random {number}>"),
                    None if id == orphan => "<this>".to_string(),
                    None => "<another>".to_string(),
                });
                found_in.entry(orphan).or_default().push(place);
            }
        }
        let mut orphans: Vec<(Vec<String>, String)> = found_in
            .into_iter()
            .map(|(orphan, mut places)| {
                places.sort_unstable();
                (places, orphan)
            })
            .collect();
        orphans.sort_unstable();
        for (_, orphan) in orphans {
            self.numbers.insert(orphan, self.numbers.len());
        }
    }
}

/// `text` with each UUID in it that is not `seeded` as what `written_as` makes of it.
fn replace_random(
    text: &str,
    seeded: &HashSet<&str>,
    mut written_as: impl FnMut(&str) -> String,
) -> String {
    let mut written = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let Some(id) = rest.get(..UUID_LENGTH).filter(|start| is_uuid(start)) else {
            written.push(first);
            rest = &rest[first.len_utf8()..];
            continue;
        };
        if seeded.contains(id) {
            written.push_str(id);
        } else {
            written.push_str(&written_as(id));
        }
        rest = &rest[UUID_LENGTH..];
    }
    written
}

const UUID_LENGTH: usize = 36;

fn is_uuid(text: &str) -> bool {
    text.len() == UUID_LENGTH
        && text.bytes().enumerate().all(|(at, byte)| match at {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

/// A field [`Trail::without`] is to leave out, and how often it has been.
#[derive(Debug)]
struct LeftOut {
    /// As it was asked for: `Type.field`.
    name: String,
    count: usize,
}

impl LeftOut {
    fn is(&self, of: &str, field: &str) -> bool {
        self.name.split_once('.') == Some((of, field))
    }

    /// What follows the field's name and colon, if `text`, inside a record of type `of`, starts
    /// with it.
    fn value_in<'t>(&self, of: &str, text: &'t str) -> Option<&'t str> {
        let (wanted, field) = self.name.split_once('.')?;
        (wanted == of)
            .then(|| text.strip_prefix(field)?.strip_prefix(": "))
            .flatten()
    }
}

/// A `Debug` line without the fields in `left_out`, as it would read had they never been declared,
/// each removal counted. Text inside quotes is never taken for a field.
fn without_fields(line: String, left_out: &mut [LeftOut]) -> String {
    if left_out.is_empty() {
        return line;
    }
    let mut kept = String::with_capacity(line.len());
    // The type of each record, list or map that is open, a list or map having none.
    let mut inside: Vec<String> = Vec::new();
    let mut rest = line.as_str();
    while let Some(first) = rest.chars().next() {
        if first == '"' {
            let end = end_of_quoted(rest);
            kept.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        let at_a_field = kept.ends_with("{ ") || kept.ends_with(", ");
        let of = inside.last().filter(|_| at_a_field);
        let found = match of {
            Some(of) => left_out
                .iter_mut()
                .find_map(|field| field.value_in(of, rest).map(|value| (field, value))),
            None => None,
        };
        let Some((field, value)) = found else {
            match first {
                '{' | '[' | '(' => inside.push(type_before(&kept).to_string()),
                '}' | ']' | ')' => {
                    inside.pop();
                }
                _ => {}
            }
            kept.push(first);
            rest = &rest[first.len_utf8()..];
            continue;
        };
        field.count += 1;
        rest = &value[end_of_value(value)..];
        if let Some(next) = rest.strip_prefix(", ") {
            rest = next;
        } else if kept.ends_with(", ") {
            kept.truncate(kept.len() - ", ".len());
        }
    }
    kept
}

/// The type a bracket that comes next opens a record of: the word `text` ends with, before a space.
fn type_before(text: &str) -> &str {
    text.strip_suffix(' ')
        .and_then(|text| {
            text.rsplit(|c: char| !c.is_alphanumeric() && c != '_')
                .next()
        })
        .unwrap_or_default()
}

/// Where the quoted text `text` starts with ends, its closing quote included.
fn end_of_quoted(text: &str) -> usize {
    let mut escaped = false;
    for (at, character) in text.char_indices().skip(1) {
        match character {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => return at + 1,
            _ => {}
        }
    }
    text.len()
}

/// Where the value of a field ends: at the comma before the next one, or before the space and
/// bracket that close the record.
fn end_of_value(text: &str) -> usize {
    let mut depth = 0;
    let mut at = 0;
    while let Some(character) = text[at..].chars().next() {
        match character {
            '"' => {
                at += end_of_quoted(&text[at..]);
                continue;
            }
            '{' | '[' | '(' => depth += 1,
            '}' if depth == 0 => return text[..at].trim_end().len(),
            '}' | ']' | ')' => depth -= 1,
            ',' if depth == 0 => return at,
            _ => {}
        }
        at += character.len_utf8();
    }
    text.len()
}

/// How often a [`Trail`] looks at the world. Every match's records and both sides of each rollover
/// are in it either way; a weekly one can miss a difference that comes and goes between two looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cadence {
    Daily,
    /// For worlds too large to write out every day.
    Weekly,
}

/// What a run did, as it did it: one line for each look at the world, holding a hash of every part
/// of the game. The first line two runs disagree on gives the day, and the hashes that differ in it
/// give the part.
#[derive(Debug)]
pub struct Trail {
    cadence: Cadence,
    stats: StatsLog,
    lines: Vec<String>,
    left_out: Vec<LeftOut>,
}

impl Trail {
    pub fn new(cadence: Cadence) -> Self {
        Self {
            cadence,
            stats: StatsLog::default(),
            lines: Vec::new(),
            left_out: Vec::new(),
        }
    }

    /// The same trail blind to these fields, each named as `Type.field`: how a run with a new field
    /// is compared with one from before it. `Game.board` is that field of the game; its other
    /// fields, and a field called `board` anywhere else, still count.
    pub fn without(mut self, fields: Vec<String>) -> Self {
        self.left_out = fields
            .into_iter()
            .map(|name| LeftOut { name, count: 0 })
            .collect();
        self
    }

    /// How often each field given to [`Trail::without`] was left out, in that order. None for one
    /// that is misspelt, or that nothing in this world has.
    pub fn left_out(&self) -> impl Iterator<Item = (&str, usize)> {
        self.left_out
            .iter()
            .map(|field| (field.name.as_str(), field.count))
    }

    /// How many matches have been captured.
    pub fn captures(&self) -> usize {
        self.stats.captures()
    }

    /// Every look taken, one line each.
    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    fn look(&mut self, when: &str, game: &Game, summary: Option<&EndOfSeasonSummary>) {
        let mut hashes: BTreeMap<&'static str, DefaultHasher> = BTreeMap::new();
        let left_out = &mut self.left_out;
        let mut add = |part: &'static str, line: String| {
            if let Some(field) = left_out.iter_mut().find(|field| field.is("Game", part)) {
                field.count += 1;
                return;
            }
            let line = without_fields(line, left_out);
            line.hash(hashes.entry(part).or_default());
        };
        write_world(game, &mut add);
        for line in self.stats.take_lines() {
            add("match_records", line);
        }
        if let Some(summary) = summary {
            add("season_summary", format!("{summary:?}"));
        }
        let mut line = when.to_string();
        for (section, hash) in hashes {
            line.push_str(&format!(" {section}:{:016x}", hash.finish()));
        }
        self.lines.push(line);
    }
}

impl SeasonObserver for Trail {
    fn on_stats_captured(&mut self, stats: &StatsState) {
        self.stats.on_stats_captured(stats);
    }

    fn on_day_end(&mut self, game: &Game, season: u32, day: u32) {
        if self.cadence == Cadence::Daily || day.is_multiple_of(7) {
            self.look(&format!("season {season} day {day}"), game, None);
        }
    }

    fn on_before_rollover(&mut self, game: &Game, season: u32) {
        self.look(&format!("season {season} before rollover"), game, None);
    }

    fn on_season_end(&mut self, game: &Game, summary: &EndOfSeasonSummary, season: u32) {
        let when = format!("season {season} after rollover");
        self.look(&when, game, Some(summary));
    }
}

/// What the day's matches handed to the stats store (`on_capture`), which is not part of the game
/// but is written by the same code. A match's records come from a `HashMap`, so within one capture
/// they are put in player order; the order of the captures is the order the matches were applied
/// in and is kept, so a change to it is a change to the run.
#[derive(Debug, Default)]
pub struct StatsLog {
    lines: Vec<String>,
    captures: usize,
}

impl StatsLog {
    /// How many matches have been captured.
    pub fn captures(&self) -> usize {
        self.captures
    }

    /// Every capture seen, in the order the matches were applied: within a capture the player
    /// records by player id, then the team records as they came.
    pub fn fingerprint(&self) -> String {
        self.lines.join("\n")
    }

    /// The lines logged since this was last asked, which the log then forgets.
    fn take_lines(&mut self) -> Vec<String> {
        std::mem::take(&mut self.lines)
    }
}

impl SeasonObserver for StatsLog {
    fn on_stats_captured(&mut self, stats: &StatsState) {
        let mut players: Vec<_> = stats.player_matches().collect();
        players.sort_unstable_by_key(|record| record.player_id);
        self.captures += 1;
        self.lines.push("capture".to_string());
        for record in players {
            self.lines.push(format!("  player_match {record:?}"));
        }
        for record in stats.team_matches() {
            self.lines.push(format!("  team_match {record:?}"));
        }
    }
}

/// The first line two fingerprints or two trails disagree on, so a failure names something to go and
/// look at. A line can hold a whole player, so only what surrounds the difference is shown.
pub fn first_difference(first: &str, second: &str) -> String {
    let Some((a, b)) = first.lines().zip(second.lines()).find(|(a, b)| a != b) else {
        return "the fingerprints differ in length only".to_string();
    };
    let same = a
        .chars()
        .zip(b.chars())
        .take_while(|(left, right)| left == right)
        .count();
    let start: String = a.chars().take(80).collect();
    let around = |line: &str| -> String {
        line.chars()
            .skip(same.saturating_sub(60))
            .take(180)
            .collect()
    };
    format!(
        "in the line that starts {start}\n{}\n  !=\n{}",
        around(a),
        around(b)
    )
}

#[cfg(test)]
mod tests {
    use domain::league::MatchResult;

    use domain::news::NewsArticle;
    use domain::stats::StatsState;

    use super::fingerprint;
    use crate::driver::SeasonObserver;
    use crate::worlds::WorldSpec;

    /// Given two worlds whose only difference is the penalty score of one drawn tie,
    /// When each is fingerprinted,
    /// Then the fingerprints differ — a shootout won on penalties is not the same result
    ///      as one lost, though regulation goals and the team advancing may agree.
    #[test]
    fn a_different_shootout_score_is_a_different_world() {
        let mut won = WorldSpec::gate(1).build().expect("the world builds");
        let fixture = &mut won.competitions[0].fixtures[0];
        fixture.result = Some(MatchResult {
            home_goals: 1,
            away_goals: 1,
            home_penalties: Some(4),
            away_penalties: Some(3),
            ..MatchResult::default()
        });
        let mut narrower = won.clone();
        let result = narrower.competitions[0].fixtures[0]
            .result
            .as_mut()
            .unwrap();
        result.home_penalties = Some(5);

        assert_ne!(fingerprint(&won), fingerprint(&narrower));
    }

    fn built() -> ofm_core::game::Game {
        WorldSpec::gate(1).build().expect("the world builds")
    }

    /// Given the same world built twice,
    /// When each is fingerprinted,
    /// Then the fingerprints are equal, so no field the fingerprint now covers depends on hashing
    ///      order or on a value minted at random.
    #[test]
    fn two_builds_of_one_world_have_one_fingerprint() {
        let (first, second) = (fingerprint(&built()), fingerprint(&built()));
        assert!(
            first == second,
            "{}",
            super::first_difference(&first, &second)
        );
    }

    /// Given a world, and the same world with one field of one player or club changed,
    /// When each is fingerprinted,
    /// Then they differ: the fingerprint sees that field.
    fn assert_sees(change: impl FnOnce(&mut ofm_core::game::Game)) {
        let before = built();
        let mut after = before.clone();
        change(&mut after);
        assert_ne!(fingerprint(&before), fingerprint(&after));
    }

    /// Given a world with no cursor, when the cutoff becomes the start of the
    /// journal, then a replay can distinguish the two same-day fee rules.
    #[test]
    fn it_sees_the_rollover_journal_cursor() {
        assert_sees(|game| game.last_season_rollover_journal_len = Some(0));
    }

    /// Given a world, when a season end is recorded in it, then a replay can tell which season end
    /// its figures count from.
    #[test]
    fn it_sees_the_worlds_year() {
        assert_sees(|game| game.world_year.last_rollover_on = Some("2027-05-25".to_string()));
    }

    #[test]
    fn it_sees_a_players_squad_role() {
        assert_sees(|game| game.players[0].squad_role = domain::player::SquadRole::Youth);
    }

    /// Renews the first contracted player's deal with `change` applied to its terms, the way the
    /// game changes a contract: by recording a movement, since a recorded one cannot be staged over.
    fn renew_first_contracted_player(
        game: &mut ofm_core::game::Game,
        change: impl FnOnce(&mut domain::contract_ledger::ContractRecord),
    ) -> usize {
        let index = game
            .players
            .iter()
            .position(|player| player.contract_end().is_some())
            .expect("the world has a contracted player");
        let player = &mut game.players[index];
        let mut record = domain::contract_ledger::ContractRecord {
            start: player.contract_start().map(str::to_owned),
            end: player.contract_end().map(str::to_owned),
            weekly_wage: player.wage(),
            source: domain::contract_ledger::ContractSource::Renewal,
        };
        change(&mut record);
        let today = game.clock.current_date.format("%Y-%m-%d").to_string();
        let entry = domain::player::PlayerMovementEntry {
            contract: Some(record),
            ..domain::player::PlayerMovementEntry::new(
                today,
                domain::player::PlayerMovementKind::Renewal,
            )
        };
        player.record_movement(entry).expect("the renewal is valid");
        index
    }

    #[test]
    fn it_sees_a_players_wage() {
        assert_sees(|game| {
            let index = renew_first_contracted_player(game, |record| record.weekly_wage += 1);
            assert!(game.players[index].wage() > 0, "the renewal took");
        });
    }

    #[test]
    fn it_sees_a_players_contract_end() {
        assert_sees(|game| {
            let index = renew_first_contracted_player(game, |record| {
                record.end = Some("2099-06-30".to_string());
            });
            assert_eq!(game.players[index].contract_end(), Some("2099-06-30"));
        });
    }

    #[test]
    fn it_sees_a_pending_promise() {
        assert_sees(|game| {
            game.players[0].morale_core.pending_promise = Some(domain::player::PlayerPromise {
                kind: domain::player::PlayerPromiseKind::PlayingTime,
                matches_remaining: 3,
            });
        });
    }

    #[test]
    fn it_sees_a_clubs_tactics_phase() {
        assert_sees(|game| {
            game.teams[0].tactics_phase.tempo = domain::team::Tempo::Patient;
            game.teams[0].tactics_phase.width = domain::team::PitchWidth::Wide;
        });
    }

    #[test]
    fn it_sees_a_clubs_training_focus() {
        assert_sees(|game| {
            game.teams[0].training_focus = match game.teams[0].training_focus {
                domain::team::TrainingFocus::Recovery => domain::team::TrainingFocus::Attacking,
                _ => domain::team::TrainingFocus::Recovery,
            };
        });
    }

    #[test]
    fn it_sees_a_clubs_training_schedule() {
        assert_sees(|game| {
            game.teams[0].training_schedule = match game.teams[0].training_schedule {
                domain::team::TrainingSchedule::Light => domain::team::TrainingSchedule::Intense,
                _ => domain::team::TrainingSchedule::Light,
            };
        });
    }

    #[test]
    fn it_sees_a_clubs_formation() {
        assert_sees(|game| {
            game.teams[0].formation = if game.teams[0].formation == "4-4-2" {
                "3-5-2".to_string()
            } else {
                "4-4-2".to_string()
            };
        });
    }

    #[test]
    fn it_sees_a_clubs_play_style() {
        assert_sees(|game| {
            game.teams[0].play_style = match game.teams[0].play_style {
                domain::team::PlayStyle::Counter => domain::team::PlayStyle::HighPress,
                _ => domain::team::PlayStyle::Counter,
            };
        });
    }

    #[test]
    fn it_sees_a_clubs_training_intensity() {
        assert_sees(|game| {
            game.teams[0].training_intensity = match game.teams[0].training_intensity {
                domain::team::TrainingIntensity::High => domain::team::TrainingIntensity::Low,
                _ => domain::team::TrainingIntensity::High,
            };
        });
    }

    #[test]
    fn it_sees_a_players_tactical_role() {
        assert_sees(|game| {
            let player_id = game.players[0].id.clone();
            game.teams[0]
                .player_roles
                .insert(player_id, domain::team::PlayerRole::BallPlayingKeeper);
        });
    }

    #[test]
    fn it_sees_the_starting_eleven() {
        assert_sees(|game| {
            game.teams[0]
                .starting_xi_ids
                .push("a-player-id".to_string())
        });
    }

    #[test]
    fn it_sees_a_message_in_the_inbox() {
        assert_sees(|game| {
            game.messages.push(domain::message::InboxMessage::new(
                "any-id".to_string(),
                "Subject".to_string(),
                "Body".to_string(),
                "Sender".to_string(),
                "2033-07-02".to_string(),
            ));
        });
    }

    /// The order of a map must not matter: two clubs with the same roles inserted in another
    /// order are one world.
    #[test]
    fn it_does_not_see_the_order_roles_were_assigned_in() {
        let mut one = built();
        let mut other = one.clone();
        let roles = [
            ("p-1", domain::team::PlayerRole::BallPlayingKeeper),
            ("p-2", domain::team::PlayerRole::Standard),
            ("p-3", domain::team::PlayerRole::BallPlayingKeeper),
        ];
        for (id, role) in roles.iter().cloned() {
            one.teams[0].player_roles.insert(id.to_string(), role);
        }
        for (id, role) in roles.iter().rev().cloned() {
            other.teams[0].player_roles.insert(id.to_string(), role);
        }
        assert_eq!(fingerprint(&one), fingerprint(&other));
    }

    fn an_article(headline: &str) -> NewsArticle {
        let mut article = NewsArticle::new(
            "any-id".to_string(),
            headline.to_string(),
            "Body".to_string(),
            "Source".to_string(),
            "2033-07-02".to_string(),
            domain::news::NewsCategory::MatchReport,
        );
        article.id = format!("id-{headline}");
        article
    }

    #[test]
    fn it_sees_the_news_and_the_order_it_is_in() {
        assert_sees(|game| game.news.push(an_article("One")));
        let in_order = |first: &str, second: &str| {
            let mut game = built();
            game.news.push(an_article(first));
            game.news.push(an_article(second));
            fingerprint(&game)
        };
        assert_ne!(in_order("One", "Two"), in_order("Two", "One"));
    }

    #[test]
    fn it_sees_a_squad_floor_top_up() {
        assert_sees(|game| {
            game.squad_floor_top_ups
                .push(ofm_core::squad_floor::SquadFloorTopUp {
                    date: "2033-07-02".to_string(),
                    team_id: "any".to_string(),
                    short: vec![],
                    unfilled: vec![],
                })
        });
    }

    #[test]
    fn it_sees_the_users_satisfaction_and_fan_approval() {
        assert_sees(|game| game.manager.satisfaction -= 1);
        assert_sees(|game| game.manager.fan_approval -= 1);
    }

    /// Given a finished season whose fixtures have been regenerated,
    /// When one archived result differs,
    /// Then the worlds differ: the archive is the only place that season's results still are.
    #[test]
    fn it_sees_a_result_of_a_season_already_archived() {
        let archived = |home_goals: u8| {
            let mut game = built();
            let league = &game.competitions[0];
            let mut fixture = league.fixtures[0].clone();
            fixture.result = Some(MatchResult {
                home_goals,
                ..MatchResult::default()
            });
            let edition = domain::edition_archive::CompletedEdition {
                competition_id: league.id.clone(),
                season: league.season,
                completed_on: "2034-05-20".to_string(),
                champion_id: "champion".to_string(),
                participant_ids: vec![],
                standings: vec![],
                groups: vec![],
                knockout_rounds: vec![],
                fixtures: vec![fixture],
            };
            game.edition_archive.push(edition);
            fingerprint(&game)
        };
        assert_ne!(archived(1), archived(2));
    }

    #[test]
    fn it_sees_a_teams_form() {
        assert_sees(|game| game.teams[0].form.push("W".to_string()));
    }

    fn player_record(player_id: &str, goals: u8) -> domain::stats::PlayerMatchStatsRecord {
        domain::stats::PlayerMatchStatsRecord {
            fixture_id: "fixture".to_string(),
            season: 2033,
            matchday: 1,
            date: "2033-08-01".to_string(),
            competition: domain::league::FixtureCompetition::League,
            player_id: player_id.to_string(),
            team_id: "home".to_string(),
            opponent_team_id: "away".to_string(),
            home_team_id: "home".to_string(),
            away_team_id: "away".to_string(),
            home_goals: 1,
            away_goals: 0,
            minutes_played: 90,
            goals,
            assists: 0,
            shots: 0,
            shots_on_target: 0,
            passes_completed: 0,
            passes_attempted: 0,
            tackles_won: 0,
            interceptions: 0,
            fouls_committed: 0,
            yellow_cards: 0,
            red_cards: 0,
            rating: 6.0,
        }
    }

    fn logged(captures: &[Vec<domain::stats::PlayerMatchStatsRecord>]) -> String {
        let mut log = super::StatsLog::default();
        for records in captures {
            log.on_stats_captured(&StatsState::from_records(records.clone(), vec![]));
        }
        log.fingerprint()
    }

    /// A report's player stats come out of a `HashMap`, in no particular order.
    #[test]
    fn the_stats_log_ignores_the_order_inside_one_capture() {
        let (a, b) = (player_record("a", 1), player_record("b", 0));
        assert_eq!(logged(&[vec![a.clone(), b.clone()]]), logged(&[vec![b, a]]));
    }

    #[test]
    fn the_stats_log_sees_a_record_and_the_order_of_the_captures() {
        let (a, b) = (player_record("a", 1), player_record("b", 0));
        assert_ne!(
            logged(&[vec![a.clone()]]),
            logged(&[vec![player_record("a", 2)]])
        );
        assert_ne!(
            logged(&[vec![a.clone()], vec![b.clone()]]),
            logged(&[vec![b], vec![a]])
        );
    }

    fn team_record(team_id: &str, goals_for: u8) -> domain::stats::TeamMatchStatsRecord {
        domain::stats::TeamMatchStatsRecord {
            fixture_id: "fixture".to_string(),
            season: 2033,
            matchday: 1,
            date: "2033-08-01".to_string(),
            competition: domain::league::FixtureCompetition::League,
            team_id: team_id.to_string(),
            opponent_team_id: "away".to_string(),
            home_team_id: "home".to_string(),
            away_team_id: "away".to_string(),
            goals_for,
            goals_against: 0,
            possession_pct: 50,
            shots: 0,
            shots_on_target: 0,
            passes_completed: 0,
            passes_attempted: 0,
            tackles_won: 0,
            interceptions: 0,
            fouls_committed: 0,
            yellow_cards: 0,
            red_cards: 0,
        }
    }

    fn logged_teams(teams: Vec<domain::stats::TeamMatchStatsRecord>) -> String {
        let mut log = super::StatsLog::default();
        log.on_stats_captured(&StatsState::from_records(vec![], teams));
        log.fingerprint()
    }

    /// The team records are part of what the stats store is handed, as the players' are.
    #[test]
    fn the_stats_log_sees_a_team_record_and_the_order_of_them() {
        assert_ne!(
            logged_teams(vec![team_record("home", 1)]),
            logged_teams(vec![team_record("home", 2)])
        );
        assert_ne!(
            logged_teams(vec![team_record("home", 1), team_record("away", 0)]),
            logged_teams(vec![team_record("away", 0), team_record("home", 1)])
        );
        assert_ne!(
            logged_teams(vec![]),
            logged_teams(vec![team_record("home", 1)])
        );
    }

    /// Where one match's records end and the next's begin is part of the log: two matches that
    /// handed over one record each are not one match that handed over two.
    #[test]
    fn the_stats_log_keeps_the_boundary_between_two_captures() {
        let (a, b) = (player_record("a", 1), player_record("b", 0));
        assert_ne!(
            logged(&[vec![a.clone()], vec![b.clone()]]),
            logged(&[vec![a, b]])
        );
    }

    fn a_message(subject: &str, body: &str, sender: &str) -> domain::message::InboxMessage {
        domain::message::InboxMessage::new(
            "any-id".to_string(),
            subject.to_string(),
            body.to_string(),
            sender.to_string(),
            "2033-07-02".to_string(),
        )
    }

    #[test]
    fn it_sees_who_a_message_is_from() {
        let with_sender = |sender: &str| {
            let mut game = built();
            game.messages.push(a_message("Subject", "Body", sender));
            fingerprint(&game)
        };
        assert_ne!(with_sender("Assistant"), with_sender("Chairman"));
    }

    /// A pipe inside the subject must not read as the boundary between subject and body.
    #[test]
    fn two_messages_that_split_their_text_differently_are_two_messages() {
        let with = |subject: &str, body: &str| {
            let mut game = built();
            game.messages.push(a_message(subject, body, "Assistant"));
            fingerprint(&game)
        };
        assert_ne!(with("A|B", "C"), with("A", "B|C"));
    }

    const RANDOM_A: &str = "0a0a0a0a-1111-4111-8111-0a0a0a0a0a0a";
    const RANDOM_B: &str = "fbfbfbfb-2222-4222-8222-fbfbfbfbfbfb";

    fn offer(id: &str, fee: u64) -> domain::player::TransferOffer {
        domain::player::TransferOffer {
            id: id.to_string(),
            from_team_id: "buyer".to_string(),
            fee,
            wage_offered: 0,
            last_manager_fee: None,
            negotiation_round: 1,
            suggested_counter_fee: None,
            status: domain::player::TransferOfferStatus::Pending,
            date: "2033-07-02".to_string(),
            registration_date: None,
            registration_failure_reason: None,
            closed_on: None,
            club_mood: None,
        }
    }

    /// Two bids for one player with the ids `bids`, a letter about the bid `about`, and both bids
    /// announced.
    fn with_two_bids(bids: [&str; 2], fees: [u64; 2], about: &str) -> String {
        let mut game = built();
        game.players[0].transfer_offers = vec![offer(bids[0], fees[0]), offer(bids[1], fees[1])];
        let mut letter = a_message("Subject", "Body", "Assistant");
        letter.id = format!("transfer_offer_{about}");
        game.messages.push(letter);
        for bid in bids {
            game.emitted_events.insert(format!("transfer_offer_{bid}"));
        }
        fingerprint(&game)
    }

    /// The lines of a player with one loan offer, whose id is `offer_id` and whose borrower pays
    /// `share` percent, and of the notice about the offer `notice_id`.
    fn loan_offer_and_notice(offer_id: &str, notice_id: &str, share: u8) -> (String, String) {
        let mut game = built();
        game.players[0].loan_offers = vec![domain::player::LoanOffer {
            id: offer_id.into(),
            from_team_id: "borrower".into(),
            parent_team_id: "parent".into(),
            start_date: "2033-07-02".into(),
            end_date: "2034-01-01".into(),
            wage_contribution_pct: share,
            buy_option_fee: None,
            last_manager_wage_contribution_pct: None,
            last_manager_end_date: None,
            last_manager_buy_option_fee: None,
            negotiation_round: 1,
            suggested_wage_contribution_pct: None,
            suggested_end_date: None,
            suggested_buy_option_fee: None,
            status: domain::player::LoanOfferStatus::Pending,
            date: "2033-07-02".into(),
            closed_on: None,
        }];
        let mut notice = a_message("Loan", "Offer", "Assistant");
        notice.id = format!("loan_offer_{notice_id}");
        let mut ids = super::Ids::of(&game);
        (
            super::player_line(&game.players[0], &mut ids),
            super::message_line(&notice, &mut ids),
        )
    }

    /// Given a loan offer and its notice, when only the random id of the offer changes, then it is
    /// the same world.
    #[test]
    fn the_random_id_of_a_loan_offer_is_not_a_difference() {
        assert_eq!(
            loan_offer_and_notice(RANDOM_A, RANDOM_A, 40),
            loan_offer_and_notice(RANDOM_B, RANDOM_B, 40)
        );
    }

    /// Given a loan offer, when the borrower pays another share of the wage, then the worlds differ.
    #[test]
    fn a_loan_offers_wage_share_is_a_difference() {
        assert_ne!(
            loan_offer_and_notice(RANDOM_A, RANDOM_A, 40),
            loan_offer_and_notice(RANDOM_B, RANDOM_B, 60)
        );
    }

    /// Given a loan offer, when its notice is about another offer, then the worlds differ.
    #[test]
    fn which_loan_offer_a_notice_is_about_is_a_difference() {
        assert_ne!(
            loan_offer_and_notice(RANDOM_A, RANDOM_A, 40),
            loan_offer_and_notice(RANDOM_B, RANDOM_A, 40)
        );
    }

    /// Given two bids whose ids are minted at random, a letter about the first, and both announced
    /// When the same career is played again and the ids come out the other way round
    /// Then it is the same world, though the announcements are kept in the order of those ids
    #[test]
    fn the_random_ids_of_bids_are_not_a_difference() {
        assert_eq!(
            with_two_bids([RANDOM_A, RANDOM_B], [5, 6], RANDOM_A),
            with_two_bids([RANDOM_B, RANDOM_A], [5, 6], RANDOM_B)
        );
    }

    /// Given two bids and a letter about one of them
    /// When the fee of one differs, or the letter is about the other bid
    /// Then the worlds differ: only the random id itself is hidden
    #[test]
    fn a_bids_terms_and_which_bid_a_letter_is_about_are_differences() {
        let world = with_two_bids([RANDOM_A, RANDOM_B], [5, 6], RANDOM_A);
        assert_ne!(world, with_two_bids([RANDOM_A, RANDOM_B], [5, 7], RANDOM_A));
        assert_ne!(world, with_two_bids([RANDOM_A, RANDOM_B], [5, 6], RANDOM_B));
    }

    /// Two bids that are gone, announced twice each: the first two announcements name `first`, the
    /// others `second`. The id comes first in each, so it decides the order they are kept in.
    fn with_only_announcements(first: [&str; 2], second: [&str; 2]) -> String {
        let mut game = built();
        for (kind, id) in ["opened", "answered"].into_iter().zip(first) {
            game.emitted_events.insert(format!("bid_{id}_{kind}"));
        }
        for (kind, id) in ["closed", "filed"].into_iter().zip(second) {
            game.emitted_events.insert(format!("bid_{id}_{kind}"));
        }
        fingerprint(&game)
    }

    /// Given announcements about bids nothing else in the world still holds
    /// When two of them are about one bid in one world, and about two bids in the other
    /// Then the worlds differ: what was announced decides what is announced again
    #[test]
    fn announcements_that_share_a_bid_that_is_gone_are_not_those_that_do_not() {
        assert_ne!(
            with_only_announcements([RANDOM_A, RANDOM_A], [RANDOM_B, RANDOM_B]),
            with_only_announcements([RANDOM_A, RANDOM_B], [RANDOM_B, RANDOM_A])
        );
    }

    /// Given announcements about bids nothing else in the world still holds
    /// When the same career is played again and the bids' ids come out the other way round
    /// Then it is the same world
    #[test]
    fn the_random_ids_of_bids_that_are_gone_are_not_a_difference() {
        assert_eq!(
            with_only_announcements([RANDOM_A, RANDOM_A], [RANDOM_B, RANDOM_B]),
            with_only_announcements([RANDOM_B, RANDOM_B], [RANDOM_A, RANDOM_A])
        );
    }

    /// Given a message whose id names a player, his own id being drawn from the seed
    /// When it names another player instead
    /// Then the worlds differ: an id that belongs to someone is not taken for a random one
    #[test]
    fn a_message_id_that_names_another_player_is_a_difference() {
        let about = |index: usize| {
            let mut game = built();
            assert!(super::is_uuid(&game.players[index].id), "a seeded UUID");
            let mut message = a_message("Subject", "Body", "Assistant");
            message.id = format!("transfer_interest_{}", game.players[index].id);
            game.messages.push(message);
            fingerprint(&game)
        };
        assert_ne!(about(0), about(1));
    }

    /// Given a payment in the cash journal, its id minted at random
    /// When the id differs, the worlds are the same; when the amount does, or an id that says what
    ///      was paid for, they are not
    /// Then only the random id is hidden
    #[test]
    fn only_the_random_id_of_a_payment_is_hidden() {
        let paid = |id: &str, amount: i64| {
            let mut game = built();
            game.cash_journal.extend([domain::finance::CashPost {
                id: id.to_string(),
                club_id: "club".to_string(),
                amount,
                kind: domain::finance::CashKind::Other,
                date: "2033-07-02".to_string(),
            }]);
            game.cash_journal_dirty_ids.push(id.to_string());
            fingerprint(&game)
        };
        assert_eq!(paid(RANDOM_A, 5), paid(RANDOM_B, 5));
        assert_ne!(paid(RANDOM_A, 5), paid(RANDOM_A, 6));
        assert_ne!(paid("gate_one", 5), paid("gate_two", 5));
    }

    /// Given a world, and the same world installed and written to more often by the process
    /// When each is fingerprinted
    /// Then they are the same: those counters are not part of the career
    #[test]
    fn the_processs_own_counters_are_not_a_difference() {
        let mut game = built();
        let before = fingerprint(&game);
        game.career_token += 1;
        game.revision += 1;
        assert_eq!(before, fingerprint(&game));
    }

    /// Given the maps a message, an article and the world's vacancies are kept in
    /// When the same entries are put in fresh maps, which order them differently
    /// Then the worlds are the same; when one entry differs, they are not
    #[test]
    fn maps_count_by_what_they_hold_and_not_by_their_order() {
        let with = |last: &str| {
            let params = || -> std::collections::HashMap<String, String> {
                (0..20)
                    .map(|n| (format!("key-{n}"), "value".to_string()))
                    .chain([("last".to_string(), last.to_string())])
                    .collect()
            };
            let mut game = built();
            let mut message = a_message("Subject", "Body", "Assistant");
            message.i18n_params = params();
            message.context.delegated_renewal_report =
                Some(domain::message::DelegatedRenewalReportData {
                    success_count: 0,
                    failure_count: 1,
                    stalled_count: 0,
                    cases: vec![domain::message::DelegatedRenewalCaseData {
                        player_id: "p".to_string(),
                        player_name: "P".to_string(),
                        status: "failed".to_string(),
                        agreed_wage: None,
                        agreed_years: None,
                        note_key: None,
                        note_params: params(),
                    }],
                });
            game.messages.push(message);
            let mut article = an_article("One");
            article.i18n_params = params();
            game.news.push(article);
            game.vacant_team_days = (0..20).map(|n| (format!("club-{n}"), n)).collect();
            fingerprint(&game)
        };
        assert_eq!(with("one"), with("one"));
        assert_ne!(with("one"), with("two"));
    }

    /// Given two fixtures alike but for their opponents, "a-b" at home to "c" and "a" to "b-c"
    /// When each is fingerprinted
    /// Then they differ: where one club's id ends and the next begins is part of the line
    #[test]
    fn two_pairings_whose_ids_join_to_the_same_text_are_two_fixtures() {
        let between = |home: &str, away: &str| {
            let mut game = built();
            let fixture = &mut game.competitions[0].fixtures[0];
            fixture.home_team_id = home.to_string();
            fixture.away_team_id = away.to_string();
            fingerprint(&game)
        };
        assert_ne!(between("a-b", "c"), between("a", "b-c"));
    }

    /// Given a player's true potential, which the game's JSON hides, and his season's spells,
    ///       which it skips
    /// When either differs
    /// Then the worlds differ: the fingerprint is not taken from the reader's copy
    #[test]
    fn it_sees_what_the_games_json_leaves_out() {
        assert_sees(|game| game.players[0].potential += 1);
        assert_sees(|game| {
            game.players[0].season_stints.since = Some("2033-09-01".to_string());
        });
    }

    fn give_a_league_goal(game: &mut ofm_core::game::Game) {
        game.players[0].league_stats_by_competition.insert(
            "a-league".to_string(),
            domain::player::PlayerSeasonStats {
                goals: 1,
                ..Default::default()
            },
        );
    }

    /// Given a goal credited in one league on day 1, which the rollover clears
    /// When the run is followed day by day and then rolled over into the same world
    /// Then the trails differ, first at that day and in the players, though both runs end alike
    #[test]
    fn a_trail_sees_a_difference_the_rollover_clears_and_names_its_day() {
        let end = built();
        let run = |change: fn(&mut ofm_core::game::Game)| {
            let mut during = end.clone();
            change(&mut during);
            let mut trail = super::Trail::new(super::Cadence::Daily);
            trail.on_day_end(&during, 1, 1);
            trail.on_season_end(&end, &Default::default(), 1);
            trail.text()
        };
        let (without, with) = (run(|_| {}), run(give_a_league_goal));
        let (without, with): (Vec<&str>, Vec<&str>) =
            (without.lines().collect(), with.lines().collect());

        assert_ne!(without[0], with[0]);
        assert!(with[0].starts_with("season 1 day 1 "));
        assert_eq!(without[1], with[1], "the two runs end in one world");
        let differing: Vec<&str> = without[0]
            .split(' ')
            .zip(with[0].split(' '))
            .filter(|(a, b)| a != b)
            .map(|(a, _)| a.split(':').next().expect("a section name"))
            .collect();
        assert_eq!(differing, ["players"]);
    }

    /// Given a weekly trail and a difference on the season's last day, between two weekly looks
    /// When the season is about to be rolled over
    /// Then the trails differ: that moment is always looked at
    #[test]
    fn a_weekly_trail_still_looks_just_before_the_rollover() {
        let run = |change: fn(&mut ofm_core::game::Game)| {
            let mut game = built();
            change(&mut game);
            let mut trail = super::Trail::new(super::Cadence::Weekly);
            trail.on_day_end(&game, 1, 8);
            assert_eq!(trail.text(), "", "day 8 is not a weekly look");
            trail.on_before_rollover(&game, 1);
            trail.text()
        };
        assert_ne!(run(|_| {}), run(give_a_league_goal));
    }

    /// Given a weekly trail and a match on a day it does not look at
    /// When a player's record from that match differs
    /// Then the trails differ at the next look: no match is dropped between two
    #[test]
    fn a_weekly_trail_keeps_the_matches_of_the_days_between() {
        let game = built();
        let run = |goals: u8| {
            let mut trail = super::Trail::new(super::Cadence::Weekly);
            trail.on_stats_captured(&StatsState::from_records(
                vec![player_record("a", goals)],
                vec![],
            ));
            trail.on_day_end(&game, 1, 3);
            trail.on_day_end(&game, 1, 7);
            trail.text()
        };
        assert_ne!(run(1), run(2));
    }

    /// Given a rollover whose summary names the runners-up for most assists
    /// When only the runner-up differs, the winner and the world after it being the same
    /// Then the trails differ: the awards the season returned are part of the run
    #[test]
    fn a_trail_sees_a_runner_up_in_the_seasons_awards() {
        let game = built();
        let run = |runner_up: &str| {
            let assists = |player: &str, value: f64| ofm_core::season_awards::AwardEntry {
                player_id: player.to_string(),
                value,
                ..Default::default()
            };
            let mut summary = ofm_core::end_of_season::EndOfSeasonSummary::default();
            summary.season_awards.assist_king =
                vec![assists("winner", 12.0), assists(runner_up, 11.0)];
            let mut trail = super::Trail::new(super::Cadence::Daily);
            trail.on_season_end(&game, &summary, 1);
            trail.text()
        };
        assert_ne!(run("second"), run("third"));
    }

    /// Records as they were before a field and as they are with it: first, between two others, and
    /// last, with a value that holds commas, brackets and quotes of its own.
    mod before {
        #[expect(dead_code, reason = "read through Debug only; owner=#849")]
        #[derive(Debug)]
        pub struct Record {
            pub name: &'static str,
            pub goals: u8,
        }
    }
    mod with_first {
        #[expect(dead_code, reason = "read through Debug only; owner=#849")]
        #[derive(Debug)]
        pub struct Record {
            pub added: Vec<Option<&'static str>>,
            pub name: &'static str,
            pub goals: u8,
        }
    }
    mod with_middle {
        #[expect(dead_code, reason = "read through Debug only; owner=#849")]
        #[derive(Debug)]
        pub struct Record {
            pub name: &'static str,
            pub added: (u8, &'static str),
            pub goals: u8,
        }
    }
    mod with_last {
        #[expect(dead_code, reason = "read through Debug only; owner=#849")]
        #[derive(Debug)]
        pub struct Record {
            pub name: &'static str,
            pub goals: u8,
            pub added: Option<super::before::Record>,
        }
    }

    fn without_added(record: impl std::fmt::Debug) -> (String, usize) {
        let mut added = [super::LeftOut {
            name: "Record.added".to_string(),
            count: 0,
        }];
        let line = super::without_fields(format!("{:?}", [Some(record)]), &mut added);
        (line, added[0].count)
    }

    /// Given a record whose text mentions the field's name
    /// When a field is added to it first, in the middle or last, and that name is left out
    /// Then it reads exactly as it did before the field existed, and one value is counted
    #[test]
    fn a_field_left_out_reads_as_if_it_had_never_been_added() {
        const NAME: &str = "O'Neil, added: 3, \"x\" }";
        let base = before::Record {
            name: NAME,
            goals: 2,
        };
        let expected = format!("{:?}", [Some(&base)]);
        assert_eq!(without_added(&base), (expected.clone(), 0));

        let first = with_first::Record {
            added: vec![Some("a, }"), None],
            name: NAME,
            goals: 2,
        };
        let middle = with_middle::Record {
            name: NAME,
            added: (1, "]\""),
            goals: 2,
        };
        let last = with_last::Record {
            name: NAME,
            goals: 2,
            added: Some(before::Record {
                name: "}",
                goals: 1,
            }),
        };
        assert_eq!(without_added(first), (expected.clone(), 1));
        assert_eq!(without_added(middle), (expected.clone(), 1));
        assert_eq!(without_added(last), (expected, 1));
    }

    /// The trail of one look at a world with `change` made to it, told to leave out `without`, and
    /// how often each of those was.
    fn one_look(
        without: &[&str],
        change: fn(&mut ofm_core::game::Game),
    ) -> (String, Vec<(String, usize)>) {
        let mut game = built();
        change(&mut game);
        let names = without.iter().map(|name| name.to_string()).collect();
        let mut trail = super::Trail::new(super::Cadence::Daily).without(names);
        trail.on_day_end(&game, 1, 1);
        let left_out = trail
            .left_out()
            .map(|(name, count)| (name.to_string(), count))
            .collect();
        (trail.text(), left_out)
    }

    /// Given two worlds that differ in one field of a player, and a trail told to leave it out
    /// When each is followed
    /// Then the trails agree; a difference in any other field, or a trail told nothing, still shows
    #[test]
    fn a_trail_told_to_leave_a_field_out_is_blind_to_that_field_only() {
        let left_out = ["Player.league_stats_by_competition"];
        let base = one_look(&left_out, |_| {}).0;

        assert_eq!(base, one_look(&left_out, give_a_league_goal).0);
        assert_ne!(
            base,
            one_look(&left_out, |game| game.players[0].potential += 1).0
        );
        assert_ne!(one_look(&[], |_| {}).0, one_look(&[], give_a_league_goal).0);
    }

    /// Given a trail told to leave out the managers, and one told to leave out the boards
    /// When those differ, and when the user's own manager and his objectives do, which are fields
    ///      beside them
    /// Then only the first are hidden: leaving one field of the game out keeps its neighbours
    #[test]
    fn leaving_out_one_field_of_the_game_keeps_the_one_beside_it() {
        type Change = fn(&mut ofm_core::game::Game);
        let managers = |change: Change| one_look(&["Game.managers"], change).0;
        assert_eq!(
            managers(|_| {}),
            managers(|game| {
                let another = game.manager.clone();
                game.managers.push(another);
            })
        );
        assert_ne!(
            managers(|_| {}),
            managers(|game| game.manager.fan_approval += 1)
        );

        let board = |change: Change| one_look(&["Game.board"], change).0;
        assert_eq!(
            board(|_| {}),
            board(|game| game.board.adoption_version += 1)
        );
        assert_ne!(
            board(|_| {}),
            board(|game| {
                let objective = ofm_core::game::BoardObjective {
                    id: "a".to_string(),
                    description: "b".to_string(),
                    target: 1,
                    objective_type: ofm_core::game::ObjectiveType::Wins,
                    met: false,
                };
                game.board_objectives.push(objective);
            })
        );
    }

    /// Given a club and a manager, who both have a reputation
    /// When a trail is told to leave out the club's
    /// Then a difference in the manager's still shows
    #[test]
    fn a_field_of_the_same_name_on_another_type_is_not_left_out() {
        type Change = fn(&mut ofm_core::game::Game);
        let look = |change: Change| one_look(&["Team.reputation"], change).0;
        assert_eq!(look(|_| {}), look(|game| game.teams[0].reputation += 1));
        assert_ne!(look(|_| {}), look(|game| game.manager.reputation += 1));
    }

    /// Given a trail told to leave out a player's field, a field of the game that is empty, and a
    ///       misspelt name
    /// When it looks at the world
    /// Then each has its own count: only the misspelt one was never left out
    #[test]
    fn each_name_left_out_is_counted_on_its_own() {
        let names = [
            "Player.potential",
            "Game.squad_floor_top_ups",
            "Player.potentail",
        ];

        let counts = one_look(&names, |_| {}).1;

        let found: Vec<(&str, bool)> = counts
            .iter()
            .map(|(name, count)| (name.as_str(), *count > 0))
            .collect();
        assert_eq!(
            found,
            [(names[0], true), (names[1], true), (names[2], false)]
        );
    }
}
