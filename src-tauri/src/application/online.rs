//! The one gate between the game and the network (#583, slice B).
//!
//! The maintainer's ruling (25 Nov 2026, confirmed 1 Dec): one "online features" setting, off by
//! default for everyone, existing installs included. While it is off the game makes no network
//! connection at all: no bug-report upload, no report-config fetch, and (later) no update check.
//! Links the player opens go to their browser and are outside the rule.
//!
//! Every network call needs an [`OnlinePermit`], and the only way to get one is [`ensure_online`],
//! which refuses while the setting is off. The game's one HTTP client
//! (`report::http::UreqTransport::gated`) takes a permit, so a call that skips the gate does not
//! compile, and `tests/online_gate.rs` keeps any other HTTP client out of the app.
//!
//! A permit only proves the setting was on when the work started. The client also re-reads the
//! saved setting before each request, so an upload under way stops, unsent, when the player turns
//! online features off.

/// Shown when something needs the network and the player has not turned online features on.
pub(crate) const ONLINE_OFF_ERROR: &str = "be.error.online.off";

/// Proof that the player turned online features on. The field is private: only
/// [`ensure_online`] makes one.
#[derive(Debug)]
pub(crate) struct OnlinePermit(());

/// A permit when online features are on, the `be.error.online.off` key when they are off.
pub(crate) fn ensure_online(online_features: bool) -> Result<OnlinePermit, String> {
    if online_features {
        Ok(OnlinePermit(()))
    } else {
        Err(ONLINE_OFF_ERROR.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Given a player who has not turned online features on (the default for everyone)
    /// When anything asks to reach the network
    /// Then it is refused with the key the UI shows, and gets no permit.
    #[test]
    fn the_network_is_refused_while_online_features_are_off() {
        assert_eq!(ensure_online(false).unwrap_err(), ONLINE_OFF_ERROR);
    }

    /// Given a player who turned online features on
    /// When something asks to reach the network
    /// Then it gets a permit.
    #[test]
    fn the_network_is_allowed_once_online_features_are_on() {
        assert!(ensure_online(true).is_ok());
    }
}
