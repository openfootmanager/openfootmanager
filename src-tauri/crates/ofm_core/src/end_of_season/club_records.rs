use super::{division_roster, ladder_rungs};
use crate::game::Game;
use domain::date::Day;
use domain::league::{League, StandingEntry};
use domain::team::{FinancialTransaction, FinancialTransactionKind, TeamSeasonRecord};
use std::collections::HashSet;

pub(super) struct PrizePayments {
    pub user_division_tier: u32,
    pub user_prize_posted: bool,
    pub renewed_envelope_clubs: HashSet<String>,
}

pub(super) fn record_results_and_pay_prizes(
    game: &mut Game,
    user_team_id: &str,
    last_fixture_date: &str,
    closing: &HashSet<String>,
) -> PrizePayments {
    let divisions = division_standings_with_tiers(game, closing);
    let user_division_tier = divisions
        .iter()
        .find(|division| {
            division
                .standings
                .iter()
                .any(|entry| entry.team_id == user_team_id)
        })
        .map(|division| division.tier)
        .unwrap_or(0);
    let mut user_prize_posted = false;
    let mut renewed_envelope_clubs = HashSet::new();
    for division in divisions {
        let (division_standings, tier, season, competition_id) = (
            division.standings,
            division.tier,
            division.season,
            division.competition_id,
        );
        for (idx, standing) in division_standings.iter().enumerate() {
            let position = (idx + 1) as u32;
            let prize_money = division_prize_money(position, tier);
            let team_id = standing.team_id.clone();
            let prize_posted = if prize_money > 0 {
                let date =
                    Day::parse_lenient(last_fixture_date).unwrap_or_else(|| game.clock.today());
                match crate::finances::post(
                    game,
                    &team_id,
                    prize_money,
                    crate::finances::CashKind::PrizeMoney,
                    date,
                ) {
                    Ok(_) => true,
                    Err(err) => {
                        log::error!("end-of-season prize post failed for {team_id}: {err}");
                        false
                    }
                }
            } else {
                false
            };
            if prize_posted && team_id == user_team_id {
                user_prize_posted = true;
            }
            if let Some(team) = game.teams.iter_mut().find(|t| t.id == team_id) {
                team.history
                    .push(season_record(standing, position, season, &competition_id));
                team.form.clear();

                if prize_posted {
                    team.financial_ledger.push(FinancialTransaction {
                        date: last_fixture_date.to_string(),
                        description: prize_money_ledger_description(season, position),
                        amount: prize_money,
                        kind: FinancialTransactionKind::PrizeMoney,
                    });
                }

                // Match generator::build_team_with_identity's 15% of cash, floored
                // at zero for indebted clubs. Renewal discards unused room and
                // the rollover cursor excludes fees from the season just ended.
                team.transfer_budget = ((team.finance as f64 * 0.15) as i64).max(0);
                renewed_envelope_clubs.insert(team.id.clone());
            }
        }

        crate::reputation::update_team_reputation(game, &division_standings);
    }

    PrizePayments {
        user_division_tier,
        user_prize_posted,
        renewed_envelope_clubs,
    }
}

/// What a club keeps of the season it ended in `league_position` of the league `competition_id`.
pub(crate) fn season_record(
    standing: &StandingEntry,
    league_position: u32,
    season: u32,
    competition_id: &str,
) -> TeamSeasonRecord {
    TeamSeasonRecord {
        season,
        league_position,
        played: standing.played,
        won: standing.won,
        drawn: standing.drawn,
        lost: standing.lost,
        goals_for: standing.goals_for,
        goals_against: standing.goals_against,
        competition_id: competition_id.to_string(),
    }
}

const PRIZE_MONEY_BY_POSITION: [i64; 10] = [
    5_000_000, 3_000_000, 1_500_000, 750_000, 400_000, 300_000, 250_000, 200_000, 175_000, 150_000,
];

const SEASON_PAYOUT_LEDGER_DESCRIPTION_KEY: &str = "be.msg.seasonPayout.ledgerDescription";

fn backend_text_with_params(key: &str, params: [(&str, String); 2]) -> String {
    let mut text = String::from(key);

    for (index, (param_name, param_value)) in params.into_iter().enumerate() {
        text.push(if index == 0 { '?' } else { '&' });
        text.push_str(param_name);
        text.push('=');
        text.push_str(&param_value);
    }

    text
}

// The finishing place goes as a bare number: the frontend writes it as an ordinal in the player's
// language (`ordinal` in `resolveParamValues`), never an English suffix from here.
fn prize_money_ledger_description(season: u32, position: u32) -> String {
    backend_text_with_params(
        SEASON_PAYOUT_LEDGER_DESCRIPTION_KEY,
        [
            ("season", season.to_string()),
            ("position", position.to_string()),
        ],
    )
}

fn prize_money_for_position(position: u32) -> i64 {
    if position == 0 {
        return 0;
    }

    PRIZE_MONEY_BY_POSITION
        .get(position.saturating_sub(1) as usize)
        .copied()
        .unwrap_or(150_000)
}

/// Prize money for a finishing position, halved for each tier below the top
/// flight (tier 0 = top division).
pub(super) fn division_prize_money(position: u32, tier: u32) -> i64 {
    prize_money_for_position(position) >> tier
}

/// A division whose season has just been played out: its final table, how far
/// down its own pyramid it sits, and the season it belongs to.
pub(crate) struct FinishedDivision {
    pub(crate) competition_id: String,
    pub(crate) standings: Vec<StandingEntry>,
    tier: u32,
    pub(crate) season: u32,
}

/// Final standings for every league-table competition that is closing,
/// falling back to the legacy single league.
///
/// Tier is the division's rank among *all* the leagues sharing a country,
/// not just the finished ones. Ranking the finished ones alone made a second
/// division the top flight whenever the first was still playing, and prize
/// money is halved per tier, so its champion banked a top-flight 5,000,000
/// instead of 2,500,000.
///
/// Each division also carries its own season. The caller used to stamp every
/// record with the *user's* season, which mislabels a foreign league running on
/// another calendar: its 2034 results were recorded as 2035.
pub(crate) fn division_standings_with_tiers(
    game: &Game,
    closing: &HashSet<String>,
) -> Vec<FinishedDivision> {
    if game.competitions.is_empty() {
        return game
            .league
            .iter()
            .map(|league| FinishedDivision {
                competition_id: league.id.clone(),
                standings: league.sorted_standings(),
                tier: 0,
                season: league.season,
            })
            .collect();
    }

    let rungs = ladder_rungs(game);
    let replaced = halves_replaced_by_the_next_season(game, &rungs, closing);
    let mut divisions: Vec<FinishedDivision> = rungs
        .into_iter()
        .chain(replaced)
        // Ranked, but nothing to pay out or record yet.
        .filter(|(_, league)| closing.contains(&league.id))
        .filter(|(_, league)| !another_half_is_to_come(game, league, closing))
        .map(|(tier, league)| FinishedDivision {
            competition_id: league.id.clone(),
            standings: league.sorted_standings(),
            tier,
            season: league.season,
        })
        .collect();
    let standalone = standalone_leagues(game);
    for league in standalone {
        if !closing.contains(&league.id) {
            continue;
        }
        divisions.push(FinishedDivision {
            competition_id: league.id.clone(),
            standings: league.sorted_standings(),
            tier: 0,
            season: league.season,
        });
    }
    divisions
}

fn is_other_half(half: &League, table: &League) -> bool {
    table.id != half.id
        && table.country_id == half.country_id
        && !half.participant_ids.is_empty()
        && crate::world::ladder::is_ladder_table(table)
        && division_roster(table) == division_roster(half)
}

/// The year of a split season is paid when its last half closes.
fn another_half_is_to_come(game: &Game, half: &League, closing: &HashSet<String>) -> bool {
    game.competitions.iter().any(|table| {
        table.season == half.season && !closing.contains(&table.id) && is_other_half(half, table)
    })
}

/// In careers begun when the halves overlapped, the opening half of the next season has taken the
/// closing half's rung by the time it ends. The closing half still owes the year's prizes, unless
/// both end the same season, as they do for a manager in that country: a season pays once.
fn halves_replaced_by_the_next_season<'a>(
    game: &'a Game,
    rungs: &[(u32, &'a League)],
    closing: &HashSet<String>,
) -> Vec<(u32, &'a League)> {
    let ends_now = |table: &&League| {
        crate::world::ladder::is_ladder_table(table) && closing.contains(&table.id)
    };
    game.competitions
        .iter()
        .filter(ends_now)
        .filter_map(|table| {
            rungs
                .iter()
                .find(|(_, rung)| {
                    rung.season > table.season
                        && !closing.contains(&rung.id)
                        && is_other_half(table, rung)
                })
                .map(|(tier, _)| (*tier, table))
        })
        .collect()
}

/// The leagues that belong to no country, each its own top flight.
fn standalone_leagues(game: &Game) -> Vec<&League> {
    game.competitions
        .iter()
        .filter(|competition| crate::world::ladder::is_ladder_table(competition))
        .filter(|league| league.country_id.is_none())
        .collect()
}
