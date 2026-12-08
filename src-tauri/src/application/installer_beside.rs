//! Starting the other channel's Windows installer (#583, E1). The installer is the signed setup
//! the updater plugin downloaded and verified.
//!
//! It runs with its own window and none of the updater's flags: in update mode (`/UPDATE`) the NSIS
//! template skips the Start-menu and desktop shortcuts, which a first install of the other build
//! needs. The two builds install into folders named after their own product names
//! (`release_channel` pins that), so it installs beside this one, and this game runs on.

use std::io;
use std::path::Path;

use crate::application::channel_switch::SwitchOutcome;

/// Save `installer` in `folder` as `<target_name> setup-*.exe` and start it with `start`. The file
/// is kept: the installer is still running from it when this returns.
pub(crate) fn start_installer(
    _installer: &[u8],
    _folder: &Path,
    _target_name: &str,
    _start: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<SwitchOutcome, String> {
    Err(String::from("not started yet"))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::fs;
    use std::path::PathBuf;

    use super::*;
    use crate::application::channel_switch::SWITCH_FAILED_ERROR;

    const NIGHTLY: &str = "Openfoot Manager Nightly";

    /// Given the nightly's signed installer, downloaded
    /// When the player switches to the nightly on Windows
    /// Then it is saved as an .exe named for the nightly, started from that file, and the switch
    ///      says the installer is open.
    #[test]
    fn the_installer_is_saved_and_started() {
        let folder = tempfile::tempdir().expect("a temp folder");
        let started: RefCell<Option<PathBuf>> = RefCell::new(None);

        let outcome = start_installer(b"MZ installer", folder.path(), NIGHTLY, |file| {
            *started.borrow_mut() = Some(file.to_path_buf());
            Ok(())
        });

        assert_eq!(outcome, Ok(SwitchOutcome::InstallerStarted));
        let file = started.into_inner().expect("the installer was started");
        assert_eq!(file.parent(), Some(folder.path()));
        let name = file.file_name().expect("a file name").to_string_lossy();
        assert!(name.starts_with("Openfoot Manager Nightly setup"), "{name}");
        assert!(name.ends_with(".exe"), "{name}");
        assert_eq!(
            fs::read(&file).expect("the saved installer"),
            b"MZ installer"
        );
    }

    /// Given an installer Windows will not start
    /// When the player switches
    /// Then the switch fails with the error that offers the download page.
    #[test]
    fn an_installer_that_does_not_start_is_reported() {
        let folder = tempfile::tempdir().expect("a temp folder");

        let outcome = start_installer(b"MZ installer", folder.path(), NIGHTLY, |_| {
            Err(io::Error::other("blocked"))
        });

        assert_eq!(outcome, Err(SWITCH_FAILED_ERROR.to_string()));
    }

    /// Given a folder the installer cannot be saved in (here, one that does not exist)
    /// When the player switches
    /// Then nothing is started, and the switch fails with the error that offers the page.
    #[test]
    fn an_installer_that_cannot_be_saved_starts_nothing() {
        let folder = tempfile::tempdir().expect("a temp folder");
        let missing = folder.path().join("gone");
        let mut started = false;

        let outcome = start_installer(b"MZ installer", &missing, NIGHTLY, |_| {
            started = true;
            Ok(())
        });

        assert_eq!(outcome, Err(SWITCH_FAILED_ERROR.to_string()));
        assert!(!started);
    }
}
