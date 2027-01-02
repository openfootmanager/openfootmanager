//! Placing the other channel's macOS app beside this one (#583, E1). The archive is the signed
//! `.app.tar.gz` the updater plugin downloaded and verified; this module only unpacks it.
//!
//! The rules, so a switch can never damage the build the player is in:
//! - the other app goes into the folder this app runs from, as `<its product name>.app`;
//! - an app already there is never replaced or deleted: the switch says it is installed;
//! - every entry must sit inside that one app, with no absolute path and no `..`, and every link
//!   in it must resolve inside it (resolved on disk, so a chain of links cannot lead out);
//! - it unpacks into a staging folder in the same folder (one volume, so the final move is a
//!   rename), and the staging folder is removed whatever happens;
//! - where any of that cannot hold (a translocated app, a folder it cannot write), the download
//!   page is the switch.

use std::fs;
use std::io;
use std::path::{Component, Path};

use flate2::read::GzDecoder;

use crate::application::channel_switch::{
    SwitchOutcome, SWITCH_BY_PAGE_ERROR, SWITCH_FAILED_ERROR,
};
use crate::application::updates;

/// What can be known about putting `<target_name>.app` beside `running_app` before anything is
/// downloaded: `Some(AlreadyInstalled)` if it is there, the download page if this app runs from a
/// read-only place or its folder cannot be written, and `None` when a switch may go ahead.
pub(crate) fn probe_app_beside(
    running_app: &Path,
    target_name: &str,
) -> Result<Option<SwitchOutcome>, String> {
    if updates::runs_from_a_read_only_place(running_app) {
        log::info!(
            "[updater] this app runs from a read-only place; the switch is the download page"
        );
        return Err(SWITCH_BY_PAGE_ERROR.to_string());
    }
    let Some(folder) = running_app.parent() else {
        return Err(SWITCH_BY_PAGE_ERROR.to_string());
    };
    let target = folder.join(format!("{target_name}.app"));
    // Followed: an app folder, or a link to one, is the other build already installed.
    if fs::metadata(&target).is_ok_and(|target| target.is_dir()) {
        return Ok(Some(SwitchOutcome::AlreadyInstalled));
    }
    // Anything else under that name (a file, a link to nothing) is left as it is: no build runs
    // from it, and it is not this switch's to replace.
    if fs::symlink_metadata(&target).is_ok() {
        log::info!(
            "[updater] {} is in the way; the switch is the download page",
            target.display()
        );
        return Err(SWITCH_BY_PAGE_ERROR.to_string());
    }
    // Staged and removed at once: the one sure test that this folder can be written.
    stage_in(folder)?;
    Ok(None)
}

/// A staging folder beside the running app (one volume, so the final move is a rename), removed
/// when dropped. A folder it cannot be made in switches by the download page.
fn stage_in(folder: &Path) -> Result<tempfile::TempDir, String> {
    tempfile::Builder::new()
        .prefix(".ofm-switch-")
        .tempdir_in(folder)
        .map_err(|error| {
            log::warn!("[updater] cannot stage the other app beside this one: {error}");
            SWITCH_BY_PAGE_ERROR.to_string()
        })
}

/// Unpack `archive`, a gzip tar of `<target_name>.app`, into the folder `running_app` sits in.
/// `rename` makes the final move, so a test can fail it.
pub(crate) fn place_app_beside(
    archive: &[u8],
    running_app: &Path,
    target_name: &str,
    rename: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> Result<SwitchOutcome, String> {
    // Probed again here, after the download: the folder may have changed meanwhile. A target
    // that appears after this is replaced by the rename only if it is an empty folder, which
    // rename(2) allows and which loses nothing.
    if let Some(settled) = probe_app_beside(running_app, target_name)? {
        return Ok(settled);
    }
    let Some(folder) = running_app.parent() else {
        return Err(SWITCH_BY_PAGE_ERROR.to_string());
    };
    let app_name = format!("{target_name}.app");
    let target = folder.join(&app_name);
    // Removed when dropped, on every path out of this function.
    let staging = stage_in(folder)?;
    let failed = |error: io::Error| {
        log::warn!("[updater] the other build's app could not be placed: {error}");
        SWITCH_FAILED_ERROR.to_string()
    };
    unpack(archive, staging.path(), &app_name).map_err(failed)?;
    let staged = staging.path().join(&app_name);
    // Not followed: the app must be a folder, not a link to one somewhere else.
    if !fs::symlink_metadata(&staged).is_ok_and(|staged| staged.is_dir()) {
        return Err(failed(io::Error::other(format!(
            "the archive holds no {app_name}"
        ))));
    }
    links_stay_inside(&staged).map_err(failed)?;
    rename(&staged, &target).map_err(failed)?;
    Ok(SwitchOutcome::InstalledBeside)
}

/// Unpack every entry into `into`, refusing the whole archive at the first entry outside
/// `app_name`, the first link out of it, or any entry that is not a file, a folder or a link.
fn unpack(archive: &[u8], into: &Path, app_name: &str) -> io::Result<()> {
    let mut archive = tar::Archive::new(GzDecoder::new(archive));
    for entry in archive.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        if !inside_the_app(&path, app_name) {
            return Err(io::Error::other(format!(
                "{} is outside {app_name}",
                path.display()
            )));
        }
        match entry.header().entry_type() {
            // Where a link points is checked once all are unpacked: one can lead through another.
            tar::EntryType::Regular | tar::EntryType::Directory | tar::EntryType::Symlink => {}
            kind => {
                return Err(io::Error::other(format!(
                    "{} is a {kind:?}, not a file, folder or link",
                    path.display()
                )));
            }
        }
        if !entry.unpack_in(into)? {
            return Err(io::Error::other(format!("{} was refused", path.display())));
        }
    }
    Ok(())
}

/// Whether an entry's path is plain names only, starting with the app's own folder.
fn inside_the_app(path: &Path, app_name: &str) -> bool {
    let mut components = path.components();
    components.next() == Some(Component::Normal(app_name.as_ref()))
        && components.all(|component| matches!(component, Component::Normal(_)))
}

/// Refuse the app if any link in it resolves outside it, or to nothing. Resolved on disk, not
/// read as text, so a link that leads out through another link is caught too. Staging sits one
/// folder deeper than the placed app, so only a link that stays inside the app resolves the same
/// in both places. One that climbs out resolves to nothing in staging (or somewhere else in it)
/// and is refused, which is why a link to nothing is refused too: once placed, it could reach
/// the running app beside it.
fn links_stay_inside(app: &Path) -> io::Result<()> {
    let app = app.canonicalize()?;
    let mut folders = vec![app.clone()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder)? {
            let entry = entry?;
            // The entry's own type, not its target's: a link to a folder is not walked into.
            let kind = entry.file_type()?;
            if kind.is_dir() {
                folders.push(entry.path());
            } else if kind.is_symlink() && !entry.path().canonicalize()?.starts_with(&app) {
                return Err(io::Error::other(format!(
                    "{} links out of the app",
                    entry.path().display()
                )));
            }
        }
    }
    Ok(())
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
        Other(&'a str, tar::EntryType),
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
                Entry::Other(path, kind) => (path, header(*kind, 0o644, 0), &[]),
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
    /// Then the download page is the switch: that folder is a random mount the player never sees,
    ///      so nothing is put there even where it could be written (as this test folder can).
    #[test]
    fn a_translocated_app_switches_by_the_download_page() {
        let mount = tempfile::tempdir().expect("a temp folder");
        let folder = mount.path().join("AppTranslocation/0A1B2C/d");
        let running = folder.join("Openfoot Manager.app");
        fs::create_dir_all(&running).expect("the translocated app");

        assert_eq!(
            place(&nightly_app(), &running),
            Err(SWITCH_BY_PAGE_ERROR.to_string())
        );
        assert!(others_in(&folder).is_empty());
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

    /// Given archives with an entry outside the nightly's app: another top folder (alone, or beside
    /// the whole app), a `..`, an absolute path, and a link out of the app
    /// When the player switches
    /// Then each is refused, and nothing is left in /Applications.
    #[test]
    fn an_entry_outside_the_app_is_refused() {
        let escapes = [
            archive(&[Entry::File("Other.app/Contents/x", b"x", 0o644)]),
            // The whole app, plus one entry beside it: refused whole, not unpacked in part.
            archive(&[
                Entry::Folder("Openfoot Manager Nightly.app/"),
                Entry::File(BINARY, b"nightly binary", 0o755),
                Entry::File("Other.app/Contents/x", b"x", 0o644),
            ]),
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

    /// Given an archive whose app is itself a link (to `.`, the folder it is unpacked into)
    /// When the player switches
    /// Then it is refused: what lands in /Applications must be the app, not a link to elsewhere.
    #[test]
    fn an_app_that_is_a_link_is_refused() {
        let (folder, running) = applications();
        let linked = archive(&[Entry::Link("Openfoot Manager Nightly.app", ".")]);

        assert_eq!(
            place(&linked, &running),
            Err(SWITCH_FAILED_ERROR.to_string())
        );
        assert!(others_in(folder.path()).is_empty());
    }

    /// Given an archive with a link that stays inside the app by its text, but resolves out of it
    /// through another link (`A -> S/../..` where `S -> ../..` is the app itself)
    /// When the player switches
    /// Then it is refused, and nothing is left.
    #[test]
    fn a_link_out_of_the_app_through_another_link_is_refused() {
        let (folder, running) = applications();
        let chained = archive(&[
            Entry::Folder("Openfoot Manager Nightly.app/"),
            Entry::Folder("Openfoot Manager Nightly.app/a/"),
            Entry::Folder("Openfoot Manager Nightly.app/a/b/"),
            Entry::Link("Openfoot Manager Nightly.app/a/b/S", "../.."),
            Entry::Link("Openfoot Manager Nightly.app/a/b/A", "S/../.."),
        ]);

        assert_eq!(
            place(&chained, &running),
            Err(SWITCH_FAILED_ERROR.to_string())
        );
        assert!(others_in(folder.path()).is_empty());
    }

    /// Given an app with a link that stays inside it, as a framework's `Versions/Current -> A`
    /// When the player switches
    /// Then it is placed, with the link kept.
    #[test]
    fn a_link_inside_the_app_is_kept() {
        let (folder, running) = applications();
        let framework = archive(&[
            Entry::Folder("Openfoot Manager Nightly.app/"),
            Entry::Folder("Openfoot Manager Nightly.app/Contents/"),
            Entry::Folder("Openfoot Manager Nightly.app/Contents/Versions/"),
            Entry::Folder("Openfoot Manager Nightly.app/Contents/Versions/A/"),
            Entry::Link(
                "Openfoot Manager Nightly.app/Contents/Versions/Current",
                "A",
            ),
            Entry::Link(
                "Openfoot Manager Nightly.app/Contents/Up",
                "Versions/A/../../Versions",
            ),
        ]);

        assert_eq!(
            place(&framework, &running),
            Ok(SwitchOutcome::InstalledBeside)
        );
        let current = folder
            .path()
            .join("Openfoot Manager Nightly.app/Contents/Versions/Current");
        assert_eq!(fs::read_link(current).expect("the link"), Path::new("A"));
    }

    /// Given archives holding an entry that is not a file, a folder or a link: a hard link, a
    ///      named pipe, a device
    /// When the player switches
    /// Then each is refused, and nothing is left.
    #[test]
    fn an_entry_of_another_kind_is_refused() {
        for kind in [
            tar::EntryType::Link,
            tar::EntryType::Fifo,
            tar::EntryType::Char,
        ] {
            let (folder, running) = applications();
            let odd = archive(&[
                Entry::Folder("Openfoot Manager Nightly.app/"),
                Entry::Other("Openfoot Manager Nightly.app/odd", kind),
            ]);

            assert_eq!(
                place(&odd, &running),
                Err(SWITCH_FAILED_ERROR.to_string()),
                "{kind:?}"
            );
            assert!(others_in(folder.path()).is_empty(), "{kind:?}");
        }
    }

    /// Given the nightly's app already in /Applications
    /// When a switch probes before going online
    /// Then it is already installed, and nothing is downloaded.
    #[test]
    fn the_probe_finds_the_other_app_already_installed() {
        let (folder, running) = applications();
        fs::create_dir_all(folder.path().join("Openfoot Manager Nightly.app"))
            .expect("the installed nightly");

        assert_eq!(
            probe_app_beside(&running, NIGHTLY),
            Ok(Some(SwitchOutcome::AlreadyInstalled))
        );
    }

    /// Given a file, and a link to nothing, where the nightly's app would go
    /// When a switch probes before going online
    /// Then the download page is the switch, not "already installed" (no build could run from
    ///      either), and the entry is left as it was.
    #[test]
    fn something_else_where_the_other_app_goes_is_left_alone() {
        let (folder, running) = applications();
        let target = folder.path().join("Openfoot Manager Nightly.app");
        fs::write(&target, b"not an app").expect("a file in the way");

        assert_eq!(
            probe_app_beside(&running, NIGHTLY),
            Err(SWITCH_BY_PAGE_ERROR.to_string())
        );
        assert_eq!(fs::read(&target).expect("the file"), b"not an app");

        #[cfg(unix)]
        {
            fs::remove_file(&target).expect("the file goes");
            std::os::unix::fs::symlink("Missing.app", &target).expect("a link to nothing");
            assert_eq!(
                probe_app_beside(&running, NIGHTLY),
                Err(SWITCH_BY_PAGE_ERROR.to_string())
            );
            assert_eq!(
                fs::read_link(&target).expect("the link"),
                Path::new("Missing.app")
            );
        }
    }

    /// Given an app run from a translocated copy, in a folder that could be written
    /// When a switch probes before going online
    /// Then the download page is the switch.
    #[test]
    fn the_probe_refuses_a_translocated_app() {
        let mount = tempfile::tempdir().expect("a temp folder");
        let running = mount
            .path()
            .join("AppTranslocation/0A1B2C/d/Openfoot Manager.app");
        fs::create_dir_all(&running).expect("the translocated app");

        assert_eq!(
            probe_app_beside(&running, NIGHTLY),
            Err(SWITCH_BY_PAGE_ERROR.to_string())
        );
    }

    /// Given an app whose folder cannot be written (here, one that does not exist)
    /// When a switch probes before going online
    /// Then the download page is the switch.
    #[test]
    fn the_probe_refuses_a_folder_it_cannot_write() {
        let folder = tempfile::tempdir().expect("a temp folder");
        let running = folder.path().join("gone/Openfoot Manager.app");

        assert_eq!(
            probe_app_beside(&running, NIGHTLY),
            Err(SWITCH_BY_PAGE_ERROR.to_string())
        );
    }

    /// Given a writable folder without the nightly's app
    /// When a switch probes before going online
    /// Then it may go ahead, and the probe leaves nothing behind.
    #[test]
    fn the_probe_clears_a_writable_folder() {
        let (folder, running) = applications();

        assert_eq!(probe_app_beside(&running, NIGHTLY), Ok(None));
        assert!(others_in(folder.path()).is_empty());
    }

    /// Given an archive with a link that climbs out of the app to the running app beside it
    ///      (`Contents/run -> ../../Openfoot Manager.app/Contents/MacOS/openfootmanager`), which
    ///      resolves to nothing in staging, one folder deeper
    /// When the player switches
    /// Then it is refused, and nothing is left: placed, that link would run this very build.
    #[test]
    fn a_link_to_the_running_app_is_refused() {
        let (folder, running) = applications();
        fs::write(
            running.join("Contents/MacOS/openfootmanager"),
            b"stable binary",
        )
        .expect("the running binary");
        let reaching = archive(&[
            Entry::Folder("Openfoot Manager Nightly.app/"),
            Entry::Folder("Openfoot Manager Nightly.app/Contents/"),
            Entry::Link(
                "Openfoot Manager Nightly.app/Contents/run",
                "../../Openfoot Manager.app/Contents/MacOS/openfootmanager",
            ),
        ]);

        assert_eq!(
            place(&reaching, &running),
            Err(SWITCH_FAILED_ERROR.to_string())
        );
        assert!(others_in(folder.path()).is_empty());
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
