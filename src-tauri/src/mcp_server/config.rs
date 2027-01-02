/// Configuration for the MCP server, parsed from CLI arguments.
#[derive(Debug, Clone)]
pub struct McpConfig {
    /// Port to listen on for MCP SSE connections.
    pub port: u16,

    /// Tool restriction mode: "sandbox" or "competition".
    pub mode: McpMode,

    /// Individual tools to disable (on top of mode restrictions).
    pub disabled_tools: Vec<String>,

    /// Path to world JSON + team ID for auto-bootstrap before MCP starts.
    /// Format: "world.json,team_abc123"
    pub auto_start: Option<AutoStartConfig>,

    /// Start without a GUI window (headless).
    pub no_gui: bool,

    /// Minimum delay between time_advance calls (ms).
    pub min_tick_delay_ms: u64,

    /// Auto-save every N in-game days (0 = disabled).
    pub auto_save_interval_days: u32,

    /// Manager first name for auto-start (default: "Agent").
    pub manager_name: Option<String>,

    /// Manager last name for auto-start (default: "Manager").
    pub manager_last_name: Option<String>,

    /// Manager nationality for auto-start (default: team's country).
    pub manager_nationality: Option<String>,

    /// Allowed hosts for DNS rebinding protection.
    pub allowed_hosts: Vec<String>,

    /// Registers `dev_full_game_state`, the whole game as JSON, for the end-to-end harness. Test
    /// infrastructure: refused in competition mode, where an agent must not hold the oracle.
    pub dev_full_state: bool,
}

#[derive(Debug, Clone)]
pub struct AutoStartConfig {
    pub world_path: String,
    /// Team ID to manage. Required for RosterBaseline worlds or when the
    /// exported world's user manager has no team. Optional for HistoricalSnapshot
    /// worlds where the manager already has a team assigned.
    pub team_id: Option<String>,
    pub options: crate::commands::game::McpCareerOptions,
}

fn apply_career_option(
    options: &mut crate::commands::game::McpCareerOptions,
    flag: &str,
    value: &str,
) -> Result<(), String> {
    let invalid = || format!("Invalid {flag} '{value}'");
    match flag {
        "--mcp-seed" => options.seed = Some(value.parse().map_err(|_| invalid())?),
        "--mcp-start-year" => options.start_year = Some(value.parse().map_err(|_| invalid())?),
        "--mcp-history-depth-years" => {
            options.history_depth_years = Some(value.parse().map_err(|_| invalid())?);
        }
        _ => options.start_phase = Some(value.to_string()),
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpMode {
    Sandbox,
    Competition,
}

impl McpMode {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "sandbox" => Some(Self::Sandbox),
            "competition" => Some(Self::Competition),
            _ => None,
        }
    }

    /// Tools that are disabled in this mode (not registered at all).
    pub fn disabled_tools(&self) -> &'static [&'static str] {
        match self {
            Self::Sandbox => &[],
            Self::Competition => &[
                "game_new",
                "game_preview_team",
                "game_select_team",
                "game_export_world",
                "game_exit",
                "game_load_save",
                // The shared folder can hold a player's careers and their pre-upgrade copies.
                "game_delete_save",
                // The raw dump holds every club's players and finances; competition agents follow
                // the same knowledge rule as players (maintainer ruling, 22 Oct).
                "info_game_state",
                "dev_full_game_state",
                // It reads what the dump leaves out: any two clubs' match in full.
                "info_match_report",
            ],
        }
    }
}

/// The tool that exists only for the end-to-end harness (see [`McpConfig::dev_full_state`]).
pub const DEV_FULL_STATE_TOOL: &str = "dev_full_game_state";

impl McpConfig {
    /// Every tool left out of `tools/list`: the mode's restrictions, the `--mcp-disable-tools`
    /// list, and the dev dump unless `--dev-full-state` asked for it.
    pub fn hidden_tools(&self) -> Vec<String> {
        let mut hidden: Vec<String> = self
            .mode
            .disabled_tools()
            .iter()
            .map(|tool| tool.to_string())
            .collect();
        hidden.extend(self.disabled_tools.iter().cloned());
        if !self.dev_full_state {
            hidden.push(DEV_FULL_STATE_TOOL.to_string());
        }
        hidden
    }
}

/// Parse MCP-related CLI arguments from the process arguments.
///
/// Returns `Ok(None)` if `--mcp-port` is not present (i.e. MCP server should not start).
/// Returns `Err(msg)` if validation fails (e.g. invalid --mcp-mode, competition mode
/// without --mcp-auto-start).
pub fn parse_mcp_config_from_args() -> Result<Option<McpConfig>, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    parse_mcp_config_from_iter(args)
}

/// Core parsing logic shared by production and test entry points.
///
/// Accepts an iterator of string tokens (CLI arguments) and returns
/// `Ok(Some(McpConfig))` on success, `Ok(None)` if `--mcp-port` is absent,
/// or `Err(msg)` on validation failure.
pub(crate) fn parse_mcp_config_from_iter<I, S>(args: I) -> Result<Option<McpConfig>, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut port: Option<u16> = None;
    let mut mode: Option<McpMode> = None;
    let mut disabled_tools = Vec::new();
    let mut auto_start: Option<AutoStartConfig> = None;
    let mut career_options = crate::commands::game::McpCareerOptions::default();
    let mut no_gui = false;
    let mut dev_full_state = false;
    let mut min_tick_delay_ms: u64 = 0;
    let mut auto_save_interval_days: u32 = 7;
    let mut manager_name: Option<String> = None;
    let mut manager_last_name: Option<String> = None;
    let mut manager_nationality: Option<String> = None;

    let args: Vec<String> = args.into_iter().map(|s| s.as_ref().to_string()).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--mcp-port" => {
                i += 1;
                if i < args.len() {
                    match args[i].parse() {
                        Ok(p) => port = Some(p),
                        Err(_) => {
                            log::warn!("[mcp-config] Invalid --mcp-port '{}', ignoring", args[i])
                        }
                    }
                }
            }
            "--mcp-mode" => {
                i += 1;
                if i < args.len() {
                    mode = Some(McpMode::parse(&args[i]).ok_or_else(|| {
                        format!(
                            "Invalid --mcp-mode '{}' (expected 'sandbox' or 'competition')",
                            args[i]
                        )
                    })?);
                }
            }
            "--mcp-disable-tools" => {
                i += 1;
                if i < args.len() {
                    disabled_tools = args[i].split(',').map(|s| s.trim().to_string()).collect();
                }
            }
            "--mcp-auto-start" => {
                i += 1;
                if i < args.len() {
                    let parts: Vec<&str> = args[i].splitn(2, ',').collect();
                    auto_start = Some(AutoStartConfig {
                        world_path: parts[0].to_string(),
                        team_id: parts.get(1).map(|s| s.to_string()),
                        options: Default::default(),
                    });
                }
            }
            "--mcp-seed"
            | "--mcp-start-year"
            | "--mcp-start-phase"
            | "--mcp-history-depth-years" => {
                let flag = args[i].clone();
                i += 1;
                let value = args.get(i).ok_or_else(|| format!("{flag} needs a value"))?;
                apply_career_option(&mut career_options, &flag, value)?;
            }
            "--no-gui" => {
                no_gui = true;
            }
            "--dev-full-state" => {
                dev_full_state = true;
            }
            "--min-tick-delay-ms" => {
                i += 1;
                if i < args.len() {
                    match args[i].parse() {
                        Ok(val) => min_tick_delay_ms = val,
                        Err(_) => log::warn!(
                            "[mcp-config] Invalid --min-tick-delay-ms '{}', using default 0",
                            args[i]
                        ),
                    }
                }
            }
            "--auto-save-interval-days" => {
                i += 1;
                if i < args.len() {
                    match args[i].parse() {
                        Ok(val) => auto_save_interval_days = val,
                        Err(_) => log::warn!(
                            "[mcp-config] Invalid --auto-save-interval-days '{}', using default 7",
                            args[i]
                        ),
                    }
                }
            }
            "--manager-name" => {
                i += 1;
                if i < args.len() {
                    manager_name = Some(args[i].clone());
                }
            }
            "--manager-last-name" => {
                i += 1;
                if i < args.len() {
                    manager_last_name = Some(args[i].clone());
                }
            }
            "--manager-nationality" => {
                i += 1;
                if i < args.len() {
                    manager_nationality = Some(args[i].clone());
                }
            }
            _ => {}
        }
        i += 1;
    }

    let Some(p) = port else {
        return Ok(None);
    };

    let mode = mode.unwrap_or(McpMode::Sandbox);

    match auto_start.as_mut() {
        Some(auto_start) => auto_start.options = career_options,
        None if career_options != Default::default() => {
            return Err(
                "--mcp-seed, --mcp-start-year, --mcp-start-phase and --mcp-history-depth-years need \
                 --mcp-auto-start"
                    .to_string(),
            );
        }
        None => {}
    }

    // Validate: competition mode requires --mcp-auto-start
    if mode == McpMode::Competition && auto_start.is_none() {
        return Err(
            "--mcp-mode competition requires --mcp-auto-start (world.json[,team_id])".to_string(),
        );
    }

    // The full dump lets an agent read every club's players and finances, which competition mode
    // exists to withhold: an agent must not be able to start its own server with it.
    if mode == McpMode::Competition && dev_full_state {
        return Err(
            "--dev-full-state is test infrastructure and cannot be combined with --mcp-mode competition"
                .to_string(),
        );
    }

    Ok(Some(McpConfig {
        port: p,
        mode,
        disabled_tools,
        auto_start,
        no_gui,
        min_tick_delay_ms,
        auto_save_interval_days,
        manager_name,
        manager_last_name,
        manager_nationality,
        allowed_hosts: vec!["localhost".into(), "127.0.0.1".into(), "::1".into()],
        dev_full_state,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_mcp_config_no_args() {
        // No --mcp-port means no MCP server
        assert!(parse_mcp_config_from_iter::<Vec<String>, String>(vec![])
            .unwrap()
            .is_none());
    }

    #[test]
    fn parse_mcp_config_with_port() {
        let config = parse_mcp_config_from_iter(["--mcp-port", "3001"])
            .unwrap()
            .expect("config");
        assert_eq!(config.port, 3001);
        assert_eq!(config.mode, McpMode::Sandbox);
        assert!(config.disabled_tools.is_empty());
        assert!(!config.no_gui);
    }

    #[test]
    fn parse_mcp_config_competition_mode() {
        let config = parse_mcp_config_from_iter([
            "--mcp-port",
            "3001",
            "--mcp-mode",
            "competition",
            "--mcp-auto-start",
            "world.json",
        ])
        .unwrap()
        .expect("config");
        assert_eq!(config.mode, McpMode::Competition);
        assert!(config.disabled_tools.is_empty());
        assert!(config.auto_start.is_some());
    }

    /// Given the app launched with a seed, start year, phase and history after `--mcp-auto-start`
    /// When the arguments are parsed
    /// Then the auto-start carries the same options `game_new` takes.
    #[test]
    fn auto_start_accepts_the_same_options() {
        let config = parse_mcp_config_from_iter([
            "--mcp-port",
            "3000",
            "--mcp-auto-start",
            "random,team_abc",
            "--mcp-seed",
            "7",
            "--mcp-start-year",
            "2030",
            "--mcp-start-phase",
            "midSeason",
            "--mcp-history-depth-years",
            "0",
        ])
        .unwrap()
        .expect("config");

        let options = config.auto_start.expect("auto_start").options;
        assert_eq!(options.seed, Some(7));
        assert_eq!(options.start_year, Some(2030));
        assert_eq!(options.start_phase.as_deref(), Some("midSeason"));
        assert_eq!(options.history_depth_years, Some(0));
    }

    /// Given a career flag with no value after it
    /// When the arguments are parsed
    /// Then startup is refused rather than the flag being ignored.
    #[test]
    fn a_career_flag_without_a_value_is_refused() {
        let refused = parse_mcp_config_from_iter(["--mcp-port", "3000", "--mcp-seed"]);

        assert_eq!(refused.unwrap_err(), "--mcp-seed needs a value");
    }

    /// Given career flags but no `--mcp-auto-start`
    /// When the arguments are parsed
    /// Then startup is refused rather than the flags being dropped.
    #[test]
    fn career_flags_without_auto_start_are_refused() {
        let refused = parse_mcp_config_from_iter(["--mcp-port", "3000", "--mcp-seed", "7"]);

        assert!(refused.unwrap_err().contains("need --mcp-auto-start"));
    }

    #[test]
    fn parse_mcp_config_all_args() {
        let config = parse_mcp_config_from_iter([
            "--mcp-port",
            "3001",
            "--mcp-mode",
            "competition",
            "--mcp-disable-tools",
            "club_upgrade_facility",
            "--mcp-auto-start",
            "world.json,team_abc123",
            "--no-gui",
            "--min-tick-delay-ms",
            "100",
            "--auto-save-interval-days",
            "14",
            "--manager-name",
            "Agent 1",
            "--manager-nationality",
            "England",
        ])
        .unwrap()
        .expect("config");
        assert_eq!(config.port, 3001);
        assert_eq!(config.mode, McpMode::Competition);
        assert_eq!(config.disabled_tools, vec!["club_upgrade_facility"]);
        let auto_start = config.auto_start.expect("auto_start");
        assert_eq!(auto_start.world_path, "world.json");
        assert_eq!(auto_start.team_id, Some("team_abc123".to_string()));
        assert!(config.no_gui);
        assert_eq!(config.min_tick_delay_ms, 100);
        assert_eq!(config.auto_save_interval_days, 14);
        assert_eq!(config.manager_name.as_deref(), Some("Agent 1"));
        assert_eq!(config.manager_nationality.as_deref(), Some("England"));
    }

    /// Given competition mode, when the mode restrictions are collected,
    /// then setup, save deletion, the two state dumps and the match report are hidden.
    #[test]
    fn competition_hides_the_setup_tools_and_the_state_dumps() {
        assert_eq!(
            McpMode::Competition.disabled_tools(),
            [
                "game_new",
                "game_preview_team",
                "game_select_team",
                "game_export_world",
                "game_exit",
                "game_load_save",
                "game_delete_save",
                "info_game_state",
                "dev_full_game_state",
                "info_match_report",
            ]
        );
        assert!(McpMode::Sandbox.disabled_tools().is_empty());
    }

    /// Given each tool that shares its write with a screen command (#592)
    /// When the hidden tools are listed in each mode
    /// Then a competing agent still cannot choose a club or load a save, still can scout, apply
    ///      for jobs and set his shootout order, and a sandbox agent can do all of them.
    #[test]
    fn sharing_a_command_opens_no_tool_to_a_competing_agent() {
        let hidden = |mode: McpMode, tool: &str| mode.disabled_tools().contains(&tool);
        for (tool, hidden_in_competition) in [
            ("game_select_team", true),
            ("game_load_save", true),
            ("scout_send", false),
            ("scout_youth_cancel", false),
            ("scout_youth_reassign", false),
            ("jobs_apply", false),
            ("match_set_shootout_order", false),
        ] {
            assert_eq!(
                hidden(McpMode::Competition, tool),
                hidden_in_competition,
                "{tool}"
            );
            assert!(!hidden(McpMode::Sandbox, tool), "{tool}");
        }
    }

    /// Given the dev flag is not passed, in either mode
    /// When the hidden tools are listed
    /// Then the dev dump is hidden, and with the flag in sandbox mode it is not.
    #[test]
    fn the_dev_dump_exists_only_when_asked_for() {
        let config = |args: &[&str]| {
            let mut all = vec!["--mcp-port", "3001"];
            all.extend_from_slice(args);
            parse_mcp_config_from_iter(all).unwrap().expect("config")
        };

        assert!(config(&[])
            .hidden_tools()
            .contains(&DEV_FULL_STATE_TOOL.to_string()));
        let with_flag = config(&["--dev-full-state"]);
        assert!(with_flag.dev_full_state);
        assert!(!with_flag
            .hidden_tools()
            .contains(&DEV_FULL_STATE_TOOL.to_string()));
    }

    /// Given the dev flag together with competition mode
    /// When the arguments are parsed
    /// Then startup is refused: a competition agent cannot launch its own server with the oracle.
    #[test]
    fn the_dev_flag_cannot_be_combined_with_competition_mode() {
        let refused = parse_mcp_config_from_iter([
            "--mcp-port",
            "3001",
            "--mcp-mode",
            "competition",
            "--mcp-auto-start",
            "world.json",
            "--dev-full-state",
        ]);

        let message = refused.expect_err("the combination is refused");
        assert!(message.contains("--dev-full-state"), "{message}");
    }

    /// Given competition mode
    /// When the hidden tools are listed
    /// Then neither state dump is available to the agent.
    #[test]
    fn competition_never_lists_a_state_dump() {
        let config = parse_mcp_config_from_iter([
            "--mcp-port",
            "3001",
            "--mcp-mode",
            "competition",
            "--mcp-auto-start",
            "world.json",
        ])
        .unwrap()
        .expect("config");

        let hidden = config.hidden_tools();

        for tool in ["info_game_state", DEV_FULL_STATE_TOOL] {
            assert!(hidden.contains(&tool.to_string()), "{tool} is available");
        }
    }

    #[test]
    fn competition_mode_without_auto_start_returns_err() {
        let result =
            parse_mcp_config_from_iter(["--mcp-port", "3001", "--mcp-mode", "competition"]);
        assert!(result.is_err());
        assert!(result
            .unwrap_err()
            .contains("--mcp-mode competition requires --mcp-auto-start"));
    }

    #[test]
    fn invalid_mcp_mode_returns_err() {
        let result =
            parse_mcp_config_from_iter(["--mcp-port", "3001", "--mcp-mode", "invalid_mode"]);
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.contains("Invalid --mcp-mode"));
        assert!(err.contains("invalid_mode"));
    }
}
