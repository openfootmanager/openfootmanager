//! Formatting utilities for converting game data into agent-readable text.
//!
//! Phase 2 starts with minimal structured text; Phase 5 upgrades to rich markdown.

use std::collections::HashMap;

pub(super) fn press_answer_choices() -> String {
    let ids = ofm_core::news::press_conference::PressReaction::response_ids()
        .collect::<Vec<_>>()
        .join(", ");
    format!("response_id must be one of {ids}.")
}

/// Translate a backend error (e.g. "be.error.noActiveGameSession", or a key followed by
/// `?name=value&...`) into a human-readable message that helps agents self-correct.
pub fn translate_error(error: &str) -> String {
    let (key, query) = error.split_once('?').unwrap_or((error, ""));
    let params = crate::mcp_server::result::text_params(query);
    translate_error_with(key, &params).unwrap_or_else(|| format!("Error: {error}"))
}

/// The readable message for `key` with its `params`, or `None` when nothing maps the key.
///
/// A key that carries parameters is the screen's own sentence from `en.json` through
/// `backend_text::resolve_error`, the one resolver (not a second copy of the wording), with its
/// parameters filled in and a parameter that is itself a key in words: a sentence written here for
/// the bare key has no slot for them, so it would drop what the agent needs (a budget, a save id).
/// A key without parameters is the sentence written here when there is one, else the same
/// resolver. A key `en.json` has no text for stays raw, so a missing translation is visible rather
/// than hidden.
fn translate_error_with(key: &str, params: &HashMap<String, String>) -> Option<String> {
    let screen_text = || crate::mcp_server::backend_text::resolve_error(key, params);
    if !params.is_empty() {
        if let Some(text) = screen_text() {
            return Some(text);
        }
    }
    let fixed = fixed_message(key);
    if fixed != format!("Error: {key}") {
        return Some(fixed);
    }
    screen_text()
}

/// The messages that need no parameter; `Error: <key>` for a key with none.
fn fixed_message(key: &str) -> String {
    match key {
        "be.error.liveMatch.notYourMatch" => {
            "Your club has its own match today. Start that one with match_start, or call time_advance to have it played for you."
                .to_string()
        }
        "be.error.unknownMatchMode" => {
            "Unknown match mode. Use live, spectator or instant.".to_string()
        }
        "be.error.noActiveGameSession" => {
            "No active game session. Start or load a game first.".to_string()
        }
        "be.error.noTeamAssigned" => "You need a club. Use `game_select_team` only for your first club. For your next job, use `jobs_available` and `jobs_apply`.".to_string(),
        "be.error.teamNotFound" => "Team not found. Check the team ID and try again.".to_string(),
        "be.error.playerNotFound" => {
            "Player not found. Check the player ID and try again.".to_string()
        }
        "be.error.playerNotInSquad" => "Player is not in your squad.".to_string(),
        crate::SAVE_MANAGER_UNAVAILABLE_ERROR => {
            "Save manager is unavailable. This is an internal error.".to_string()
        }
        "be.error.noActiveSaveSession" => {
            "No active save session. Load or create a save first.".to_string()
        }
        "be.error.noActiveStatsSession" => "No active stats session.".to_string(),
        "be.error.createManager.nameRequired" => {
            "Manager first and last name are required.".to_string()
        }
        "be.error.createManager.nationalityRequired" => {
            "Manager nationality is required.".to_string()
        }
        "be.error.createManager.invalidDobFormat" => {
            "Date of birth must be in YYYY-MM-DD format.".to_string()
        }
        "be.error.createManager.minAge" => "Manager must be at least 30 years old.".to_string(),
        "be.error.createManager.invalidDob" => "Invalid date of birth.".to_string(),
        "be.error.createManager.nameMaxLength" => {
            "Manager name must be 30 characters or less.".to_string()
        }
        "be.error.createManager.startYearMin" => "Start year must be 1900 or later.".to_string(),
        "be.error.createManager.invalidStartPhase" => {
            "Invalid start phase. Use 'seasonStart' or 'midSeason'.".to_string()
        }
        "be.error.createManager.historyDepthMax" => "History depth exceeds maximum.".to_string(),
        "be.error.transfers.invalidYouthScoutingRegion" => {
            "Unsupported youth scouting region. Use Domestic or International.".to_string()
        }
        "be.error.transfers.invalidYouthScoutingObjective" => {
            "Unsupported youth scouting objective. Use Balanced, HighPotential or ReadySoon."
                .to_string()
        }
        "be.error.transfers.invalidYouthScoutingTargetPosition" => {
            "Unsupported youth scouting target position. Use GK, DF, MF or FW.".to_string()
        }
        "be.error.invalidSquadRole" => "Invalid squad role. Use 'Senior' or 'Youth'.".to_string(),
        "be.error.youthAcademyOverage" => {
            "Player is too old for youth academy (must be 21 or under).".to_string()
        }
        "be.error.invalidDateOfBirth" => "Invalid date of birth format.".to_string(),
        "be.error.worldReadFileFailed" => {
            "Failed to read world file. Check the file path.".to_string()
        }
        "be.error.staffMemberNotFound" => "Staff member not found. Check the staff ID.".to_string(),
        "be.error.staffMemberAlreadyEmployed" => "Staff member is already employed.".to_string(),
        "be.error.staffMemberNotInTeam" => "Staff member is not in your team.".to_string(),
        "be.error.seasonNotComplete" => {
            "Season is not yet complete. Finish all fixtures first.".to_string()
        }
        "be.error.managedTeamNotFound" => {
            "Your managed team could not be found in the game state.".to_string()
        }
        "be.error.playerNotInClub" => "Player is not in your club.".to_string(),
        "be.error.unknownFacilityType" => {
            "Unknown facility type. Use 'training', 'medical', or 'scouting'.".to_string()
        }
        "be.error.unknownTrainingFocus" => {
            "Unknown training focus. Use Physical, Technical, Tactical, Defending, Attacking or \
             Recovery. Only a player's individual focus can be cleared by omitting it."
                .to_string()
        }
        "be.error.unknownTrainingIntensity" => {
            "Unknown training intensity. Use Low, Medium or High.".to_string()
        }
        "be.error.unknownTrainingSchedule" => {
            "Unknown training schedule. Use Intense, Balanced or Light.".to_string()
        }
        ofm_core::custom_tactics::INVALID_PLAY_STYLE_ERROR => {
            "Unknown play style. Use Balanced, Attacking, Defensive, Possession, Counter or HighPress."
                .to_string()
        }
        "be.error.saveNotFound" => "Save not found. Check the save ID.".to_string(),
        "be.error.transfers.loanBorrowerCannotAffordWages" => {
            "The borrowing club cannot afford this wage share: it would exceed its wage budget."
                .to_string()
        }
        "be.error.contracts.boardWagePolicy" => {
            "Board wage policy blocks this renewal: wage would exceed budget.".to_string()
        }
        "be.error.contracts.boardHireWagePolicy" => {
            "Board wage policy blocks this hire: wage would exceed budget.".to_string()
        }
        "be.error.contracts.noAssistantManagerAssigned" => {
            "No assistant manager assigned. Hire one first.".to_string()
        }
        "be.error.contracts.playerHasNoActiveContract" => {
            "Player has no active contract.".to_string()
        }
        "be.error.contracts.playerNotFreeAgent" => "Player is not a free agent.".to_string(),
        "be.error.contracts.terminationWouldLeaveMatchdaySquadShort" => {
            "Cannot terminate: would leave matchday squad too short.".to_string()
        }
        "be.error.finance.facilityUpgradeInsufficientFunds" => {
            "Insufficient funds for facility upgrade.".to_string()
        }
        "be.error.finance.amountOverflow" => {
            "This cash movement is too large to record.".to_string()
        }
        "be.error.finance.openingBalanceReserved" => {
            "Opening balance posts are created automatically and cannot be submitted directly."
                .to_string()
        }
        "be.error.finance.boardSupportAlreadyUsed" => {
            "Board support already used this season.".to_string()
        }
        "be.error.finance.sponsorPitchActiveSponsor" => {
            "Already have an active sponsor.".to_string()
        }
        "be.error.scouting.scoutNotInTeam" => "Scout is not in your team.".to_string(),
        "be.error.scouting.scoutNotFound" => "Scout not found. Check the staff ID.".to_string(),
        "be.error.scouting.playerAlreadyScouted" => "Player is already being scouted.".to_string(),
        "be.error.transfers.cannotBidOnOwnPlayer" => "Cannot bid on your own player.".to_string(),
        "be.error.transfers.insufficientFunds" => "Insufficient transfer funds.".to_string(),
        "be.error.transfers.buyerCannotAffordFee" => {
            "The buying club can no longer afford this fee.".to_string()
        }
        "be.error.transfers.offerNotPending" => "Offer is no longer pending.".to_string(),
        "be.error.transfers.transferWindowClosed" => "Transfer window is closed.".to_string(),
        "be.error.mcp.noLeagueYet" => {
            "No league found. The season may not have started yet.".to_string()
        }
        "be.error.mcp.teamAlreadyAssigned" => {
            "You already manage a team. Use `jobs_apply` to switch.".to_string()
        }
        "be.error.mcp.cannotDeleteActiveSave" => {
            "Cannot delete the save you are playing. Use `game_exit` first.".to_string()
        }
        "be.error.mcp.missingParameter" => "A required parameter is missing.".to_string(),
        "be.error.mcp.invalidParameter" => "A parameter has an invalid value.".to_string(),
        "be.error.liveMatch.pressConferenceAlreadyHeld" => {
            "You have already held a press conference about your club's latest match.".to_string()
        }
        "be.error.teamTalk.unknownTone" => {
            "Unknown team talk tone. Use calm, motivational, assertive, aggressive, praise or disappointed.".to_string()
        }
        "be.error.liveMatch.unknownPressAnswer" => {
            format!("Unknown response_id. {}", press_answer_choices())
        }
        "be.error.liveMatch.pressQuestionAnsweredTwice" => {
            "Each question can be answered only once: a `question_id` is repeated.".to_string()
        }
        "be.error.liveMatch.noCompletedMatch" => {
            "No completed match found for your team.".to_string()
        }
        "be.error.liveMatch.fixtureNotScheduled" => {
            "This fixture is no longer scheduled and cannot be played.".to_string()
        }
        "be.error.noActiveLiveMatch" => {
            "No live match is in progress. Start one with `match_start`.".to_string()
        }
        "be.error.teamTalk.notAtABreak" => {
            "A team talk can only be given at half-time (or half-time \
             of extra time) of a live match, or right after your match has finished. Step the \
             match to half-time with `match_step`, or give it after `match_finish`."
                .to_string()
        }
        "be.error.teamTalk.alreadyGiven" => {
            "You have already given the team talk for this moment. The next one is at the next \
             half-time, or after the match."
                .to_string()
        }
        "be.error.liveMatch.shootoutOrderNotNow" => {
            "The shootout order can only be set once the shootout has started, before its first \
             kick."
                .to_string()
        }
        "be.error.liveMatch.shootoutOrderNotYourSide" => {
            "You can only set your own side's shootout order.".to_string()
        }
        "be.error.liveMatch.notYourSide" => {
            "You can only give orders to your own team: that side is not yours.".to_string()
        }
        "be.error.liveMatch.shootoutOrderNotEligible" => {
            "The order must list each player in your current shootout order exactly once \
             (see `match_snapshot`)."
                .to_string()
        }
        "be.error.liveMatch.noSubstitutionsForShootout" => {
            "No substitutions once extra time is over: the shootout is taken by the players on \
             the pitch at the final whistle."
                .to_string()
        }
        "be.error.liveMatch.noLeague" => "No league data is available for this match.".to_string(),
        "be.error.liveMatch.fixtureNotFound" => {
            "The selected fixture could not be found. Check the fixture ID and try again."
                .to_string()
        }
        "be.error.liveMatch.emptySquad" => {
            "One of the teams cannot field seven players, so there is no match to open. Call \
             `time_advance`: the match is forfeited, 3-0 to the side that can play or 0-0 if \
             neither can, and the day moves on. Warnings about your own squad need \
             `continue_anyway` set to true."
                .to_string()
        }
        "be.error.liveMatch.maxSubstitutionsReached" => {
            "Maximum substitutions reached: no more changes are allowed in this match.".to_string()
        }
        "be.error.liveMatch.matchOver" => {
            "The match is over, so nothing about it can change. Call `match_finish` to end it."
                .to_string()
        }
        "be.error.liveMatch.preMatchSwapTooLate" => {
            "Pre-match swaps are only allowed before kick-off.".to_string()
        }
        "be.error.liveMatch.cannotSubstituteSentOffPlayer" => {
            "A sent-off player cannot be substituted.".to_string()
        }
        "be.error.liveMatch.playerNotOnPitch" => {
            "That player is not on the pitch; check `match_snapshot` for who has left it.".to_string()
        }
        "be.error.liveMatch.noKeeper" => {
            "Your side has no goalkeeper on the pitch, so the match cannot go on. Bring one on \
             (`Substitute`) or put an outfield player in goal (`PutInGoal`) with `match_command`; \
             `match_snapshot` lists who can do either."
                .to_string()
        }
        "be.error.liveMatch.keeperAlreadyOn" => {
            "That side already has a goalkeeper on the pitch, so nobody else can go in goal."
                .to_string()
        }
        "be.error.liveMatch.playerAlreadySubstitutedOff" => {
            "That player has already been substituted off and cannot return.".to_string()
        }
        "be.error.liveMatch.playerNotOnBench" => {
            "That player is not on the bench; check `match_snapshot` for the substitutes."
                .to_string()
        }
        "be.error.liveMatch.playerNotInStartingXi" => {
            "That player is not in the starting XI.".to_string()
        }
        _ => format!("Error: {}", key),
    }
}

#[cfg(test)]
mod tests {
    use super::translate_error;

    /// Given a tool that needs a club
    /// When a manager without one asks for help
    /// Then the error distinguishes the first choice from later job applications.
    #[test]
    fn the_missing_club_error_explains_both_ways_to_get_a_job() {
        let message = translate_error("be.error.noTeamAssigned");

        assert!(message.contains("game_select_team"));
        assert!(message.contains("first club"));
        assert!(message.contains("jobs_available"));
        assert!(message.contains("jobs_apply"));
    }

    #[test]
    fn completed_fixture_error_is_rendered_for_mcp() {
        assert_eq!(
            translate_error("be.error.liveMatch.fixtureNotScheduled"),
            "This fixture is no longer scheduled and cannot be played."
        );
    }

    /// Given a match that a side has too few players for, when its refusal is rendered for the agent, then it
    /// names the tool that settles the match and both scores that can be awarded.
    #[test]
    fn the_empty_squad_refusal_says_how_the_match_is_settled() {
        let message = translate_error("be.error.liveMatch.emptySquad");
        for part in ["time_advance", "3-0", "0-0"] {
            assert!(message.contains(part), "{part} is not in {message:?}");
        }
    }

    /// Given a refused tone, when rendered for the agent, then the accepted tones are named.
    #[test]
    fn the_tone_error_lists_the_team_talk_choices() {
        let message = translate_error("be.error.teamTalk.unknownTone");
        for tone in [
            "calm",
            "motivational",
            "assertive",
            "aggressive",
            "praise",
            "disappointed",
        ] {
            assert!(message.contains(tone));
        }
    }

    /// Given an unknown press answer, when rendered for the agent, then it identifies the bad field.
    #[test]
    fn the_answer_error_explains_which_identifier_to_correct() {
        let message = translate_error("be.error.liveMatch.unknownPressAnswer");
        assert!(message.contains("response_id"));
        assert!(message.contains("brief"));
    }

    /// Given the refusal of a training focus nobody defined, when rendered for an agent, then it
    /// names every focus there is.
    #[test]
    fn the_unknown_training_focus_refusal_names_the_known_ones() {
        let rendered = translate_error("be.error.unknownTrainingFocus");
        for known in ofm_core::training::training_focus_attributes() {
            let name = format!("{:?}", known.focus);
            assert!(rendered.contains(&name), "{name} is not in {rendered:?}");
        }
    }

    /// Given an unknown intensity or schedule, when rendered, then the agent sees the choices.
    #[test]
    fn training_refusals_name_the_intensities_and_schedules() {
        for (key, choices) in [
            (
                "be.error.unknownTrainingIntensity",
                ["Low", "Medium", "High"],
            ),
            (
                "be.error.unknownTrainingSchedule",
                ["Intense", "Balanced", "Light"],
            ),
        ] {
            let message = translate_error(key);
            for choice in choices {
                assert!(message.contains(choice), "{choice} missing from {message}");
            }
        }
    }

    /// Given an unknown style, when the refusal is rendered, then it names every play style.
    #[test]
    fn the_style_refusal_names_the_known_styles() {
        let message = translate_error("be.error.customTactic.invalidPlayStyle");
        for style in [
            "Balanced",
            "Attacking",
            "Defensive",
            "Possession",
            "Counter",
            "HighPress",
        ] {
            assert!(message.contains(style), "{style} missing from {message}");
        }
    }

    /// Given a bad start mode, when rendered, then only modes that start a match are offered.
    #[test]
    fn the_match_mode_refusal_names_the_start_modes() {
        let message = translate_error("be.error.unknownMatchMode");
        for mode in ["live", "spectator", "instant"] {
            assert!(message.contains(mode), "{mode} missing from {message}");
        }
        assert!(!message.contains("delegate"));
    }

    /// Given any action blocked by a live match, when the tool explains the refusal,
    /// then it tells the manager how to proceed without listing only some actions.
    #[test]
    fn the_live_match_refusal_tells_the_manager_to_finish_first() {
        let key = "be.error.liveMatch.inProgress";
        assert_eq!(translate_error(key), "Finish the match first.");
    }

    /// Given the refusals an agent can meet when it sets its shootout order, substitutes after
    /// extra time, or acts with no live match, when rendered for the agent, then each is a readable
    /// message rather than a raw key.
    #[test]
    fn the_shootout_order_refusals_are_renderable() {
        for key in [
            "be.error.noActiveLiveMatch",
            "be.error.liveMatch.shootoutOrderNotNow",
            "be.error.liveMatch.shootoutOrderNotYourSide",
            "be.error.liveMatch.notYourSide",
            "be.error.liveMatch.shootoutOrderNotEligible",
            "be.error.liveMatch.noSubstitutionsForShootout",
        ] {
            let rendered = translate_error(key);
            assert!(!rendered.contains(key), "{key} renders as {rendered:?}");
        }
    }

    /// Given the two refusals a team talk can meet (no moment to give one in, and the moment's
    /// talk already given), when rendered for an agent, then each is a readable message.
    #[test]
    fn the_team_talk_refusals_are_renderable() {
        for key in [
            "be.error.teamTalk.notAtABreak",
            "be.error.teamTalk.alreadyGiven",
        ] {
            let rendered = translate_error(key);
            assert!(!rendered.contains(key), "{key} renders as {rendered:?}");
        }
    }

    /// Given the squad floor's refusal for a group, as the application reports it (the key, then
    ///       the group as a key of its own)
    /// When rendered for an agent
    /// Then it is the screen's sentence with the group named in words, not the raw key (#1416)
    #[test]
    fn the_squad_floor_group_refusal_is_readable_with_its_group() {
        let rendered = translate_error(
            "be.error.squadFloor.wouldLeaveShort?group=common.positionGroups.Goalkeeper",
        );

        assert_eq!(
            rendered,
            "This player cannot leave: the squad would fall below the minimum a club must keep. \
             Position group affected: Goalkeepers."
        );
    }

    /// Given the squad floor's refusal for the senior count (the floor as a param)
    /// When rendered for an agent
    /// Then it is the screen's sentence with the number filled in.
    #[test]
    fn the_squad_floor_seniors_refusal_is_readable_with_its_floor() {
        let rendered = translate_error("be.error.squadFloor.wouldLeaveSeniorsShort?floor=15");

        assert_eq!(
            rendered,
            "This player cannot leave: the club would be left with fewer than 15 senior players, \
             the minimum a club must keep."
        );
    }

    /// Given a key with parameters that no mapping and no `en.json` entry covers
    /// When rendered for an agent
    /// Then it is still the key itself, so the unmapped case stays visible.
    #[test]
    fn a_parameterised_key_with_no_text_stays_raw() {
        let key = "be.error.mcp.noSuchKeyAnywhere?country=Peru";

        assert_eq!(translate_error(key), format!("Error: {key}"));
    }

    /// Given the other parameterised errors the shared services return to a tool (a loan the
    ///       borrower cannot afford, a save that is missing or too new, a scout with no free slot,
    ///       a manager missing from a save, a facility upgrade the club cannot pay, the board's
    ///       wage policy), each as the application reports it
    /// When rendered for an agent
    /// Then each is the screen's English sentence with its parameters filled in (money as the
    ///      screen writes it), never the raw key or an unfilled slot (#1416)
    #[test]
    fn the_other_parameterised_refusals_read_in_words() {
        for (error, expected) in [
            (
                "be.error.transfers.loanBorrowerCannotAffordWages?budget=50000",
                "The borrowing club cannot afford this wage share. Its weekly wage budget is €50",
            ),
            (
                "be.error.saveNotFound?saveId=slot-3",
                "Save 'slot-3' not found.",
            ),
            (
                "be.error.scouting.scoutAssignmentFull?currentCount=1&maxSlots=2",
                "Scout is already assigned to another scouting task (1/2 assignments).",
            ),
            (
                "be.error.saveLoad.incompatibleVersion?saveVersion=9&supported=7",
                "(save v9; this build supports up to v7)",
            ),
            (
                "be.error.gamePersistence.managerNotFound?managerId=mgr-1",
                "Manager 'mgr-1' was not found in this save.",
            ),
            (
                "be.error.finance.facilityUpgradeInsufficientFunds?amount=250000",
                "Insufficient funds for this facility upgrade. Need €250",
            ),
            (
                "be.error.contracts.boardWagePolicy?budget=50000",
                "Keep weekly wages near €50",
            ),
            (
                "be.error.contracts.boardHireWagePolicy?budget=50000",
                "Keep weekly wages near €50",
            ),
        ] {
            let rendered = translate_error(error);

            assert!(
                rendered.contains(expected),
                "{error} renders as {rendered:?}"
            );
            assert!(
                !rendered.contains("be.error.") && !rendered.contains("{{"),
                "{error} renders as {rendered:?}"
            );
        }
    }

    /// Given the keys that also have a sentence written for an agent, reported with no
    ///       parameter (the bare key)
    /// When rendered for an agent
    /// Then it is that sentence, not `en.json`'s with an unfilled slot; with its parameter the
    ///      same key is the screen's sentence (the test above), so neither is lost
    #[test]
    fn a_bare_key_with_a_written_sentence_keeps_it_and_leaves_no_slot() {
        for (key, sentence) in [
            ("be.error.saveNotFound", "Save not found. Check the save ID."),
            (
                "be.error.transfers.loanBorrowerCannotAffordWages",
                "The borrowing club cannot afford this wage share: it would exceed its wage budget.",
            ),
            (
                "be.error.contracts.boardWagePolicy",
                "Board wage policy blocks this renewal: wage would exceed budget.",
            ),
            (
                "be.error.contracts.boardHireWagePolicy",
                "Board wage policy blocks this hire: wage would exceed budget.",
            ),
            (
                "be.error.finance.facilityUpgradeInsufficientFunds",
                "Insufficient funds for facility upgrade.",
            ),
        ] {
            assert_eq!(translate_error(key), sentence, "{key}");
        }
    }

    /// Every live-match refusal key the screen can show (`be.error.liveMatch.*` in `en.json`, the
    /// source of the locales) is a readable sentence for an agent, not a raw key: a key added
    /// there without an arm here fails this test by name.
    #[test]
    fn every_live_match_refusal_key_has_a_message() {
        fn leaves(node: &serde_json::Value, prefix: &str, out: &mut Vec<String>) {
            match node.as_object() {
                Some(children) => {
                    for (name, child) in children {
                        leaves(child, &format!("{prefix}.{name}"), out);
                    }
                }
                None => out.push(prefix.to_string()),
            }
        }
        let en: serde_json::Value =
            serde_json::from_str(include_str!("../../../src/i18n/locales/en.json"))
                .expect("en.json parses");
        let mut keys = Vec::new();
        leaves(
            &en["be"]["error"]["liveMatch"],
            "be.error.liveMatch",
            &mut keys,
        );

        assert!(keys.len() > 10, "found only {keys:?}");
        let raw: Vec<&String> = keys
            .iter()
            .filter(|key| translate_error(key).contains(key.as_str()))
            .collect();
        assert!(raw.is_empty(), "no message for {raw:?}");
    }

    /// The wrapper renders a key exactly once.
    ///
    /// `err_result` (`tools/mod.rs`) already calls `translate_error` on its way out, so a tool that
    /// translated its own errors handed the wrapper a finished sentence, which fell through to the
    /// `_` arm and came back wearing an "Error: " prefix. The prefix is what a reader sees when the
    /// rule is broken again.
    #[test]
    fn translating_a_key_twice_is_not_the_same_as_translating_it_once() {
        let once = translate_error("be.error.playerNotInSquad");
        assert_eq!(once, "Player is not in your squad.");
        assert_eq!(
            translate_error(&once),
            "Error: Player is not in your squad.",
            "a second pass wraps the sentence — tools must emit keys, not prose"
        );
    }

    /// Every `be.error.*` key an MCP tool emits has to be renderable, or the agent is handed the
    /// key itself. This keeps `formatting.rs` in step with the tools as they grow, rather than
    /// trusting whoever adds the next one to remember.
    #[test]
    fn every_key_the_tools_emit_has_a_mapping() {
        let mut unmapped: Vec<String> = Vec::new();

        for (path, source) in tool_sources() {
            for key in keys_in(&source) {
                if translate_error(&key) == format!("Error: {}", key) {
                    unmapped.push(format!("{}: {}", path, key));
                }
            }
        }

        assert!(
            unmapped.is_empty(),
            "these keys reach the agent unrendered — add them to `translate_error`:\n{}",
            unmapped.join("\n")
        );
    }

    /// No tool translates its own errors.
    ///
    /// This is the rule the change exists to establish, and the one the other two tests do not
    /// hold: revert every call site and they both still pass, because `translate_error` itself is
    /// unchanged. What went wrong was never the function — it was 57 call sites invoking it before
    /// the wrapper did. So the check is on the layering: `tools_impl` returns keys, and
    /// `err_result` in `tools/mod.rs` is the only place one becomes a sentence.
    #[test]
    fn no_tool_renders_its_own_errors() {
        let offenders: Vec<String> = tool_sources()
            .into_iter()
            .filter(|(_, source)| source.contains("translate_error"))
            .map(|(path, _)| path)
            .collect();

        assert!(
            offenders.is_empty(),
            "these tools translate before returning, so `err_result` re-wraps the sentence and \
             the agent reads \"Error: \" on a key that is mapped fine:\n{}",
            offenders.join("\n")
        );
    }

    /// Every `tools_impl` source file, as (path, contents).
    fn tool_sources() -> Vec<(String, String)> {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/mcp_server/tools_impl");
        let mut sources = Vec::new();

        for entry in std::fs::read_dir(dir).expect("tools_impl is readable") {
            let path = entry.expect("readable entry").path();
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let source = std::fs::read_to_string(&path).expect("readable source");
            sources.push((path.display().to_string(), source));
        }

        assert!(!sources.is_empty(), "found no tools_impl sources to scan");
        sources
    }

    /// Every `"be.error…"` string literal in a source file.
    fn keys_in(source: &str) -> Vec<String> {
        let mut found = Vec::new();
        let mut rest = source;
        while let Some(start) = rest.find("\"be.error.") {
            let after = &rest[start + 1..];
            match after.find('"') {
                Some(end) => {
                    found.push(after[..end].to_string());
                    rest = &after[end..];
                }
                None => break,
            }
        }
        found
    }
}
