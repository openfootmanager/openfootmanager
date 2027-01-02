mod before_upgrade;
pub mod game_database;
pub mod game_persistence;
pub mod json_column;
mod league_stats_upgrade;
pub mod legacy_migration;
pub mod manager_profile;
pub mod migrations;
pub mod played_on_there;
pub mod repositories;
pub mod save_copy;
pub mod save_index;
pub mod save_index_manager;
pub mod save_load_error;
pub mod save_manager;
pub(crate) mod stored_enum;
#[cfg(test)]
pub(crate) mod stored_text;
#[cfg(test)]
pub(crate) mod v020_saves;

pub use save_load_error::SaveLoadError;

/// The computer's time as save metadata and manager profiles keep it.
pub(crate) fn metadata_time_now() -> String {
    domain::date::Moment::from(std::time::SystemTime::now()).to_rfc3339_offset()
}
