use crate::league::{Fixture, GroupState, KnockoutRoundState, StandingEntry};
use serde::{Deserialize, Serialize};
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

/// The frozen outcome of one finished competition edition, identified by
/// `(competition_id, season)`. Never rewritten once recorded.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompletedEdition {
    pub competition_id: String,
    pub season: u32,
    pub completed_on: String,
    pub champion_id: String,
    pub participant_ids: Vec<String>,
    pub standings: Vec<StandingEntry>,
    #[serde(default)]
    pub groups: Vec<GroupState>,
    #[serde(default)]
    pub knockout_rounds: Vec<KnockoutRoundState>,
    pub fixtures: Vec<Fixture>,
}

impl CompletedEdition {
    pub fn is_edition_of(&self, competition_id: &str, season: u32) -> bool {
        self.competition_id == competition_id && self.season == season
    }
}

/// Every finished edition of a career. Do not rely on their order: they are added as they finish,
/// and a loaded save has them by competition, then season.
///
/// The game is copied each time a day advances, and this only ever grows (about 27 MB of JSON a
/// season with every match played). So the copies share one list: copying the archive costs
/// nothing, and the list itself is copied only if one of them is written while another is alive.
/// Read and written as the `Vec` it holds.
#[derive(Debug, Clone, Default)]
pub struct EditionArchive(Arc<Vec<CompletedEdition>>);

impl From<Vec<CompletedEdition>> for EditionArchive {
    fn from(editions: Vec<CompletedEdition>) -> Self {
        Self(Arc::new(editions))
    }
}

impl Deref for EditionArchive {
    type Target = Vec<CompletedEdition>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for EditionArchive {
    fn deref_mut(&mut self) -> &mut Self::Target {
        Arc::make_mut(&mut self.0)
    }
}

impl Serialize for EditionArchive {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edition(competition_id: &str, season: u32) -> CompletedEdition {
        CompletedEdition {
            competition_id: competition_id.into(),
            season,
            completed_on: "2034-05-20".into(),
            champion_id: "a".into(),
            participant_ids: vec!["a".into(), "b".into()],
            standings: vec![StandingEntry::new("a".into())],
            groups: Vec::new(),
            knockout_rounds: Vec::new(),
            fixtures: Vec::new(),
        }
    }

    /// Given an archive with a finished edition
    /// When it is copied, as the game is each time a day advances
    /// Then both read the same list in memory: no edition was copied
    #[test]
    fn a_copy_of_the_archive_shares_its_editions() {
        let archive = EditionArchive::from(vec![edition("eng-1", 2033)]);

        let copy = archive.clone();

        assert_eq!(copy.len(), 1);
        assert!(std::ptr::eq(archive.as_ptr(), copy.as_ptr()));
    }

    /// Given a copy of the archive, still alive
    /// When a newly finished edition is added to the original
    /// Then the original holds both editions and the copy keeps the one it had
    #[test]
    fn adding_an_edition_leaves_an_earlier_copy_as_it_was() {
        let mut archive = EditionArchive::from(vec![edition("eng-1", 2033)]);
        let copy = archive.clone();

        archive.push(edition("eng-1", 2034));

        let seasons = |editions: &EditionArchive| -> Vec<u32> {
            editions.iter().map(|edition| edition.season).collect()
        };
        assert_eq!(seasons(&archive), [2033, 2034]);
        assert_eq!(seasons(&copy), [2033]);
    }
}
