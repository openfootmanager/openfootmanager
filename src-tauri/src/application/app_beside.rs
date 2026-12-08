//! Placing the other channel's macOS app beside this one (#583, E1). The archive is the signed
//! `.app.tar.gz` the updater plugin downloaded and verified; this module only unpacks it.
//!
//! The rules, so a switch can never damage the build the player is in:
//! - the other app goes into the folder this app runs from, as `<its product name>.app`;
//! - an app already there is never replaced or deleted: the switch says it is installed;
//! - every entry must sit inside that one app, with no absolute path, no `..`, and no link out;
//! - it unpacks into a staging folder in the same folder (one volume, so the final move is a
//!   rename), and the staging folder is removed whatever happens;
//! - where any of that cannot hold (a translocated app, a folder it cannot write), the download
//!   page is the switch.

use std::io;
use std::path::Path;

use crate::application::channel_switch::SwitchOutcome;

/// Unpack `archive`, a gzip tar of `<target_name>.app`, into the folder `running_app` sits in.
/// `rename` makes the final move, so a test can fail it.
pub(crate) fn place_app_beside(
    _archive: &[u8],
    _running_app: &Path,
    _target_name: &str,
    _rename: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> Result<SwitchOutcome, String> {
    Err(String::from("not placed yet"))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Write;
    use std::path::PathBuf;

    use flate2::write::GzEncoder;
    use flate2::Compression;

    use super::*;
    use crate::application::channel_switch::{SWITCH_BY_PAGE_ERROR, SWITCH_FAILED_ERROR};

    const NIGHTLY: &str = "Openfoot Manager Nightly";
    const BINARY: &str = "Openfoot Manager Nightly.app/Contents/MacOS/openfootmanager-nightly";

    /// One archive entry: a file with its mode, a folder, or a symlink to a target.
    enum Entry<'a> {
        File(&'a str, &'a [u8], u32),
        Folder(&'a str),
        Link(&'a str, &'a str),
    }

    fn header(kind: tar::EntryType, mode: u32, size: u64) -> tar::Header {
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(kind);
        header.set_mode(mode);
        header.set_size(size);
        header
    }

    /// A `.app.tar.gz` holding `entries`. Paths are written raw, so a test can build an archive
    /// the tar crate's own checks would refuse to write.
    fn archive(entries: &[Entry<'_>]) -> Vec<u8> {
        let mut builder = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
        for entry in entries {
            let (path, mut header, data): (&str, tar::Header, &[u8]) = match entry {
                Entry::File(path, data, mode) => (
                    path,
                    header(tar::EntryType::Regular, *mode, data.len() as u64),
                    data,
                ),
                Entry::Folder(path) => (path, header(tar::EntryType::Directory, 0o755, 0), &[]),
                Entry::Link(path, target) => {
                    let mut link = header(tar::EntryType::Symlink, 0o777, 0);
                    link.set_link_name(target).expect("a test link name fits");
                    (path, link, &[])
                }
            };
            let name = &mut header.as_gnu_mut().expect("a GNU header").name;
            name[..path.len()].copy_from_slice(path.as_bytes());
            header.set_cksum();
            builder.append(&header, data).expect("a test entry appends");
        }
        let mut gzip = builder.into_inner().expect("the tar finishes");
        gzip.flush().expect("the gzip flushes");
        gzip.finish().expect("the gzip finishes")
    }

    /// The nightly's app, as the bundler ships it: a folder tree with an executable binary.
    fn nightly_app() -> Vec<u8> {
        archive(&[
            Entry::Folder("Openfoot Manager Nightly.app/"),
            Entry::Folder("Openfoot Manager Nightly.app/Contents/"),
            Entry::Folder("Openfoot Manager Nightly.app/Contents/MacOS/"),
            Entry::File(BINARY, b"nightly binary", 0o755),
            Entry::File(
                "Openfoot Manager Nightly.app/Contents/Info.plist",
                b"<plist/>",
                0o644,
            ),
        ])
    }

    /// A folder like /Applications, holding the stable app the player runs.
    fn applications() -> (tempfile::TempDir, PathBuf) {
        let folder = tempfile::tempdir().expect("a temp folder");
        let running = folder.path().join("Openfoot Manager.app");
        fs::create_dir_all(running.join("Contents/MacOS")).expect("the running app");
        (folder, running)
    }

    /// What the folder holds besides the running app, by name.
    fn others_in(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .expect("the folder reads")
            .map(|entry| {
                entry
                    .expect("an entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .filter(|name| name != "Openfoot Manager.app")
            .collect();
        names.sort();
        names
    }

    fn place(archive: &[u8], running: &Path) -> Result<SwitchOutcome, String> {
        place_app_beside(archive, running, NIGHTLY, |from, to| fs::rename(from, to))
    }

    /// Given the stable app in /Applications and the nightly's signed archive
    /// When the player switches to the nightly
    /// Then the nightly's app is in /Applications beside it, its binary still executable, and no
    ///      staging folder is left.
    #[test]
    fn the_other_app_is_unpacked_beside_this_one() {
        let (folder, running) = applications();

        assert_eq!(
            place(&nightly_app(), &running),
            Ok(SwitchOutcome::InstalledBeside)
        );
        let binary = folder.path().join(BINARY);
        assert_eq!(fs::read(&binary).expect("the binary"), b"nightly binary");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&binary)
                .expect("its metadata")
                .permissions()
                .mode();
            assert_eq!(mode & 0o111, 0o111, "the binary must stay executable");
        }
        assert_eq!(others_in(folder.path()), ["Openfoot Manager Nightly.app"]);
    }

    /// Given the nightly's app already in /Applications
    /// When the player switches to the nightly again
    /// Then it is not replaced: the switch says it is installed, and nothing in it changes.
    #[test]
    fn an_installed_other_app_is_never_replaced() {
        let (folder, running) = applications();
        let installed = folder.path().join("Openfoot Manager Nightly.app");
        fs::create_dir_all(&installed).expect("the installed nightly");
        fs::write(installed.join("marker"), b"the player's own").expect("a marker");

        assert_eq!(
            place(&nightly_app(), &running),
            Ok(SwitchOutcome::AlreadyInstalled)
        );
        assert_eq!(
            fs::read(installed.join("marker")).expect("the marker"),
            b"the player's own"
        );
        assert!(!installed.join("Contents").exists());
        assert_eq!(others_in(folder.path()), ["Openfoot Manager Nightly.app"]);
    }

    /// Given an app macOS runs from a translocated copy (a quarantined download, opened in place)
    /// When the player switches
    /// Then the download page is the switch: that folder is a random read-only mount.
    #[test]
    fn a_translocated_app_switches_by_the_download_page() {
        let running =
            Path::new("/private/var/folders/x1/T/AppTranslocation/0A1B2C/d/Openfoot Manager.app");

        assert_eq!(
            place(&nightly_app(), running),
            Err(SWITCH_BY_PAGE_ERROR.to_string())
        );
    }

    /// Given an app whose folder cannot be written (here, one that does not exist)
    /// When the player switches
    /// Then the download page is the switch.
    #[test]
    fn a_folder_it_cannot_write_switches_by_the_download_page() {
        let folder = tempfile::tempdir().expect("a temp folder");
        let running = folder.path().join("gone/Openfoot Manager.app");

        assert_eq!(
            place(&nightly_app(), &running),
            Err(SWITCH_BY_PAGE_ERROR.to_string())
        );
    }

    /// Given archives with an entry outside the nightly's app: another top folder, a `..`, an
    /// absolute path, and a link out of the app
    /// When the player switches
    /// Then each is refused, and nothing is left in /Applications.
    #[test]
    fn an_entry_outside_the_app_is_refused() {
        let escapes = [
            archive(&[Entry::File("Other.app/Contents/x", b"x", 0o644)]),
            archive(&[Entry::File(
                "Openfoot Manager Nightly.app/../../escaped",
                b"x",
                0o644,
            )]),
            archive(&[Entry::File("/tmp/escaped", b"x", 0o644)]),
            archive(&[Entry::Link(
                "Openfoot Manager Nightly.app/Contents/out",
                "/etc",
            )]),
            archive(&[Entry::Link(
                "Openfoot Manager Nightly.app/Contents/up",
                "../../..",
            )]),
        ];
        for (index, escape) in escapes.iter().enumerate() {
            let (folder, running) = applications();

            assert_eq!(
                place(escape, &running),
                Err(SWITCH_FAILED_ERROR.to_string()),
                "archive {index}"
            );
            assert!(
                others_in(folder.path()).is_empty(),
                "archive {index} left {:?}",
                others_in(folder.path())
            );
        }
    }

    /// Given a download that is not a gzip tar at all
    /// When the player switches
    /// Then it is refused, and nothing is left.
    #[test]
    fn a_corrupt_archive_is_refused() {
        let (folder, running) = applications();

        assert_eq!(
            place(b"not an archive", &running),
            Err(SWITCH_FAILED_ERROR.to_string())
        );
        assert!(others_in(folder.path()).is_empty());
    }

    /// Given an archive that unpacked, and a final rename that fails partway
    /// When the player switches
    /// Then the staging folder is deleted, the nightly's app is not there, and the switch falls
    ///      back to the download page (the failed-switch error says to use it).
    #[test]
    fn a_failed_rename_leaves_nothing_behind() {
        let (folder, running) = applications();

        let result = place_app_beside(&nightly_app(), &running, NIGHTLY, |_, _| {
            Err(io::Error::other("the disk went away"))
        });

        assert_eq!(result, Err(SWITCH_FAILED_ERROR.to_string()));
        assert!(others_in(folder.path()).is_empty());
    }
}
