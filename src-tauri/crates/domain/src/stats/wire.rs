//! World files keep the original lists. Stream them so a long career never needs a second,
//! expanded copy of its history.
use super::{PlayerMatchStatsRecord, StatsState, TeamMatchStatsRecord};
use serde::de::{DeserializeSeed, Error, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

struct Rows<F>(F);

impl<F, I> Serialize for Rows<F>
where
    F: Fn() -> I,
    I: Iterator,
    I::Item: Serialize,
{
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq((self.0)())
    }
}

impl Serialize for StatsState {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_struct("StatsState", 2)?;
        state.serialize_field("player_matches", &Rows(|| self.player_matches()))?;
        state.serialize_field("team_matches", &Rows(|| self.team_matches()))?;
        state.end()
    }
}

struct ReadRows<'a, T> {
    stats: &'a mut StatsState,
    push: fn(&mut StatsState, T),
}

impl<'de, T: Deserialize<'de>> DeserializeSeed<'de> for ReadRows<'_, T> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_seq(self)
    }
}

impl<'de, T: Deserialize<'de>> Visitor<'de> for ReadRows<'_, T> {
    type Value = ();

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a list of match records")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut rows: A) -> Result<(), A::Error> {
        while let Some(row) = rows.next_element()? {
            (self.push)(self.stats, row);
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(field_identifier, rename_all = "snake_case")]
enum Field {
    PlayerMatches,
    TeamMatches,
    #[serde(other)]
    Other,
}

struct History;

impl<'de> Visitor<'de> for History {
    type Value = StatsState;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("match history")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut lists: A) -> Result<StatsState, A::Error> {
        let mut stats = StatsState::default();
        if lists
            .next_element_seed(ReadRows::<PlayerMatchStatsRecord> {
                stats: &mut stats,
                push: StatsState::push_player,
            })?
            .is_some()
        {
            lists.next_element_seed(ReadRows::<TeamMatchStatsRecord> {
                stats: &mut stats,
                push: StatsState::push_team,
            })?;
        }
        Ok(stats)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut fields: A) -> Result<StatsState, A::Error> {
        let mut stats = StatsState::default();
        let mut players_seen = false;
        let mut teams_seen = false;
        while let Some(field) = fields.next_key()? {
            match field {
                Field::PlayerMatches if players_seen => {
                    return Err(A::Error::duplicate_field("player_matches"));
                }
                Field::TeamMatches if teams_seen => {
                    return Err(A::Error::duplicate_field("team_matches"));
                }
                Field::PlayerMatches => {
                    players_seen = true;
                    fields.next_value_seed(ReadRows::<PlayerMatchStatsRecord> {
                        stats: &mut stats,
                        push: StatsState::push_player,
                    })?;
                }
                Field::TeamMatches => {
                    teams_seen = true;
                    fields.next_value_seed(ReadRows::<TeamMatchStatsRecord> {
                        stats: &mut stats,
                        push: StatsState::push_team,
                    })?;
                }
                Field::Other => {
                    fields.next_value::<IgnoredAny>()?;
                }
            }
        }
        Ok(stats)
    }
}

impl<'de> Deserialize<'de> for StatsState {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_struct("StatsState", &["player_matches", "team_matches"], History)
    }
}
