use std::collections::HashSet;

use domain::player::{LoanOfferStatus, Player, SquadRole};
use ofm_core::end_of_season::EndOfSeasonSummary;
use ofm_core::game::Game;
use ofm_core::transfers::{LoanOutlook, loan_outlook};
use season_harness::driver::{RunOptions, SeasonObserver, run_seasons};
use season_harness::worlds::WorldSpec;

fn prospects(game: &Game, season: u32, group: &str, include: fn(&Player) -> bool) {
    let on = game.clock.current_date.date_naive();
    let players: Vec<_> = game
        .players
        .iter()
        .filter(|p| !p.retired && include(p))
        .collect();
    let [six, eight, ten, twelve] = [6, 8, 10, 12].map(|room| {
        players
            .iter()
            .filter(|p| p.potential >= p.ovr.saturating_add(room))
            .count()
    });
    let mut new = 0;
    let mut developing = 0;
    for player in &players {
        match loan_outlook(on.into(), &player.date_of_birth, player.ovr) {
            LoanOutlook::Prospect => new += 1,
            LoanOutlook::Developing => developing += 1,
            LoanOutlook::Established => {}
        }
    }
    println!(
        "P1782 seed={} after={season} date={on} group={group} total={} old6={six} old8={eight} old10={ten} old12={twelve} new={new} developing={developing}",
        game.seed,
        players.len()
    );
}

fn snapshot(game: &Game, season: u32) {
    prospects(game, season, "listed", |p| p.loan_listed);
    prospects(game, season, "club_seniors", |p| {
        p.team_id.is_some() && p.squad_role == SquadRole::Senior
    });
}

#[derive(Default)]
struct Loans {
    seen: HashSet<String>,
    agreed: HashSet<String>,
    offers_this_season: usize,
    agreements_this_season: usize,
}

impl SeasonObserver for Loans {
    fn on_day_end(&mut self, game: &Game, _: u32, _: u32) {
        // The harness manager never answers offers. Count approaches too so a quiet
        // market is distinguishable from a season of unanswered offers.
        for offer in game.players.iter().flat_map(|p| &p.loan_offers) {
            if self.seen.insert(offer.id.clone()) {
                self.offers_this_season += 1;
            }
            // Keep IDs across seasons so an agreement for the next window counts only once.
            if matches!(
                offer.status,
                LoanOfferStatus::Accepted | LoanOfferStatus::PendingRegistration
            ) && self.agreed.insert(offer.id.clone())
            {
                self.agreements_this_season += 1;
            }
        }
    }

    fn on_season_end(&mut self, game: &Game, _: &EndOfSeasonSummary, season: u32) {
        println!(
            "P1782 seed={} season={season} offers={} agreed={}",
            game.seed, self.offers_this_season, self.agreements_this_season
        );
        self.offers_this_season = 0;
        self.agreements_this_season = 0;
    }
}

/// Given the shipped world on two seeds, when two seasons pass, then report
/// prospect counts at both ends and loan agreements in each season.
#[test]
#[ignore = "two full seasons per seed for loan balance measurements"]
fn measure_loan_prospects_and_agreements() {
    for seed in [1, 7] {
        let mut game = WorldSpec::shipped(seed).build().expect("the world builds");
        snapshot(&game, 0);
        run_seasons(&mut game, RunOptions::seasons(2), &mut Loans::default())
            .expect("both seasons finish");
        snapshot(&game, 2);
    }
}
