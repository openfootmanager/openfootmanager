//! A country's English name, for the `country` and `nationality` params of a message or article:
//! `countryName` and `normaliseNationality` in `src/lib/countries.ts`, which the screen calls from
//! `resolveCountryParamValue` in `src/utils/backendI18n.ts`.
//! `src/utils/backendTextGolden.json` holds the two sides to the same text.
//!
//! The Rust side has no country library. `src/lib/countryNames.en.json` is the English side of the
//! screen's one, written by `englishCountryTable()` and checked against `countryName` and
//! `normaliseNationality` by `src/lib/countryNames.test.ts`; to change it, regenerate it as that
//! test's header says. Only English is carried, because MCP output is English. So a value the
//! screen reads through another language's country name (`argentine`, through the French name) or
//! through an ISO alpha-3 code (`IRL`) is shown as the backend wrote it. The backend writes ISO
//! alpha-2 codes, football identity codes and English names, and an old save its demonyms as they
//! were, and the table covers all of those.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;

const COUNTRY_NAMES: &str = include_str!("../../../../src/lib/countryNames.en.json");

/// Params that hold a country: the screen names these (`COUNTRY_PARAM_KEYS`).
const COUNTRY_PARAMS: [&str; 2] = ["country", "nationality"];

#[derive(Deserialize, Default)]
struct CountryTable {
    /// Every ISO alpha-2 code and football identity code, with its English name.
    codes: HashMap<String, String>,
    /// Lower case; read without regard to the case written.
    aliases: HashMap<String, String>,
    /// As an old save wrote them: read exactly.
    demonyms: HashMap<String, String>,
    /// Lower case English names; read without regard to the case written.
    names: HashMap<String, String>,
}

fn table() -> &'static CountryTable {
    static TABLE: OnceLock<CountryTable> = OnceLock::new();
    TABLE.get_or_init(|| parse_table(COUNTRY_NAMES))
}

/// The table in `json`. A file that cannot be read is a mistake in the build, which the test
/// `the_embedded_country_table_is_read_and_is_not_empty` fails on; in a running app it is logged
/// (with the reason) and the table is empty, so a country is shown as the backend wrote it,
/// rather than the text resolver panicking.
fn parse_table(json: &str) -> CountryTable {
    serde_json::from_str(json).unwrap_or_else(|error| {
        log::error!("[mcp-text] the embedded country table cannot be read: {error}");
        CountryTable::default()
    })
}

/// A `country` or `nationality` param as the country's English name; any other param as it is.
pub(super) fn country_param(key: &str, value: &str) -> String {
    if !COUNTRY_PARAMS.contains(&key) {
        return value.to_string();
    }
    country_name(value)
}

/// `countryName(value, "en")`: the name of the country `value` stands for, or `value` itself.
fn country_name(value: &str) -> String {
    if value.is_empty() {
        return String::new();
    }
    let code = normalised_nationality(value).to_uppercase();
    match table().codes.get(&code) {
        Some(name) if !name.is_empty() => name.clone(),
        _ => value.to_string(),
    }
}

/// `normaliseNationality(value)`, in the order the screen tries its readings: a code, an alias, a
/// demonym exactly as written, three letters left as they are, then an English country name.
fn normalised_nationality(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let table = table();
    let upper = trimmed.to_uppercase();
    if table.codes.contains_key(&upper) {
        return upper;
    }
    let lower = trimmed.to_lowercase();
    if let Some(code) = table.aliases.get(&lower) {
        return code.clone();
    }
    if let Some(code) = table.demonyms.get(trimmed) {
        return code.clone();
    }
    if trimmed.len() == 3 && trimmed.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return trimmed.to_string();
    }
    match table.names.get(&lower) {
        Some(code) => code.clone(),
        None => trimmed.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Given the country table the build embeds
    /// When it is read
    /// Then every part of it has entries, and a code the screen names is in it
    #[test]
    fn the_embedded_country_table_is_read_and_is_not_empty() {
        let table = table();

        assert!(!table.codes.is_empty(), "no codes");
        assert!(!table.aliases.is_empty(), "no aliases");
        assert!(!table.demonyms.is_empty(), "no demonyms");
        assert!(!table.names.is_empty(), "no names");
        assert_eq!(table.codes.get("BR").map(String::as_str), Some("Brazil"));
    }

    /// Given a table file that cannot be read
    /// When it is parsed
    /// Then the table is empty (and the failure logged), not a panic
    #[test]
    fn a_table_that_cannot_be_read_is_empty() {
        assert!(parse_table("not json").codes.is_empty());
    }

    /// Given an ISO code, in either case
    /// When it is named
    /// Then it is the country's name
    #[test]
    fn a_code_reads_as_its_countrys_name() {
        assert_eq!(country_name("BR"), "Brazil");
        assert_eq!(country_name("br"), "Brazil");
    }

    /// Given a football identity that is no ISO country
    /// When it is named
    /// Then it is the identity's own name
    #[test]
    fn a_football_identity_reads_as_its_name() {
        assert_eq!(country_name("ENG"), "England");
    }

    /// Given an alias, written in lower case, in capitals and in mixed case
    /// When it is named
    /// Then it is the same country whatever the case
    #[test]
    fn an_alias_reads_in_any_case() {
        assert_eq!(country_name("england"), "England");
        assert_eq!(country_name("ENGLAND"), "England");
        assert_eq!(country_name("united Kingdom"), "United Kingdom");
    }

    /// Given a demonym as an old save wrote it, and the same word in lower case
    /// When it is named
    /// Then the first is the country's name and the second is left as written
    #[test]
    fn a_demonym_is_read_as_written() {
        assert_eq!(country_name("Argentine"), "Argentina");
        assert_eq!(country_name("brazilian"), "brazilian");
    }

    /// Given an English country name the library spells another way, and one in lower case
    /// When it is named
    /// Then the table's English-name lookup reads both
    #[test]
    fn an_english_name_is_read_in_any_case() {
        assert_eq!(country_name("Russia"), "Russian Federation");
        assert_eq!(country_name("germany"), "Germany");
        assert_eq!(country_name("GERMANY"), "Germany");
    }

    /// Given a value that is no country, and an empty one
    /// When it is named
    /// Then it stays as written
    #[test]
    fn a_value_that_is_no_country_stays_as_written() {
        assert_eq!(country_name("Atlantis"), "Atlantis");
        assert_eq!(country_name(""), "");
    }

    /// Given the same code under the two names the screen reads and under another
    /// When the params are resolved
    /// Then only `country` and `nationality` are named
    #[test]
    fn only_a_country_or_nationality_param_is_named() {
        assert_eq!(country_param("country", "BR"), "Brazil");
        assert_eq!(country_param("nationality", "BR"), "Brazil");
        assert_eq!(country_param("player", "BR"), "BR");
    }
}
