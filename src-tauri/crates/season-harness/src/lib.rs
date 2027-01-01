//! Plays a generated world through consecutive seasons, by the same code paths
//! the game uses, and checks what has to stay true.
//!
//! The bugs that reach players are whole-world, multi-season bugs: promotion
//! that never runs, a season that cannot be rolled over, a fixture nobody ever
//! plays. A unit test does not see them because it builds the state it then
//! checks. This crate builds a world the way a new career does, advances it a
//! day at a time through `ofm_core::turn`, rolls each finished season over with
//! `ofm_core::end_of_season::advance_to_next_season`, and asks the rules after
//! every step.
//!
//! It drives the game and adds no game logic of its own: a rule that is a game
//! rule lives in `ofm_core` and is called from here, so the harness cannot
//! disagree with the game about what the rule is.
//!
//! * [`worlds`] builds the world a run plays in.
//! * [`calendar`] asks whether a generated calendar is clash-free, and reloads a game.
//! * [`debt`] reports the computer clubs below zero in the bank.
//! * [`distribution`] reports how many of the world's players are S and A tier, season by season.
//! * [`divisions`] finds the domestic divisions and how far apart the clubs of each are.
//! * [`driver`] is the loop, and the only place that advances the game.
//! * [`fingerprint`] reduces a world to what a replay must reproduce.
//! * [`market_values`] reports what players are valued at and what clubs pay for them.
//! * [`played`] hands out the matches a run has played, each once.
//! * [`pyramid`] reports the age bands of the world's players.
//! * [`reputation`] reports where the S and A players play, by the club's reputation.
//! * [`world_year`] reports what each rollover does to the whole world, and what it leaves in play.
//! * [`invariants`] are the rules, held to after every day and every rollover.

pub mod ageing;
pub mod board_fit;
pub mod calendar;
pub mod debt;
pub mod distribution;
pub mod divisions;
pub mod driver;
pub mod economy;
pub mod fingerprint;
pub mod invariants;
pub mod market_values;
pub mod played;
pub mod pyramid;
pub mod reputation;
pub mod staff_churn;
pub mod staff_distribution;
pub mod wage_budget;
pub mod world_year;
pub mod worlds;
