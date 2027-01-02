//! Compare DATE_DIGEST lines from the same seed and toolchain on two revisions.
//! OFM_DATE_SEED and OFM_DATE_SEASONS default to 1. No balance baseline is stored.

use domain::league::Fixture;
use ofm_core::end_of_season::EndOfSeasonSummary;
use ofm_core::game::Game;
use season_harness::driver::{RunOptions, SeasonObserver, run_seasons};
use season_harness::worlds::WorldSpec;
use std::hash::{DefaultHasher, Hash, Hasher};

#[derive(Default)]
struct SeasonDates {
    digest: DefaultHasher,
    completed: u32,
}

fn hash_fixtures(fixtures: &[Fixture], hash: &mut DefaultHasher) {
    fixtures.len().hash(hash);
    for fixture in fixtures {
        let score = fixture.result.as_ref().map(|result| {
            (
                result.home_goals,
                result.away_goals,
                result.home_penalties,
                result.away_penalties,
            )
        });
        (
            &fixture.id,
            &fixture.home_team_id,
            &fixture.away_team_id,
            &fixture.date,
            score,
        )
            .hash(hash);
    }
}

impl SeasonDates {
    // Sample each day so an expired contract, cleared news or a replaced draw
    // still contributes. Keep seeded identities, never the random ids of offers in mail.
    fn capture(&mut self, game: &Game) {
        let hash = &mut self.digest;
        serde_json::to_string(&game.clock).unwrap().hash(hash);
        game.competitions.len().hash(hash);
        for competition in &game.competitions {
            (&competition.id, competition.season).hash(hash);
            hash_fixtures(&competition.fixtures, hash);
        }
        game.national_teams.len().hash(hash);
        for national in &game.national_teams {
            national.id.hash(hash);
            hash_fixtures(&national.fixtures, hash);
        }
        game.players.len().hash(hash);
        for player in &game.players {
            (&player.id, &player.date_of_birth, player.contract_end()).hash(hash);
        }
        game.staff.len().hash(hash);
        for member in &game.staff {
            (&member.id, &member.date_of_birth, &member.contract_end).hash(hash);
        }
        game.managers.len().hash(hash);
        for manager in &game.managers {
            (&manager.id, &manager.date_of_birth).hash(hash);
        }
        game.news.len().hash(hash);
        for article in &game.news {
            article.date.hash(hash);
        }
        for mailbox in [&game.messages, &game.archived_messages] {
            mailbox.len().hash(hash);
            for message in mailbox {
                message.date.hash(hash);
            }
        }
    }
}

impl SeasonObserver for SeasonDates {
    fn on_day_end(&mut self, game: &Game, _season: u32, _day: u32) {
        self.capture(game);
    }

    fn on_before_rollover(&mut self, game: &Game, season: u32) {
        assert!(
            game.competitions
                .iter()
                .flat_map(|league| &league.fixtures)
                .any(|fixture| fixture.result.is_some()),
            "no results before rollover {season}"
        );
    }

    fn on_season_end(&mut self, game: &Game, _summary: &EndOfSeasonSummary, season: u32) {
        // The rollover is both the last observation of this season and the
        // opening one of the next. Start a fresh hash so seasons compare independently.
        self.capture(game);
        for edition in game.edition_archive.iter() {
            (
                &edition.competition_id,
                edition.season,
                &edition.completed_on,
            )
                .hash(&mut self.digest);
            hash_fixtures(&edition.fixtures, &mut self.digest);
        }
        self.completed += 1;
        assert_eq!(self.completed, season);
        eprintln!(
            "DATE_DIGEST seed={} season={season} {:016x}",
            game.seed,
            self.digest.finish()
        );
        self.digest = DefaultHasher::new();
        self.capture(game);
    }
}

/// Given a seed and a positive season count, when the generated world plays,
/// then each completed season prints one comparable line including its rollover.
#[test]
#[ignore = "compare identical seeds across revisions in release mode"]
fn each_season_reports_its_dates_and_scores() {
    let seed = std::env::var("OFM_DATE_SEED")
        .unwrap_or_else(|_| "1".into())
        .parse::<u64>()
        .expect("unsigned seed");
    let seasons = std::env::var("OFM_DATE_SEASONS")
        .unwrap_or_else(|_| "1".into())
        .parse::<u32>()
        .expect("unsigned season count");
    assert!(seasons > 0);
    let mut game = WorldSpec::gate(seed).build().expect("generated world");
    let mut dates = SeasonDates::default();
    dates.capture(&game);
    run_seasons(&mut game, RunOptions::seasons(seasons), &mut dates).expect("completed seasons");
    assert_eq!(dates.completed, seasons);
}
