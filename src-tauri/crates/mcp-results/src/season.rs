//! Results of the season and job tools.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::tool_results;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum SeasonStatus {
    Complete {},
    InProgress {
        remaining_fixtures: usize,
    },
    /// The user's league has played every fixture, but the season cannot be advanced yet: another
    /// division of his country is still playing (the same rule that refuses `season_advance`).
    OtherDivisionsStillPlaying {},
    NoLeague {},
}

impl fmt::Display for SeasonStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Complete {} => write!(
                f,
                "## Season Status: Complete ✅\n\nAll fixtures played. Use `season_advance` to proceed."
            ),
            Self::InProgress { remaining_fixtures } => write!(
                f,
                "## Season Status: In Progress\n\n**Remaining fixtures**: {remaining_fixtures}"
            ),
            Self::OtherDivisionsStillPlaying {} => write!(
                f,
                "## Season Status: In Progress\n\nYour league has played all its fixtures, but another division in your country is still playing. Keep using `time_advance`; `season_advance` is refused until this reports Complete."
            ),
            Self::NoLeague {} => write!(f, "## Season Status: No league active."),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeasonAdvanced {
    /// The completed season's summary, exactly as the end-of-season rollover reports it.
    pub summary: Value,
    pub fired: bool,
}

impl fmt::Display for SeasonAdvanced {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let dismissal = if self.fired {
            "\n\n**You have been fired.** Use `jobs_available` to find a new position."
        } else {
            ""
        };
        write!(
            f,
            "## Season Advanced\n\n### Completed Season Summary\n```json\n{:#}\n```{}\n\nUse `info_game_state` to inspect the regenerated season.",
            self.summary, dismissal
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AwardWinner {
    pub name: String,
    pub team: String,
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeasonAwards {
    pub golden_boot: Vec<AwardWinner>,
    pub assist_king: Vec<AwardWinner>,
    pub player_of_year: Vec<AwardWinner>,
    pub clean_sheet_king: Vec<AwardWinner>,
    pub most_appearances: Vec<AwardWinner>,
    pub young_player: Vec<AwardWinner>,
    pub manager_of_season: Vec<AwardWinner>,
}

fn write_award_table(
    f: &mut fmt::Formatter<'_>,
    title: &str,
    who: &str,
    winners: &[AwardWinner],
) -> fmt::Result {
    write!(f, "### {title}\n\n| # | {who} | Team | Value |\n|---|")?;
    writeln!(f, "{}|------|-------|", "-".repeat(who.len() + 2))?;
    for (i, winner) in winners.iter().enumerate() {
        writeln!(
            f,
            "| {} | {} | {} | {:.1} |",
            i + 1,
            winner.name,
            winner.team,
            winner.value
        )?;
    }
    Ok(())
}

impl fmt::Display for SeasonAwards {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "## Season Awards\n\n")?;
        let players = [
            ("🏆 Golden Boot", &self.golden_boot),
            ("🅰️ Assist King", &self.assist_king),
            ("⭐ Player of the Year", &self.player_of_year),
            ("🧤 Clean Sheet King", &self.clean_sheet_king),
            ("📋 Most Appearances", &self.most_appearances),
            ("🌟 Young Player", &self.young_player),
        ];
        for (title, winners) in players {
            if !winners.is_empty() {
                write_award_table(f, title, "Player", winners)?;
                writeln!(f)?;
            }
        }
        if !self.manager_of_season.is_empty() {
            write_award_table(
                f,
                "👔 Manager of the Season",
                "Manager",
                &self.manager_of_season,
            )?;
        }
        Ok(())
    }
}

/// What a club's board would ask of you if you took the club today: exactly the target you would
/// then be given. Meeting the place or the points is enough.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardPreview {
    pub competition: String,
    pub season: u32,
    /// `full_edition`, or `matches_left` for a club whose league season is under way (points only).
    pub scope: String,
    /// The highest place that meets the target; `None` when only points do.
    pub position_target: Option<u32>,
    /// The league points that meet the target, whatever the table says.
    pub points_floor: u32,
    /// The league matches the target covers.
    pub games: u32,
    /// The league wins the board hopes for; it never judges you on them.
    pub expected_wins: u32,
    /// The share of the wage budget wages must stay within, in percent: asked apart from the target.
    pub wage_budget_percent: Option<u32>,
    /// The club's Club OVR rank in the edition, 1 the strongest; `None` when you do not know its
    /// squad, or the board made no forecast.
    pub ovr_rank: Option<u32>,
}

impl fmt::Display for BoardPreview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(place) = self.position_target {
            write!(f, "place {place} or better, or ")?;
        }
        let left = if self.scope == "matches_left" {
            " left"
        } else {
            ""
        };
        write!(
            f,
            "{} points from the {} matches{left} ({} {})",
            self.points_floor, self.games, self.competition, self.season
        )?;
        if let Some(percent) = self.wage_budget_percent {
            write!(f, "; wages at or below {percent}% of the wage budget")?;
        }
        if self.expected_wins > 0 {
            write!(
                f,
                "; hoped for, not judged: {} league wins",
                self.expected_wins
            )?;
        }
        if let Some(rank) = self.ovr_rank {
            write!(f, "; Club OVR rank {rank}")?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobOpening {
    pub team_id: String,
    pub team_name: String,
    pub city: String,
    pub reputation: u32,
    pub last_league_position: Option<u32>,
    /// What the board would ask of you; `None` when it would set no target.
    #[serde(default)]
    pub board_preview: Option<BoardPreview>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AvailableJobs {
    pub jobs: Vec<JobOpening>,
}

impl fmt::Display for AvailableJobs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.jobs.is_empty() {
            return write!(
                f,
                "## Available Jobs\n\nNo job openings available right now."
            );
        }
        write!(
            f,
            "## Available Jobs ({} openings)\n\n| # | Team | City | Reputation | Last Position |\n|---|------|------|------------|---------------|\n",
            self.jobs.len()
        )?;
        for (i, job) in self.jobs.iter().enumerate() {
            let position = job
                .last_league_position
                .map_or_else(|| "-".to_string(), |p| p.to_string());
            writeln!(
                f,
                "| {} | {} ({}) | {} | {} | {} |",
                i + 1,
                job.team_name,
                job.team_id,
                job.city,
                job.reputation,
                position
            )?;
        }
        for job in &self.jobs {
            if let Some(preview) = &job.board_preview {
                write!(
                    f,
                    "\nThe board of {} would ask: {preview}.\n",
                    job.team_name
                )?;
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobApplicationOutcome {
    Hired,
    Rejected,
    InvalidTeam,
    AlreadyEmployed,
    SameTeam,
    NotBetterClub,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobApplication {
    pub outcome: JobApplicationOutcome,
}

impl fmt::Display for JobApplication {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self.outcome {
            JobApplicationOutcome::Hired => "✅ Hired! You are now the manager of this team.",
            JobApplicationOutcome::Rejected => "❌ Rejected. The team chose another candidate.",
            JobApplicationOutcome::InvalidTeam => "⚠️ Invalid team — no opening available.",
            JobApplicationOutcome::AlreadyEmployed => "⚠️ You already have a team. Resign first.",
            JobApplicationOutcome::SameTeam => "⚠️ You are already managing this team.",
            JobApplicationOutcome::NotBetterClub => "⚠️ This club is not a step up from your current position. Only better clubs will consider an employed manager.",
        };
        write!(f, "## Job Application Result\n\n{text}")
    }
}

/// What the board expects of your league season and where you stand against it. `mandate` is
/// `None` when the board has set you no target: out of work, or before any edition is scheduled.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoardExpectation {
    pub mandate: Option<BoardMandate>,
}

/// The board's target for one league edition, and the season so far as the board counts it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoardMandate {
    pub competition: String,
    pub season: u32,
    /// False before the edition's first match, or between the phases of a split season.
    pub in_play: bool,
    /// `full_edition`, or `matches_left` after a mid-season takeover (points only).
    pub scope: String,
    /// The highest place that meets the target; `None` when only points do.
    pub position_target: Option<u32>,
    /// The league points that meet the target, whatever the table says.
    pub points_floor: u32,
    pub requested_points: f64,
    pub games: u32,
    pub place: Option<u32>,
    pub clubs: u32,
    pub points: u32,
    pub played: u32,
    pub remaining: u32,
    /// The league matches you were judged on, the points they brought and were expected to bring
    /// at kick-off, and the fewest points at which the board counts you on course.
    pub judged: u32,
    pub earned: u32,
    pub expected_points: f64,
    pub on_course_from: u32,
    pub on_course: bool,
    /// Your club's Club OVR rank in the edition, 1 the strongest, when the board forecast it.
    pub ovr_rank: Option<u32>,
    /// Satisfaction lost (negative) or gained since the board was last satisfied, by cause.
    pub pressure_results: i32,
    pub pressure_finance: i32,
    pub pressure_review: i32,
    /// What the board's warning letters blame: `results`, `finances` or `both`.
    pub blamed: String,
}

impl fmt::Display for BoardExpectation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(m) = &self.mandate else {
            return write!(
                f,
                "## Board Expectation\n\nThe board has set you no target."
            );
        };
        let target = match m.position_target {
            Some(place) => format!("place {place} or better, or {} points", m.points_floor),
            None => format!("{} points", m.points_floor),
        };
        let place = m.place.map_or_else(
            || "-".to_string(),
            |place| format!("{place} of {}", m.clubs),
        );
        write!(
            f,
            "## Board Expectation — {} {}\n\n\
             | Field | Value |\n|-------|-------|\n\
             | Scope | {} |\n\
             | In Play | {} |\n\
             | Target | {target} over {} matches (asks for {:.1}) |\n\
             | Place | {place} |\n\
             | Points | {} from {} played, {} left |\n\
             | Course | {} from {} judged, needs {} (expected {:.1}): {} |\n\
             | Club OVR Rank | {} |\n\
             | Since Last Satisfied | results {:+}, finance {:+}, review {:+} |\n\
             | Board Blames | {} |",
            m.competition,
            m.season,
            m.scope,
            if m.in_play { "Yes" } else { "No" },
            m.games,
            m.requested_points,
            m.points,
            m.played,
            m.remaining,
            m.earned,
            m.judged,
            m.on_course_from,
            m.expected_points,
            // No match judged yet is no verdict: "on course" from nothing would be vacuous.
            if m.judged == 0 {
                "not judged"
            } else if m.on_course {
                "on course"
            } else {
                "off course"
            },
            m.ovr_rank
                .map_or_else(|| "-".to_string(), |rank| rank.to_string()),
            m.pressure_results,
            m.pressure_finance,
            m.pressure_review,
            m.blamed,
        )
    }
}

tool_results!(
    SeasonStatus,
    SeasonAdvanced,
    SeasonAwards,
    AvailableJobs,
    JobApplication,
    BoardExpectation,
);
