//! The game's one seed, and the streams of randomness derived from it.
//!
//! Every random choice the game makes on the day path — a random event, an injury,
//! which way a training session falls, how a match plays out — should come from a
//! generator derived from [`Game::seed`], so the same save played with the same
//! inputs gives the same world, and a game saved and reloaded mid-season carries on
//! exactly as it would have. A call to `rand::rng()` breaks that, because it draws
//! from the operating system and leaves nothing to replay.
//!
//! One seed, stored once on the game, with a stream derived per purpose rather than
//! one generator shared by everything: a stream drawn from a shared generator
//! shifts whenever any other subsystem draws one more number, so adding a feature
//! would silently re-roll every other feature's results.

use rand::{Rng, RngExt, SeedableRng};
use rand_chacha::ChaCha12Rng;

use crate::game::Game;
use crate::stable_hash::stable_hash;

/// Mixed into the id of a save that predates seeds, so its seed is not simply a
/// hash of the id that something else might also be computing.
const UNSEEDED_SAVE_SALT: u64 = 0x5eed_5a7e_0000_0001;

impl Game {
    /// A random generator for one purpose on one day.
    ///
    /// `tag` names the purpose and must carry whatever tells two uses on the same
    /// day apart — `"match/<home>/<away>"`, not `"match"` — because the same tag on
    /// the same date is the same stream by design.
    ///
    /// Nothing here depends on a library's choice of default. The key is expanded
    /// from [`stable_hash`], which promises the same answer on every toolchain, and
    /// the generator is ChaCha12 by name rather than `StdRng`, which rand reserves
    /// the right to change. So a saved career replays the same way after a
    /// dependency bump: `rng_for_is_pinned_to_its_first_draws` fails first if that
    /// stops being true.
    ///
    /// A save replays: the same save, played with the same inputs, gives the same days. So does
    /// a seed: a world generated from one has the same ids all the way down, and the
    /// schedules built on it derive theirs from what they are made of ([`derived_id`]), so
    /// the tags that carry ids are the same in two runs.
    pub fn rng_for(&self, tag: &str, date: &str) -> ChaCha12Rng {
        rng_for_seed(self.seed, tag, date)
    }
}

/// Which of the World Cup's two draws a generator is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorldCupStream {
    /// The draw of the finals field into groups.
    Draw,
    /// The inter-confederation playoff that settles the last places of the finals field. (The
    /// matches themselves are not on this stream: each tie plays on its own, named by its two sides.)
    Settle,
}

impl Game {
    /// The generator for a World Cup year's draw or settling.
    ///
    /// A game from before these were seeded from the game ([`Game::legacy_world_cup_draw`])
    /// gets exactly the stream it always had for the draw and the playoff, keyed by the year alone;
    /// every other game gets its own, from its seed. The legacy streams are `StdRng`,
    /// deliberately: they are the stream an old career was already promised, and the one place
    /// that name stays. The matches themselves are not on either stream: every game plays a tie on that
    /// tie's own, named by its two sides.
    pub fn world_cup_rng(&self, stream: WorldCupStream, year: i32) -> Box<dyn rand::Rng> {
        if self.legacy_world_cup_draw {
            let seed = match stream {
                WorldCupStream::Draw => year as u64,
                WorldCupStream::Settle => u64::from(year.unsigned_abs()) ^ 0xF1FA,
            };
            return Box::new(rand::rngs::StdRng::seed_from_u64(seed));
        }
        let tag = match stream {
            WorldCupStream::Draw => "world-cup/draw",
            WorldCupStream::Settle => "world-cup/settle",
        };
        Box::new(self.rng_for(tag, &year.to_string()))
    }
}

/// A new seed, from the operating system: the one draw the game makes that nothing replays.
///
/// Call it only to start something that then keeps the seed — a world (`WorldData::generation_seed`)
/// or a game (`Game::seed`) — or that is saved whole once made. Everything random after that derives
/// from the kept seed, which is what lets a save replay (#597).
#[expect(
    clippy::disallowed_methods,
    reason = "the sanctioned entropy draw: its caller keeps the seed; owner=#597"
)]
pub fn fresh_seed() -> u64 {
    rand::random()
}

/// A generator from a bare `u64`, for callers handed only a number (a team talk's seed). The
/// same algorithm as [`Game::rng_for`], so nothing on the day path depends on `StdRng`.
pub fn rng_from_u64(seed: u64) -> ChaCha12Rng {
    ChaCha12Rng::seed_from_u64(seed)
}

/// A standard normal draw (Box-Muller): this crate carries no distributions library.
pub(crate) fn standard_normal(rng: &mut impl Rng) -> f64 {
    let first: f64 = 1.0 - rng.random_range(0.0..1.0);
    let second: f64 = rng.random_range(0.0..1.0);
    (-2.0 * first.ln()).sqrt() * (std::f64::consts::TAU * second).cos()
}

/// The standard normal's z at `quantile` (its inverse cumulative distribution), by Acklam's
/// rational approximation (relative error under 1.2e-9). A bell drawn this way from one uniform
/// draw takes as many numbers from a generator as an even draw does, so a stream that switches from
/// one to the other moves nothing drawn after it.
pub(crate) fn standard_normal_at(quantile: f64) -> f64 {
    const A: [f64; 6] = [
        -3.969_683_028_665_376e1,
        2.209_460_984_245_205e2,
        -2.759_285_104_469_687e2,
        1.383_577_518_672_69e2,
        -3.066_479_806_614_716e1,
        2.506_628_277_459_239,
    ];
    const B: [f64; 5] = [
        -5.447_609_879_822_406e1,
        1.615_858_368_580_409e2,
        -1.556_989_798_598_866e2,
        6.680_131_188_771_972e1,
        -1.328_068_155_288_572e1,
    ];
    const C: [f64; 6] = [
        -7.784_894_002_430_293e-3,
        -3.223_964_580_411_365e-1,
        -2.400_758_277_161_838,
        -2.549_732_539_343_734,
        4.374_664_141_464_968,
        2.938_163_982_698_783,
    ];
    const D: [f64; 4] = [
        7.784_695_709_041_462e-3,
        3.224_671_290_700_398e-1,
        2.445_134_137_142_996,
        3.754_408_661_907_416,
    ];
    // Below this quantile (and above its mirror) the tail's own approximation takes over.
    const TAIL: f64 = 0.024_25;

    let p = quantile.clamp(f64::MIN_POSITIVE, 1.0 - f64::EPSILON);
    let tail = |p: f64| {
        let q = (-2.0 * p.ln()).sqrt();
        (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    };
    if p < TAIL {
        tail(p)
    } else if p > 1.0 - TAIL {
        -tail(1.0 - p)
    } else {
        let q = p - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    }
}

/// The standard normal's cumulative distribution at `z` (Abramowitz and Stegun 7.1.26,
/// |error| < 1.5e-7): the board's expected finishes, and tests that hold a generated bell to a
/// normal's shape.
pub(crate) fn normal_cdf(z: f64) -> f64 {
    let x = z.abs() / std::f64::consts::SQRT_2;
    let t = 1.0 / (1.0 + 0.327_591_1 * x);
    let poly = t
        * (0.254_829_592
            + t * (-0.284_496_736
                + t * (1.421_413_741 + t * (-1.453_152_027 + t * 1.061_405_429))));
    let erf = 1.0 - poly * (-x * x).exp();
    if z >= 0.0 {
        0.5 * (1.0 + erf)
    } else {
        0.5 * (1.0 - erf)
    }
}

/// [`Game::rng_for`] for a seed that is not (yet) on a game: a world being built into one.
pub fn rng_for_seed(seed: u64, tag: &str, date: &str) -> ChaCha12Rng {
    let per_purpose = stable_hash(tag.as_bytes(), seed);
    expand_to_rng(stable_hash(date.as_bytes(), per_purpose), per_purpose)
}

impl Game {
    /// [`rng_for`](Self::rng_for) for today's date, which is what nearly every caller
    /// on the day path wants.
    pub fn rng_today(&self, tag: &str) -> ChaCha12Rng {
        let today = self.clock.current_date.format("%Y-%m-%d").to_string();
        self.rng_for(tag, &today)
    }
}

/// A generator for something described by `key` alone, for the builders of news and
/// messages that are handed only what the story is about and have no game to ask.
///
/// The same key is the same stream on every replay, so a builder that draws from it
/// writes the same story each time; different keys are different streams. Like
/// [`variant_for`] it is wording, so it carries no game seed.
pub fn rng_from_key(key: &str) -> ChaCha12Rng {
    expand_to_rng(
        stable_hash(key.as_bytes(), KEYED_STREAM_SALT),
        KEYED_STREAM_SALT,
    )
}

/// Keeps a keyed stream from being the same stream as a `rng_for` on the same text.
const KEYED_STREAM_SALT: u64 = 0x7a51_0000_7a51_0002;

/// Four hashes chained from `word`, each of the one before, make the 32-byte ChaCha key, so
/// every byte of it depends on everything `word` was made from.
fn expand_to_rng(mut word: u64, chain_salt: u64) -> ChaCha12Rng {
    let mut key = [0u8; 32];
    for chunk in key.chunks_exact_mut(8) {
        chunk.copy_from_slice(&word.to_le_bytes());
        word = stable_hash(&word.to_le_bytes(), chain_salt);
    }
    ChaCha12Rng::from_seed(key)
}

/// An id for something built from other things, derived from them: the same parts always give
/// the same id, and different parts give different ones. For schedules and competitions, which
/// are built from teams and dates with no generator or game in reach, and whose ids the order
/// of a day's fixtures can depend on. It has the shape of a v4 UUID, so everything that treats
/// ids as opaque strings is unaffected.
pub fn derived_id(parts: &[&str]) -> String {
    // Each part is written with its length, so no part can run into the next whatever it
    // contains: ("a|b", "c") and ("a", "b|c") are different bytes.
    let mut joined: Vec<u8> = Vec::new();
    for part in parts {
        joined.extend_from_slice(&(part.len() as u64).to_le_bytes());
        joined.extend_from_slice(part.as_bytes());
    }
    let high = stable_hash(&joined, DERIVED_ID_SALT);
    let low = stable_hash(&joined, high);
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&high.to_le_bytes());
    bytes[8..].copy_from_slice(&low.to_le_bytes());
    uuid::Builder::from_random_bytes(bytes)
        .into_uuid()
        .to_string()
}

/// Keeps a derived id from being the same number as any other use of `stable_hash`.
const DERIVED_ID_SALT: u64 = 0x1d1d_1d1d_5eed_0003;

/// Which of `count` phrasings a message is written in, chosen from what the message is.
///
/// Wording is the one random choice that needs no seed: nothing depends on which of two
/// greetings an inbox item uses, and a pick made from `key` — the message's own id, which
/// names the event, the player and the day — is the same on every replay with no
/// generator to thread through every builder. Different events still get different
/// phrasings, because different keys hash differently.
///
/// `count` must be non-zero.
pub fn variant_for(key: &str, count: usize) -> usize {
    (stable_hash(key.as_bytes(), VARIANT_SALT) % count as u64) as usize
}

/// Keeps a phrasing pick from being the same number as any other use of `stable_hash`
/// on the same string.
const VARIANT_SALT: u64 = 0x7a51_0000_7a51_0001;

/// The seed a save written before seeds existed is given when it is first loaded.
///
/// Derived from the save's own id, so the same old save is given the same seed on
/// every machine and every load rather than a fresh random one; that is what lets
/// a bug report against an old save be replayed. It is stored once, on the first
/// load, and read back from then on.
pub fn seed_for_unseeded_save(save_id: &str) -> u64 {
    stable_hash(save_id.as_bytes(), UNSEEDED_SAVE_SALT)
}

#[cfg(test)]
mod tests {
    /// Given the standard normal's exact cumulative shares at whole z from -4 to 4, and at 1.96
    ///       (from the error function, to 16 places), in the middle and in both tails
    /// When each share is turned back into a z
    /// Then it is that z within 1e-6, and the share's mirror (1 - share) gives -z: the inverse of
    ///      the normal's distribution, each of its three pieces included.
    #[test]
    fn a_quantile_turns_into_the_normal_z_it_stands_at() {
        // (z, the share of a standard normal below z). Below 0.02425 or above 0.97575 the tail
        // pieces answer; between them, the middle one.
        const SHARES: [(f64, f64); 10] = [
            (-4.0, 3.167_124_183_311_997e-5),
            (-3.0, 1.349_898_031_630_095_7e-3),
            (-2.0, 2.275_013_194_817_921_6e-2),
            (-1.0, 0.158_655_253_931_457_07),
            (0.0, 0.5),
            (1.0, 0.841_344_746_068_542_9),
            (1.959_963_984_540_053_6, 0.975),
            (2.0, 0.977_249_868_051_820_8),
            (3.0, 0.998_650_101_968_369_9),
            (4.0, 0.999_968_328_758_166_9),
        ];
        for (z, share) in SHARES {
            let back = super::standard_normal_at(share);
            assert!((back - z).abs() < 1e-6, "share {share}: {back}, want {z}");
            let mirrored = super::standard_normal_at(1.0 - share);
            assert!(
                (mirrored + z).abs() < 1e-6,
                "share {}: {mirrored}, want {}",
                1.0 - share,
                -z
            );
        }
    }

    use domain::manager::Manager;
    use rand::RngExt;

    use super::*;
    use crate::clock::GameClock;
    use crate::world::start_date_for_year;

    /// Given a hundred thousand standard normal draws,
    /// When their mean and spread are read,
    /// Then they are 0 and 1: a lean either way would tilt every draw built on them.
    #[test]
    fn the_normal_draw_is_centred_and_unit() {
        let mut dealer = rng_for_seed(11, "normal", "-");
        let draws: Vec<f64> = (0..200_000).map(|_| standard_normal(&mut dealer)).collect();
        let mean = draws.iter().sum::<f64>() / draws.len() as f64;
        let spread =
            (draws.iter().map(|d| (d - mean).powi(2)).sum::<f64>() / draws.len() as f64).sqrt();
        assert!(mean.abs() < 0.01, "mean {mean}");
        assert!((spread - 1.0).abs() < 0.01, "spread {spread}");
    }

    fn draws(mut rng: ChaCha12Rng) -> Vec<u32> {
        (0..8).map(|_| rng.random()).collect()
    }

    fn game_with_seed(seed: u64) -> Game {
        let clock = GameClock::new(
            start_date_for_year(2032)
                .expect("a valid start year")
                .into(),
        );
        let manager = Manager::new(
            "manager".to_string(),
            "A".to_string(),
            "B".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        let mut game = Game::new(clock, manager, vec![], vec![], vec![], vec![]);
        game.seed = seed;
        game
    }

    /// Given a game and a purpose on a day,
    /// When a generator is asked for twice,
    /// Then both give the same numbers in the same order.
    #[test]
    fn the_same_seed_tag_and_date_give_the_same_stream() {
        let game = game_with_seed(7);
        assert_eq!(
            draws(game.rng_for("training", "2032-07-01")),
            draws(game.rng_for("training", "2032-07-01"))
        );
    }

    /// Given two fixtures on the same day,
    /// When each asks for its own generator,
    /// Then they do not share a stream.
    #[test]
    fn two_purposes_on_the_same_day_do_not_share_a_stream() {
        let game = game_with_seed(7);
        assert_ne!(
            draws(game.rng_for("match/fixture-a", "2032-07-01")),
            draws(game.rng_for("match/fixture-b", "2032-07-01"))
        );
    }

    /// Given the same purpose on two days,
    /// When each asks for a generator,
    /// Then they differ, so a daily roll is not the same roll every day.
    #[test]
    fn the_same_purpose_on_another_day_is_another_stream() {
        let game = game_with_seed(7);
        assert_ne!(
            draws(game.rng_for("training", "2032-07-01")),
            draws(game.rng_for("training", "2032-07-02"))
        );
    }

    /// Given two games with different seeds,
    /// When both ask for the same purpose on the same day,
    /// Then the streams differ: the seed is what makes a world its own.
    #[test]
    fn a_different_game_seed_is_a_different_stream() {
        assert_ne!(
            draws(game_with_seed(1).rng_for("training", "2032-07-01")),
            draws(game_with_seed(2).rng_for("training", "2032-07-01"))
        );
    }

    /// Given a story described by a key,
    /// When a generator is made for it, twice,
    /// Then both give the same numbers, and another story's differ.
    #[test]
    fn a_keyed_stream_is_the_same_for_the_same_story_and_another_for_another() {
        assert_eq!(
            draws(rng_from_key("news/roundup/eng-d1/4/2032-09-01")),
            draws(rng_from_key("news/roundup/eng-d1/4/2032-09-01"))
        );
        assert_ne!(
            draws(rng_from_key("news/roundup/eng-d1/4/2032-09-01")),
            draws(rng_from_key("news/roundup/eng-d1/5/2032-09-08"))
        );
    }

    /// Given the parts something is built from,
    /// When an id is derived from them, twice,
    /// Then it is the same, and other parts give another.
    #[test]
    fn a_derived_id_is_the_same_for_the_same_parts_and_another_for_others() {
        let id = derived_id(&["fixture", "league-1", "3", "2032-09-01", "a", "b"]);

        assert_eq!(
            id,
            derived_id(&["fixture", "league-1", "3", "2032-09-01", "a", "b"])
        );
        assert_ne!(
            id,
            derived_id(&["fixture", "league-1", "3", "2032-09-01", "b", "a"])
        );
        assert_ne!(derived_id(&["ab", "c"]), derived_id(&["a", "bc"]));
        // A part that contains the separator must not run into its neighbour.
        assert_ne!(
            derived_id(&["a\u{1f}b", "c"]),
            derived_id(&["a", "b\u{1f}c"])
        );
        assert_eq!(id.len(), 36, "it is shaped like a UUID: {id}");
    }

    /// Given a message key and some phrasings,
    /// When a phrasing is picked, twice,
    /// Then it is the same one and is always one of them — and across many keys every
    ///      phrasing is used, so the wording still varies.
    #[test]
    fn a_phrasing_is_picked_from_the_message_and_is_always_the_same() {
        for count in [2, 3] {
            let picks: Vec<usize> = (0..60)
                .map(|n| variant_for(&format!("low_morale_p{n}_2032-07-01"), count))
                .collect();
            assert_eq!(
                picks,
                (0..60)
                    .map(|n| variant_for(&format!("low_morale_p{n}_2032-07-01"), count))
                    .collect::<Vec<_>>()
            );
            for variant in 0..count {
                assert!(
                    picks.contains(&variant),
                    "phrasing {variant} of {count} never used"
                );
            }
            assert!(picks.iter().all(|&pick| pick < count));
        }
    }

    fn world_cup_draws(game: &Game, stream: WorldCupStream, year: i32) -> Vec<u32> {
        let mut rng = game.world_cup_rng(stream, year);
        (0..8).map(|_| rng.random()).collect()
    }

    /// Given a game that began after World Cups were seeded from the game,
    /// When the draw of a cup year is made twice, and in a game with another seed,
    /// Then the same game draws the same way both times, and another game does not.
    #[test]
    fn a_new_game_draws_its_world_cup_from_its_own_seed() {
        let game = game_with_seed(7);

        assert_eq!(
            world_cup_draws(&game, WorldCupStream::Draw, 2030),
            world_cup_draws(&game, WorldCupStream::Draw, 2030)
        );
        assert_ne!(
            world_cup_draws(&game, WorldCupStream::Draw, 2030),
            world_cup_draws(&game_with_seed(8), WorldCupStream::Draw, 2030)
        );
        assert_ne!(
            world_cup_draws(&game, WorldCupStream::Draw, 2030),
            world_cup_draws(&game, WorldCupStream::Draw, 2034),
            "another cup year is another draw"
        );
        assert_ne!(
            world_cup_draws(&game, WorldCupStream::Draw, 2030),
            world_cup_draws(&game, WorldCupStream::Settle, 2030),
            "the draw and the settling of qualifiers are separate streams"
        );
    }

    /// Given a game from before World Cups were seeded from the game,
    /// When a cup year is drawn, whatever the game's seed,
    /// Then it is drawn exactly as it was then — from the year alone — so a career already
    ///      in progress keeps the field and the groups it was promised.
    #[test]
    fn a_game_from_before_world_cup_seeding_keeps_the_old_draw() {
        let mut old = game_with_seed(7);
        old.legacy_world_cup_draw = true;
        let mut other_seed = game_with_seed(99);
        other_seed.legacy_world_cup_draw = true;

        // Literals, not a fresh `StdRng` beside the code under test: the old stream is what an
        // old career was already promised, so a rand release that changes `StdRng` must fail
        // here rather than agree with itself.
        let was: Vec<u32> = vec![
            3_416_862_163,
            4_267_835_022,
            546_248_139,
            3_256_190_217,
            1_177_078_885,
            2_748_810_605,
            2_160_771_163,
            158_851_240,
        ];
        let settled_was: Vec<u32> = vec![
            3_164_313_946,
            1_821_143_978,
            3_350_856_357,
            3_999_985_304,
            2_445_285_721,
            1_569_008_997,
            695_840_959,
            1_886_828_200,
        ];

        for game in [&old, &other_seed] {
            assert_eq!(world_cup_draws(game, WorldCupStream::Draw, 2030), was);
            assert_eq!(
                world_cup_draws(game, WorldCupStream::Settle, 2030),
                settled_was
            );
        }
    }

    /// Given a known seed, purpose and day,
    /// When the generator is drawn from,
    /// Then the first numbers are these — the values a saved career's future is made of.
    ///
    /// A golden test: it fails the moment the algorithm, the key derivation or the hash
    /// changes, which is the point. Re-pin it only with a save-format bump that says a
    /// replay of older saves is knowingly not preserved.
    #[test]
    fn rng_for_is_pinned_to_its_first_draws() {
        let game = game_with_seed(7);

        assert_eq!(
            draws(game.rng_for("match/home/away", "2032-07-01")),
            vec![
                1_120_400_549,
                2_779_441_353,
                2_431_824_407,
                2_062_034_164,
                2_293_205_624,
                4_017_691_427,
                115_278_181,
                1_475_461_962
            ]
        );
    }

    /// Given a save that predates seeds,
    /// When it is given a seed,
    /// Then the same save always gets the same one, and different saves differ.
    #[test]
    fn an_unseeded_save_is_given_the_same_seed_every_time() {
        assert_eq!(
            seed_for_unseeded_save("save-one"),
            seed_for_unseeded_save("save-one")
        );
        assert_ne!(
            seed_for_unseeded_save("save-one"),
            seed_for_unseeded_save("save-two")
        );
    }

    /// The value is load-bearing: a stored seed decides a whole saved career, so
    /// changing the derivation would quietly re-roll every old save's future.
    /// Pinned rather than described.
    #[test]
    fn the_seed_given_to_an_old_save_is_pinned() {
        assert_eq!(
            seed_for_unseeded_save("save-one"),
            15_686_556_740_451_502_136
        );
    }
}
