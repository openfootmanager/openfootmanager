//! Small shared helpers for the game commands: error shaping, and the
//! defaults a new career is created with.

// Runtime commands persist stats via persist_active_game; this helper is
// only used by command tests. Drop the cfg(test) gates if a production
// command needs it again.
#[cfg(test)]
use domain::stats::StatsState;
#[cfg(test)]
use ofm_core::state::StateManager;

/// Surface the first concrete validation error (e.g. *which* country is unknown)
/// rather than a generic "invalid package", so a failed import is diagnosable.
/// Uses the `key?param=value` convention `resolveBackendError` understands (see
/// `src/utils/backendI18n.ts`); the `country` param is localised frontend-side.
pub(crate) fn first_package_error_message(errors: &[ofm_core::generator::PackageError]) -> String {
    let Some(first) = errors.first() else {
        return "be.error.package.invalid".to_string();
    };
    if first.params.is_empty() {
        return first.code.clone();
    }
    let query = first
        .params
        .iter()
        .map(|(key, value)| format!("{}={}", encode_error_param(key), encode_error_param(value)))
        .collect::<Vec<_>>()
        .join("&");
    format!("{}?{}", first.code, query)
}

/// Minimal percent-encoding for error-message query params so the frontend's
/// `URLSearchParams` parse stays intact for ids/names with reserved characters.
fn encode_error_param(value: &str) -> String {
    value
        .chars()
        .map(|c| match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => c.to_string(),
            _ => c.to_string().bytes().map(|b| format!("%{b:02X}")).collect(),
        })
        .collect()
}

pub(crate) fn map_save_manager_lock_error<T>(
    result: std::sync::LockResult<T>,
) -> Result<T, String> {
    result.map_err(|_| crate::SAVE_MANAGER_UNAVAILABLE_ERROR.to_string())
}

#[cfg(test)]
pub(super) fn require_active_stats_state(state: &StateManager) -> Result<StatsState, String> {
    state
        .get_stats_state(|stats| stats.clone())
        .ok_or("be.error.noActiveStatsSession".to_string())
}

/// The name a new career's save file gets, as a translation key plus the
/// manager's name — the same `key?param=value` convention
/// [`first_package_error_message`] uses, resolved by `src/utils/backendI18n.ts`.
///
/// A save the player has renamed is plain text and simply falls back to itself,
/// which is also what every save written before this existed does.
pub(crate) fn default_save_name(manager_name: &str) -> String {
    format!(
        "be.save.defaultName?manager={}",
        encode_error_param(manager_name)
    )
}

/// The name a career gets when it arrives from the other build as a second career (#583): a
/// translation key naming the build it came from, the name it had there and when it was last
/// played there, so two second careers of one career are told apart. A name that is already a
/// second career's key keeps only its own name: the suffix never stacks.
pub(crate) fn second_career_name(own_name: &str, channel: &str, played: &str) -> String {
    let key = if channel == "nightly" {
        COPIED_FROM_NIGHTLY_KEY
    } else {
        COPIED_FROM_STABLE_KEY
    };
    format!(
        "{key}?name={}&played={}",
        encode_error_param(&name_before_any_copy(own_name)),
        encode_error_param(played)
    )
}

const COPIED_FROM_NIGHTLY_KEY: &str = "be.save.copiedFromNightly";
const COPIED_FROM_STABLE_KEY: &str = "be.save.copiedFromStable";

/// The name a career had before it was ever copied as a second career: the `name` inside a
/// second career's key, decoded, or the name itself.
fn name_before_any_copy(name: &str) -> std::borrow::Cow<'_, str> {
    let query = [COPIED_FROM_NIGHTLY_KEY, COPIED_FROM_STABLE_KEY]
        .iter()
        .find_map(|key| name.strip_prefix(key)?.strip_prefix('?'));
    let inner = query.and_then(|query| {
        query
            .split('&')
            .find_map(|pair| pair.strip_prefix("name="))
            .and_then(decode_param)
    });
    match inner {
        Some(inner) => std::borrow::Cow::Owned(inner),
        None => std::borrow::Cow::Borrowed(name),
    }
}

/// The inverse of [`encode_error_param`]. `None` for an escape that is not one.
fn decode_param(value: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(value.len());
    let mut rest = value.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        if byte == b'%' {
            let hex = std::str::from_utf8(tail.get(..2)?).ok()?;
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
            rest = tail.get(2..)?;
        } else {
            bytes.push(byte);
            rest = tail;
        }
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::game::testkit::sample_stats_state;
    use std::sync::Mutex;

    #[test]
    fn require_active_stats_state_returns_backend_key_when_missing() {
        let state = StateManager::new();

        let result = require_active_stats_state(&state);

        assert_eq!(result.unwrap_err(), "be.error.noActiveStatsSession");
    }

    #[test]
    fn require_active_stats_state_clones_active_stats() {
        let state = StateManager::new();
        let stats = sample_stats_state();
        state.set_stats_state(stats.clone());

        let result = require_active_stats_state(&state).unwrap();

        assert_eq!(result.team_matches().len(), stats.team_matches().len());
        assert_eq!(result.player_matches().len(), stats.player_matches().len());
    }

    #[test]
    fn default_save_name_emits_a_translation_key_with_the_manager_name() {
        assert_eq!(
            default_save_name("Jane Doe"),
            "be.save.defaultName?manager=Jane%20Doe"
        );
    }

    /// Given a career called "Treble" played on in the nightly until a given time,
    /// when it arrives in the stable build as a second career,
    /// then its name is the nightly key carrying that name and that time.
    #[test]
    fn a_second_career_is_named_for_the_build_and_time_it_came_from() {
        assert_eq!(
            second_career_name("Treble", "nightly", "2099-03-01T18:00:00+00:00"),
            "be.save.copiedFromNightly?name=Treble&played=2099-03-01T18%3A00%3A00%2B00%3A00"
        );
        assert_eq!(
            second_career_name("Treble", "stable", "2099-03-01T18:00:00+00:00"),
            "be.save.copiedFromStable?name=Treble&played=2099-03-01T18%3A00%3A00%2B00%3A00"
        );
    }

    /// Given a career whose name is the game's default, itself a key with the manager's name,
    /// when it arrives as a second career,
    /// then that key is kept whole inside the new one, encoded, so it still follows the
    /// player's language.
    #[test]
    fn a_second_career_keeps_a_default_name_as_its_key() {
        assert_eq!(
            second_career_name(&default_save_name("Jane Doe"), "nightly", "t"),
            "be.save.copiedFromNightly?name=be.save.defaultName%3Fmanager%3DJane%2520Doe&played=t"
        );
    }

    /// Given a second career that came from the stable build, played on and copied back,
    /// when it arrives in the nightly as a second career again,
    /// then it names only the build it now came from: the suffix never stacks.
    #[test]
    fn a_second_careers_suffix_never_stacks() {
        let from_stable = second_career_name("A&B", "stable", "t1");

        assert_eq!(
            second_career_name(&from_stable, "nightly", "t2"),
            "be.save.copiedFromNightly?name=A%26B&played=t2"
        );
    }

    #[test]
    fn default_save_name_encodes_names_that_would_break_the_query() {
        // `&` and `=` would otherwise split into extra params, and an
        // apostrophe is common enough in real names to be worth pinning.
        assert_eq!(
            default_save_name("A&B=C's"),
            "be.save.defaultName?manager=A%26B%3DC%27s"
        );
    }

    #[test]
    fn map_save_manager_lock_error_returns_backend_key_for_poisoned_mutex() {
        let mutex = Mutex::new(());
        let _ = std::panic::catch_unwind(|| {
            let _guard = mutex.lock().unwrap();
            panic!("poison save manager mutex for test");
        });

        let result = map_save_manager_lock_error(mutex.lock());

        assert_eq!(result.unwrap_err(), crate::SAVE_MANAGER_UNAVAILABLE_ERROR);
    }
}
