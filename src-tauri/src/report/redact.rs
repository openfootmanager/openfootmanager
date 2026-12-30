//! Taking the person out of the log before it leaves their machine.
//!
//! The app logs its database path on every launch, and on every platform that path runs through
//! the user's home directory, so their account name is written down each time the game starts.
//! `docs/BETA_TESTING_GUIDE.md` once told testers the logs held no personal information; it now
//! says this, and that the in-game report is the copy with it removed.
//!
//! Two rules, and the difference between them is deliberate.
//!
//! The **home directory** is replaced wherever it appears. It is long, unambiguous, and there is
//! no sentence in which it occurs by accident.
//!
//! The **user name and host name** are replaced only as whole words, and only when they are
//! distinctive enough to be worth replacing at all. A blanket substring replacement is actively
//! harmful here: an account called `root`, `admin` or `pi` — all of them common — would rewrite
//! every occurrence inside ordinary words, turning "root cause" into "<user> cause" and corrupting
//! the very diagnostics the report exists to carry. Those names also identify nobody, so the
//! trade is one-sided: real corruption in exchange for no real privacy.

use std::collections::BTreeSet;
use std::ops::Range;

/// Names too generic to be worth redacting, and too damaging to redact blindly.
const GENERIC_NAMES: &[&str] = &[
    "root",
    "admin",
    "administrator",
    "user",
    "guest",
    "test",
    "pi",
    "ubuntu",
    "debian",
    "localhost",
    "default",
    // Structural words, not account names in any practical sense. An account called one of these
    // would still be caught by its home directory, which is the rule that does the real work.
    "null",
    "none",
    "true",
    "false",
    "unknown",
    "system",
    "public",
];

/// Shorter than this and a name is more likely to collide with ordinary text than to identify
/// anyone.
const MIN_NAME_LEN: usize = 4;

pub struct Redactor {
    /// Longest first, so a home directory is replaced before the user name nested inside it.
    paths: Vec<String>,
    /// Longest first too, so a host's full name is replaced before its bare name inside it.
    names: Vec<String>,
}

impl Redactor {
    /// Build from explicit values. The command layer uses [`Redactor::from_environment`]; tests
    /// use this, so none of them depend on who is running them.
    pub fn new(home: Option<&str>, user: Option<&str>, host: Option<&str>) -> Self {
        let mut paths: Vec<String> = Vec::new();
        if let Some(home) = home.map(str::trim).filter(|h| h.len() >= MIN_NAME_LEN) {
            paths.extend(path_spellings(home));
        }
        // Longest first, and deduplicated: a path that spells the same on two routes would
        // otherwise be searched for twice, and a shorter spelling nested inside a longer one must
        // not be replaced first.
        paths.sort_by_key(|p| std::cmp::Reverse(p.len()));
        paths.dedup();

        // A host by its full name and by the part before the first dot, each kept on its own
        // merits: macOS reports `Name.local` and a Linux /etc/hostname may hold a domain name,
        // while a log line usually carries the bare name. A bare name too short to redact must
        // not take the full name with it (#1665).
        let host = host.map(str::trim);
        let bare_host = host.and_then(|full| full.split('.').next());
        let names: BTreeSet<String> = [user, host, bare_host]
            .into_iter()
            .flatten()
            .map(str::trim)
            .filter(|name| name.len() >= MIN_NAME_LEN)
            .filter(|name| !GENERIC_NAMES.contains(&name.to_ascii_lowercase().as_str()))
            .map(str::to_owned)
            .collect();
        let mut names: Vec<String> = names.into_iter().collect();
        names.sort_by_key(|name| std::cmp::Reverse(name.len()));

        Self { paths, names }
    }

    /// Register another directory whose path must not leave the machine.
    ///
    /// `XDG_DATA_HOME` and friends can put the app's own data, log and cache directories outside
    /// `$HOME`, and then the home rule never sees them. The log directory matters most: it is
    /// printed on the preview screen, directly underneath the promise that identity has been taken
    /// out.
    pub fn add_path(&mut self, path: &str) {
        let path = path.trim();
        if path.len() < MIN_NAME_LEN {
            return;
        }
        self.paths.extend(path_spellings(path));
        // Longest first again: a directory nested inside one already registered must not be
        // replaced before its parent.
        self.paths.sort_by_key(|p| std::cmp::Reverse(p.len()));
        self.paths.dedup();
    }

    pub fn from_environment() -> Self {
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .ok();
        let user = std::env::var("USER")
            .or_else(|_| std::env::var("USERNAME"))
            .ok();
        // Three sources, because no one of them covers every platform. Windows publishes the
        // machine name as COMPUTERNAME and has neither of the others.
        //
        // macOS has none of the three: a GUI app is started by launchd with no HOSTNAME in its
        // environment, and there is no /etc/hostname to read. There the system is asked
        // (`system_host_name`, one call, no process spawned). A name shorter than MIN_NAME_LEN or on
        // the generic list is still kept, so `reportBug.itemLogsDesc` says "where the system
        // reports it" rather than promising it outright. The home folder and the account name,
        // which are the parts that actually appear in a log line, are not best-effort.
        let host = host_name(
            [
                std::env::var("HOSTNAME").ok(),
                std::env::var("COMPUTERNAME").ok(),
                std::fs::read_to_string("/etc/hostname").ok(),
            ],
            system_host_name,
        );
        Self::new(
            home.as_deref(),
            user.as_deref(),
            host.as_deref().map(str::trim),
        )
    }

    /// Redact free text: a log line, a panic message, what the player typed.
    pub fn apply(&self, text: &str) -> String {
        self.redact(text, is_whole_word)
    }

    /// Redact a file that is JSON as a whole, keeping its field names so that it still parses.
    ///
    /// Never for free text, not even a log line that quotes some JSON: in `profile "alice": access
    /// denied` the account name reads exactly like a field name, and would be kept.
    pub fn apply_to_json(&self, json: &str) -> String {
        self.redact(json, |json, found| {
            is_whole_word(json, found)
                && !is_json_key(json, found)
                && !starts_in_an_escape(json, found)
        })
    }

    fn redact(&self, text: &str, is_name: impl Fn(&str, &Range<usize>) -> bool) -> String {
        let mut out = text.to_owned();
        for path in &self.paths {
            out = replace_spellings(&out, path, "~", |_, _| true);
        }
        for name in &self.names {
            out = replace_spellings(&out, name, "<redacted>", &is_name);
        }
        out
    }
}

/// The machine's name as the operating system reports it, where asking cannot fail the game.
///
/// On Unix that is `uname`'s node name, which cannot fail. Windows is not asked: `gethostname`
/// panics there when the name changes between its two calls, and a panic would be reported as a
/// crash; COMPUTERNAME names the machine on Windows anyway.
#[cfg(unix)]
fn system_host_name() -> Option<String> {
    gethostname::gethostname().into_string().ok()
}

#[cfg(not(unix))]
fn system_host_name() -> Option<String> {
    None
}

/// The machine's name: the first of `named` that is set, else what `system` reports, as it is
/// written there. [`Redactor::new`] redacts both it and its bare name.
fn host_name(
    named: [Option<String>; 3],
    system: impl FnOnce() -> Option<String>,
) -> Option<String> {
    let full = named
        .into_iter()
        .flatten()
        .map(|name| name.trim().to_string())
        .find(|name| !name.is_empty())
        .or_else(|| system().map(|name| name.trim().to_string()))?;
    (!full.is_empty()).then_some(full)
}

/// Every way the separators of one sensitive path can be written by the time it reaches a log line.
///
/// Missing any single spelling ships the whole home directory, so this is deliberately generous —
/// a spelling that never occurs costs one failed search. Percent-encoding is not listed here:
/// [`spelled_length`] reads it wherever it occurs.
///
/// - `{:?}` of a `Path` goes through `OsStr` Debug and `char::escape_debug`, which DOUBLES every
///   backslash. That is how `game_database.rs` writes the save path on every launch, and
///   `serde_json` and the frontend's `JSON.stringify` produce the same doubled form.
/// - **Doubled twice.** A panic message that already holds a `{:?}` path is itself serialised
///   into `last-crash.json`, and the escaping runs a second time over the escapes.
/// - Forward slashes turn up when a path came from a URL rather than from `Path`.
fn path_spellings(path: &str) -> Vec<String> {
    let mut spellings = vec![path.to_owned()];
    if path.contains('\\') {
        spellings.push(path.replace('\\', "/"));
        spellings.push(path.replace('\\', "\\\\"));
        spellings.push(path.replace('\\', "\\\\\\\\"));
    }
    spellings
}

/// True when the match is the *key* of a JSON object member, rather than a value.
///
/// An account name that happens to be an ordinary word — `message`, `thread`, `error`, `path` —
/// would otherwise rewrite the field names of `diagnostics.json` and `last-crash.json`, and leave a
/// file nothing can parse. That costs the whole report: the crash record is the part a triager
/// reads first. A quote inside a JSON string is escaped, so only a real key matches.
fn is_json_key(json: &str, found: &Range<usize>) -> bool {
    json[..found.start].ends_with('"')
        && json[found.end..]
            .strip_prefix('"')
            .is_some_and(|rest| rest.trim_start().starts_with(':'))
}

/// True when the first letter of the match is the `n` of a JSON line break or its like, so that
/// replacing it would leave a lone backslash and a file that does not parse. After an even number
/// of backslashes it is a letter: they stand for backslashes of their own, as in a Windows path.
fn starts_in_an_escape(json: &str, found: &Range<usize>) -> bool {
    let before = &json.as_bytes()[..found.start];
    before
        .iter()
        .rev()
        .take_while(|&&byte| byte == b'\\')
        .count()
        % 2
        == 1
}

/// True when the match is not part of a longer word, which must be left alone.
fn is_whole_word(text: &str, found: &Range<usize>) -> bool {
    let bytes = text.as_bytes();
    !ends_inside_a_word(&bytes[..found.start]) && !starts_inside_a_word(&bytes[found.end..])
}

/// The next character may be percent-encoded too: `alice%5Fbackup` is the word `alice_backup`.
fn starts_inside_a_word(text: &[u8]) -> bool {
    percent_decoded(text)
        .or(text.first().copied())
        .is_some_and(is_word_byte)
}

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// The last character of an escape is a letter or a digit but no part of the word after it: the
/// `F` of `%2Falice`, or the `n` of a line break written `\nalice` in JSON and `{:?}` output.
fn ends_inside_a_word(text: &[u8]) -> bool {
    if let [.., b'\\', b'n' | b'r' | b't'] = text {
        return false;
    }
    let escaped = text
        .len()
        .checked_sub(3)
        .and_then(|start| percent_decoded(&text[start..]));
    escaped.or(text.last().copied()).is_some_and(is_word_byte)
}

/// The byte a leading `%2F` stands for, in either case of hex.
fn percent_decoded(text: &[u8]) -> Option<u8> {
    let [b'%', high, low, ..] = text else {
        return None;
    };
    let high = char::from(*high).to_digit(16)?;
    let low = char::from(*low).to_digit(16)?;
    u8::try_from(high * 16 + low).ok()
}

/// How many bytes at the start of `text` spell `needle`, if they do.
///
/// Each byte may be percent-encoded or not: `encodeURIComponent`, which `asset://` URLs go
/// through, encodes the separators and the drive colon, other encoders leave those, and all of
/// them write a non-ASCII letter as one escape for each of its UTF-8 bytes.
///
/// Case is ignored for ASCII only. Windows paths are case-insensitive, and Windows reports
/// `USERNAME` as the account was typed while the profile folder keeps the case it was created
/// with. A non-ASCII letter is matched exactly, which can only fail to redact a spelling that
/// never appears.
///
/// A needle may hold an escape of its own, a folder named `alice%25`. Its `%25` is then read as an
/// encoded `%` first, and as written where that spells nothing.
fn spelled_length(text: &[u8], needle: &[u8]) -> Option<usize> {
    encoded_length(text, needle).or_else(|| {
        text.get(..needle.len())
            .is_some_and(|written| written.eq_ignore_ascii_case(needle))
            .then_some(needle.len())
    })
}

/// [`spelled_length`], with every escape in `text` read as the byte it stands for.
fn encoded_length(text: &[u8], needle: &[u8]) -> Option<usize> {
    let mut length = 0;
    for expected in needle {
        let rest = &text[length..];
        let is_expected = |byte: &u8| byte.eq_ignore_ascii_case(expected);
        length += if percent_decoded(rest).as_ref().is_some_and(is_expected) {
            3
        } else if rest.first().is_some_and(is_expected) {
            1
        } else {
            return None;
        };
    }
    Some(length)
}

/// Replace every spelling of `needle` that `redacts` accepts, and leave the rest as written.
/// `needle` is never empty: [`Redactor`] keeps nothing shorter than [`MIN_NAME_LEN`].
fn replace_spellings(
    text: &str,
    needle: &str,
    replacement: &str,
    redacts: impl Fn(&str, &Range<usize>) -> bool,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut at = 0;
    while at < text.len() {
        let Some(length) = spelled_length(&text.as_bytes()[at..], needle.as_bytes()) else {
            at += 1;
            continue;
        };
        let found = at..at + length;
        if redacts(text, &found) {
            out.push_str(&text[copied..found.start]);
            out.push_str(replacement);
            copied = found.end;
            at = found.end;
        } else {
            // One byte on, not past it: the needle may start again inside what was left alone.
            at += 1;
        }
    }
    out.push_str(&text[copied..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn redactor() -> Redactor {
        Redactor::new(Some("/home/jmoran"), Some("jmoran"), Some("thinkpad-x1"))
    }

    #[test]
    fn replaces_the_home_directory_with_a_tilde() {
        let line = "[game_db] opening database at \"/home/jmoran/.local/share/ofm/saves/a.db\"";

        let out = redactor().apply(line);

        assert!(out.contains("~/.local/share/ofm/saves/a.db"), "{out}");
        assert!(!out.contains("jmoran"), "{out}");
    }

    #[test]
    fn replaces_the_home_directory_before_the_user_name_inside_it() {
        // Order is the whole trick: redact the name first and the home rule can never match, so
        // the path survives as `/home/<redacted>/...` instead of collapsing to `~`.
        let out = redactor().apply("/home/jmoran/games");

        assert_eq!(out, "~/games");
    }

    #[test]
    fn replaces_a_standalone_user_name() {
        let out = redactor().apply("running as jmoran on thinkpad-x1");

        assert!(!out.contains("jmoran"), "{out}");
        assert!(!out.contains("thinkpad-x1"), "{out}");
    }

    #[test]
    fn leaves_a_name_that_is_part_of_a_longer_word() {
        // `jmoran` inside `jmoranics` is not the user; rewriting it corrupts the line and hides
        // nothing.
        let out = redactor().apply("loaded jmoranics.ofm and jmoran_backup");

        assert!(out.contains("jmoranics.ofm"), "{out}");
        assert!(out.contains("jmoran_backup"), "{out}");
    }

    #[test]
    fn never_redacts_a_generic_account_name() {
        // An account called `root` identifies nobody, and replacing it everywhere would rewrite
        // ordinary prose — "root cause" is the case that made this a rule.
        let out = Redactor::new(Some("/root"), Some("root"), Some("localhost"))
            .apply("root cause: connection to localhost refused");

        assert_eq!(out, "root cause: connection to localhost refused");
    }

    #[test]
    fn still_redacts_the_home_directory_of_a_generic_account() {
        // The name is not worth redacting; the path still is, because the path is unambiguous.
        let out = Redactor::new(Some("/home/admin"), Some("admin"), None)
            .apply("db at /home/admin/save.db, admin privileges required");

        assert!(out.contains("~/save.db"), "{out}");
        assert!(out.contains("admin privileges"), "{out}");
    }

    #[test]
    fn ignores_a_name_too_short_to_be_distinctive() {
        let out = Redactor::new(None, Some("ab"), None).apply("ab cd ab");

        assert_eq!(out, "ab cd ab");
    }

    #[test]
    fn handles_a_windows_home_directory_in_either_separator() {
        let redactor = Redactor::new(Some("C:\\Users\\Sturdy"), Some("Sturdy"), None);

        assert!(redactor
            .apply("opening C:\\Users\\Sturdy\\AppData\\logs")
            .contains("~\\AppData\\logs"));
        assert!(redactor
            .apply("opening C:/Users/Sturdy/AppData/logs")
            .contains("~/AppData/logs"));
    }

    #[test]
    fn redacts_a_path_as_rust_debug_actually_writes_it() {
        // `game_database.rs` logs `{:?}` of a `&Path`, and Path -> OsStr Debug escapes through
        // `char::escape_debug`, which DOUBLES every backslash. The unescaped spelling the older
        // test used is a string no producer in this app ever emits, so the suite stayed green
        // while the whole home directory shipped in the bundle.
        let redactor = Redactor::new(Some(r"C:\Users\Bob"), Some("Bob"), None);

        let out =
            redactor.apply(r#"[game_db] opening database at "C:\\Users\\Bob\\AppData\\a.db""#);

        assert!(!out.contains("Bob"), "{out}");
        assert!(out.contains('~'), "{out}");
    }

    #[test]
    fn redacts_a_path_json_escaped_the_way_serde_writes_it() {
        // `last-crash.json` and the frontend's `JSON.stringify` produce the same doubled form.
        let redactor = Redactor::new(Some(r"C:\Users\Bob"), Some("Bob"), None);

        let out = redactor.apply(r#"{"message":"could not open C:\\Users\\Bob\\x.db"}"#);

        assert!(!out.contains("Bob"), "{out}");
    }

    #[test]
    fn redacts_a_home_directory_whose_case_differs_from_the_account_name() {
        // Windows reports USERNAME as the account was typed and the profile folder as it was
        // created; the two differ often enough to matter, and paths are case-insensitive there.
        let redactor = Redactor::new(Some(r"C:\Users\Sturdy"), Some("sturdy"), None);

        let out = redactor.apply(r#"[game_db] ready at "C:\\USERS\\STURDY\\AppData""#);

        assert!(!out.to_ascii_lowercase().contains("sturdy"), "{out}");
    }

    #[test]
    fn redacts_a_short_account_name_through_its_own_home_path() {
        // `Bob` is under MIN_NAME_LEN, so the whole-word rule skips it by design. The path rule has
        // to carry it, or a three-letter account leaks on every launch.
        let out = Redactor::new(Some("/home/bob"), Some("bob"), None)
            .apply(r#"[game_db] opening database at "/home/bob/.local/share/ofm/a.db""#);

        assert!(!out.contains("/home/bob"), "{out}");
        assert!(out.contains("~/.local/share/ofm/a.db"), "{out}");
    }

    #[test]
    fn redacts_every_occurrence_on_a_line() {
        let out = redactor().apply("/home/jmoran -> /home/jmoran/backup");

        assert_eq!(out, "~ -> ~/backup");
    }

    #[test]
    fn redacts_a_windows_path_escaped_twice_over() {
        // A panic message already holds the `{:?}` spelling, with its backslashes doubled. Writing
        // that message into last-crash.json escapes it AGAIN, so the path arrives with four
        // backslashes per separator — and the crash file is the one part of a report nobody reads
        // before it is sent.
        // No user name is given, so the path rule is the only thing that can satisfy this.
        let out = Redactor::new(Some("C:\\Users\\jmoran"), None, None)
            .apply(r"panicked at C:\\\\Users\\\\jmoran\\\\saves\\\\a.db");

        assert!(!out.contains("jmoran"), "{out}");
        assert!(out.contains('~'), "{out}");
    }

    #[test]
    fn redacts_a_percent_encoded_path() {
        // `asset://` URLs and anything else that puts a path in a URL. A profile folder named
        // after a person usually has a space in it, and a space is where the encoding starts.
        let redactor = Redactor::new(Some(r"C:\Users\Ada Lovelace"), None, None);

        let out = redactor.apply("asset://localhost/C:%5CUsers%5CAda%20Lovelace%5Clogs%5Capp.log");

        assert!(!out.contains("Lovelace"), "{out}");
        assert!(out.contains('~'), "{out}");
    }

    #[test]
    fn leaves_json_field_names_alone() {
        // `message` and `thread` are real account names as well as the field names in
        // last-crash.json. Rewriting the keys leaves a file nothing can parse — and the crash
        // record is the part of a bundle a triager reads first.
        let redactor = Redactor::new(None, Some("message"), None);

        let out = redactor.apply_to_json(r#"{"message": "it broke", "thread": "main"}"#);

        assert!(out.contains(r#""message":"#), "{out}");
    }

    #[test]
    fn still_redacts_the_name_where_it_is_a_value() {
        // The guard is about keys only. A name appearing as a value is exactly what redaction is
        // for, and skipping that to protect the file would be the wrong trade.
        let redactor = Redactor::new(None, Some("message"), None);

        let out = redactor.apply_to_json(r#"{"user": "message"}"#);

        assert!(!out.contains(r#""message""#), "{out}");
        assert!(out.contains(r#""user":"#), "{out}");
    }

    fn alices_redactor() -> Redactor {
        Redactor::new(Some("/home/alice"), Some("alice"), Some("thinkpad-x1"))
    }

    /// Given the account `alice` on the computer `thinkpad-x1`
    /// When free text quotes either name before a colon
    /// Then both are redacted: a quoted name in prose is not a field name (#1666 review)
    #[test]
    fn a_quoted_name_before_a_colon_is_redacted_in_free_text() {
        let out = alices_redactor()
            .apply(r#"failed to load profile "alice": denied by "thinkpad-x1" : timeout"#);

        assert_eq!(
            out,
            r#"failed to load profile "<redacted>": denied by "<redacted>" : timeout"#
        );
    }

    /// Given a log line that quotes some JSON with the account name as a field name
    /// When the log is redacted
    /// Then the name goes: a log need not parse, so privacy wins
    #[test]
    fn json_quoted_in_a_log_line_keeps_no_name() {
        let out = alices_redactor().apply(r#"[sync] settings {"alice":{"theme":"dark"}}"#);

        assert_eq!(out, r#"[sync] settings {"<redacted>":{"theme":"dark"}}"#);
    }

    /// Given a crash record whose message quotes the account name before a colon, and has it
    ///      again at the start of a line
    /// When the record is redacted as JSON
    /// Then neither survives inside the message, and the file still parses with its field names
    #[test]
    fn a_name_inside_a_json_string_is_redacted_and_the_file_still_parses() {
        let record = serde_json::json!({
            "message": "failed to load profile \"alice\": denied\nalice was signed in",
        });

        let out = alices_redactor().apply_to_json(&record.to_string());

        let parsed: serde_json::Value = serde_json::from_str(&out).expect("still JSON");
        assert_eq!(
            parsed["message"],
            "failed to load profile \"<redacted>\": denied\n<redacted> was signed in"
        );
    }

    /// Given a home folder, on Unix and on Windows
    /// When its path is in an `asset://` URL, which encodes every separator and the drive colon,
    ///      with the hex in upper or lower case
    /// Then the folder is replaced, whichever case the hex is in (#1666 review)
    #[test]
    fn a_home_folder_encoded_whole_in_a_url_is_redacted() {
        // No account name is given, so the path rule is the only thing that can satisfy this.
        for (home, url, expected) in [
            (
                "/home/alice",
                "asset://localhost/%2Fhome%2Falice%2Fportrait.png",
                "asset://localhost/~%2Fportrait.png",
            ),
            (
                "/home/alice",
                "asset://localhost/%2fhome%2falice%2fportrait.png",
                "asset://localhost/~%2fportrait.png",
            ),
            (
                r"C:\Users\Alice",
                "http://asset.localhost/C%3A%5CUsers%5CAlice%5Cportrait.png",
                "http://asset.localhost/~%5Cportrait.png",
            ),
            (
                r"C:\Users\Alice",
                "http://asset.localhost/c%3a%5cusers%5calice%5cportrait.png",
                "http://asset.localhost/~%5cportrait.png",
            ),
        ] {
            let out = Redactor::new(Some(home), None, None).apply(url);

            assert_eq!(out, expected, "{url}");
        }
    }

    /// Given an account and its home folder whose name holds an escape of its own, `alice%25`
    /// When the log has them as they are written, and percent-encoded once more
    /// Then both are replaced: a name's own `%25` is not only an encoded `%` (#1666 review)
    #[test]
    fn a_name_that_holds_an_escape_is_redacted_as_written_and_encoded() {
        let redactor = Redactor::new(Some("/home/alice%25"), Some("alice%25"), None);

        assert_eq!(
            redactor.apply("open /home/alice%25/save.db as alice%25"),
            "open ~/save.db as <redacted>"
        );
        assert_eq!(
            redactor.apply("open /home/alice%2525/save.db as alice%2525"),
            "open ~/save.db as <redacted>"
        );
    }

    /// Given an account named `nalice`, and a crash record with `alice` at the start of a line
    /// When the record is redacted as JSON
    /// Then its line break stays, so that it still parses, and the name in a Windows path after it
    ///      is replaced (#1666 review)
    #[test]
    fn a_line_break_before_the_rest_of_a_name_stays_in_the_json() {
        let redactor = Redactor::new(None, Some("nalice"), None);

        assert_eq!(
            redactor.apply_to_json(r#"{"message":"\nalice \n%61lice C:\\Users\\nalice"}"#),
            r#"{"message":"\nalice \n%61lice C:\\Users\\<redacted>"}"#
        );
    }

    /// Given a longer word that begins with the account name, its underscore percent-encoded
    /// When it is redacted
    /// Then it is left alone, as the word is when it is written plainly, and the name before an
    ///      encoded space or slash is replaced (#1666 review)
    #[test]
    fn a_name_before_a_percent_escape_is_a_whole_word_only_if_the_word_ends() {
        let redactor = Redactor::new(None, Some("alice"), None);

        assert_eq!(
            redactor.apply("alice_backup alice%5Fbackup alice%20b alice%2Fb"),
            "alice_backup alice%5Fbackup <redacted>%20b <redacted>%2Fb"
        );
    }

    /// Given an account whose name repeats itself, `alice-alice`
    /// When a longer word that begins like it runs into the name, in free text and in JSON
    /// Then the name is replaced: the part left alone does not hide it (#1666 review)
    #[test]
    fn a_name_that_starts_inside_a_longer_word_is_still_found() {
        let redactor = Redactor::new(None, Some("alice-alice"), None);

        for (text, expected) in [
            ("xalice-alice-alice", "xalice-<redacted>"),
            ("x%61lice-alice-alice", "x%61lice-<redacted>"),
        ] {
            assert_eq!(redactor.apply(text), expected);
            assert_eq!(redactor.apply_to_json(text), expected);
        }
    }

    /// Given a home folder with letters outside ASCII and a space, `/home/Zoë Müller`
    /// When its path is in a URL, as one escape for each UTF-8 byte, with the separators encoded
    ///      or left as they are
    /// Then the folder is replaced
    #[test]
    fn a_home_folder_with_non_ascii_letters_is_redacted_in_a_url() {
        let redactor = Redactor::new(Some("/home/Zoë Müller"), None, None);

        for (url, expected) in [
            (
                "asset://localhost/%2Fhome%2FZo%C3%AB%20M%C3%BCller%2Fa.png",
                "asset://localhost/~%2Fa.png",
            ),
            (
                "asset://localhost/%2fhome%2fZo%c3%ab%20M%c3%bcller%2fa.png",
                "asset://localhost/~%2fa.png",
            ),
            (
                "file:///home/Zo%C3%AB%20M%C3%BCller/a.png",
                "file://~/a.png",
            ),
        ] {
            assert_eq!(redactor.apply(url), expected, "{url}");
        }
    }

    /// Given an account name in an encoded path that is under none of the folders the redactor
    ///      knows, such as a second drive
    /// When the URL is redacted
    /// Then the name is still found as a whole word: the `F` of the `%2F` before it is no letter
    #[test]
    fn a_name_after_a_percent_escape_is_a_whole_word() {
        for (account, url) in [
            ("alice", "asset://localhost/%2Fmnt%2Falice%2Fa.png"),
            (
                "Zoë Müller",
                "asset://localhost/%2Fmnt%2FZo%C3%AB%20M%C3%BCller%2Fa.png",
            ),
        ] {
            let out = Redactor::new(None, Some(account), None).apply(url);

            assert_eq!(
                out, "asset://localhost/%2Fmnt%2F<redacted>%2Fa.png",
                "{account}"
            );
        }
    }

    /// Given text with percent signs and escapes that spell no name
    /// When it is redacted
    /// Then it is left as it is, a word that only contains the name included
    #[test]
    fn a_percent_sign_that_spells_no_name_is_left_alone() {
        let line = "loaded 100% of m%61lice%2Fpack, 5%é, %2Fmnt%2Fmalice and a trailing %2";

        assert_eq!(alices_redactor().apply(line), line);
    }

    #[test]
    fn redacts_an_app_directory_that_sits_outside_home() {
        // `XDG_DATA_HOME` can put the app's data, log and cache directories anywhere. When it
        // does, the home rule never sees them — and the log directory is printed on the preview,
        // directly under the sentence promising the player's identity has been taken out of it.
        let mut redactor = Redactor::new(Some("/home/jmoran"), None, None);
        redactor.add_path("/mnt/data/jmoran-games/openfootmanager/logs");

        let out = redactor.apply("writing /mnt/data/jmoran-games/openfootmanager/logs/app.log");

        assert!(!out.contains("jmoran-games"), "{out}");
    }

    #[test]
    fn redacts_a_windows_computer_name() {
        // Windows exposes it as COMPUTERNAME; the preview promises it is stripped on every
        // platform, so the promise has to hold on the one that spells it differently.
        let out = Redactor::new(None, None, Some("THINKPAD-X1")).apply("host THINKPAD-X1 ready");

        assert!(!out.contains("THINKPAD-X1"), "{out}");
    }

    /// Given a Mac, where a GUI app sees no HOSTNAME, no COMPUTERNAME and no /etc/hostname
    /// When the redactor looks for the computer name
    /// Then it asks the system, and redacts the name both as reported, with `.local`, and bare,
    ///      as a log line usually carries it
    #[test]
    fn a_mac_computer_name_comes_from_the_system() {
        let host = host_name([None, None, None], || {
            Some("Pedros-MacBook-Pro.local".to_string())
        });

        let out = Redactor::new(None, None, host.as_deref())
            .apply("Pedros-MacBook-Pro.local is Pedros-MacBook-Pro");

        assert_eq!(out, "<redacted> is <redacted>");
    }

    /// Given a host name whose bare part is too short to redact on its own,
    ///      `mac.alice-home.example`
    /// When a log line carries the full name
    /// Then the full name is redacted: the bare `mac` is left out as too short, never the whole
    ///      name with it (#1665 review)
    #[test]
    fn a_full_host_name_is_redacted_when_its_bare_name_is_too_short() {
        let host = host_name(
            [Some("mac.alice-home.example".to_string()), None, None],
            || None,
        );

        let out = Redactor::new(None, None, host.as_deref())
            .apply("connected from mac.alice-home.example");

        assert!(!out.contains("alice-home"), "{out}");
    }

    /// Given a host name whose bare part is long enough to redact on its own,
    ///      `alicemac.home.example`
    /// When a log line carries the full name
    /// Then the full name goes as one: the longer spelling is replaced before the bare one inside
    ///      it, so no domain is left hanging off a `<redacted>`
    #[test]
    fn the_full_host_name_is_redacted_whole() {
        let host = host_name(
            [Some("alicemac.home.example".to_string()), None, None],
            || None,
        );

        let out = Redactor::new(None, None, host.as_deref())
            .apply("connected from alicemac.home.example");

        assert_eq!(out, "connected from <redacted>");
    }

    /// Given a Linux machine, where the kernel holds the machine's name
    /// When the redactor asks the system for it, as it does on a Mac
    /// Then it gets that name: the lookup the redactor falls back to really asks the system
    #[cfg(target_os = "linux")]
    #[test]
    fn the_system_is_asked_for_the_machine_name() {
        let kernel = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap();

        assert_eq!(system_host_name().as_deref(), Some(kernel.trim()));
    }

    /// Given a name the environment already gives
    /// When the redactor looks for the computer name
    /// Then it uses that name and does not ask the system
    #[test]
    fn a_name_the_environment_gives_wins() {
        let host = host_name([Some("thinkpad-x1".to_string()), None, None], || {
            panic!("the system was asked although the environment named the host")
        });

        assert_eq!(host.as_deref(), Some("thinkpad-x1"));
    }

    /// Given a host name written with its domain, `box-17.example.com`
    /// When a log line names the machine by its bare name
    /// Then the bare name is redacted too
    #[test]
    fn a_host_named_with_its_domain_is_redacted_by_its_bare_name() {
        let host = host_name([Some("box-17.example.com".to_string()), None, None], || {
            None
        });

        let out = Redactor::new(None, None, host.as_deref()).apply("connected from box-17 at noon");

        assert!(!out.contains("box-17"), "{out}");
    }

    #[test]
    fn is_a_no_op_when_the_environment_yields_nothing() {
        let out = Redactor::new(None, None, None).apply("/home/jmoran/save.db");

        assert_eq!(out, "/home/jmoran/save.db");
    }

    #[test]
    fn preserves_the_original_casing_of_a_word_it_declines_to_redact() {
        // Case-insensitive matching means the text found is not always spelled like the needle.
        // Putting the needle back would silently rewrite the log: `JMORANICS` is not the user, so
        // it must survive exactly as written, not become `JmoranICS`.
        let redactor = Redactor::new(None, Some("Jmoran"), None);

        let out = redactor.apply("loaded JMORANICS.ofm and jmoran_backup");

        assert!(out.contains("JMORANICS.ofm"), "{out}");
        assert!(out.contains("jmoran_backup"), "{out}");
    }

    #[test]
    fn leaves_ordinary_log_lines_untouched() {
        let line = "[turn] processed matchday 5 for competition 12 in 84ms";

        assert_eq!(redactor().apply(line), line);
    }
}
