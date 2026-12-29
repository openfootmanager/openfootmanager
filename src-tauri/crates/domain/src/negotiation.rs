use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default, TS)]
#[serde(rename_all = "snake_case")]
pub enum NegotiationMood {
    #[default]
    Calm,
    Firm,
    Tense,
    Positive,
    Guarded,
}

/// What the other club showed after the last exchange of a negotiation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default, TS)]
#[serde(default)]
pub struct ClubMood {
    pub mood: NegotiationMood,
    pub tension: u8,
    pub patience: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(default)]
pub struct NegotiationFeedback {
    pub mood: NegotiationMood,
    pub headline_key: String,
    pub detail_key: Option<String>,
    pub tension: u8,
    pub patience: u8,
    pub round: u8,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub params: HashMap<String, String>,
}
