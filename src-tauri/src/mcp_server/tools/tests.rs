use super::*;

fn args(json: serde_json::Value) -> Option<serde_json::Map<String, serde_json::Value>> {
    json.as_object().cloned()
}

/// Given a new career, when help describes the start, then it mentions the seed and clubless option.
#[test]
fn the_catalog_describes_the_clubless_flow_of_game_new() {
    let description = tool_catalog()
        .into_iter()
        .find(|(name, _, _)| *name == "game_new")
        .map(|(_, description, _)| description)
        .unwrap();

    assert!(description.contains("seed") && description.contains("clubless"));
}

/// Given an agent looking up game_select_team
/// When the catalog describes the choice
/// Then it limits the choice to the first club and names both tools for finding another job.
#[test]
fn club_selection_help_explains_how_to_find_the_next_job() {
    let (_, description, _) = tool_catalog()
        .into_iter()
        .find(|(name, _, _)| *name == "game_select_team")
        .expect("club selection in the catalog");

    assert!(description.contains("first club"));
    assert!(description.contains("jobs_available"));
    assert!(description.contains("jobs_apply"));
    assert!(description.contains("match_finish"));
}

/// Given a manager looking up intensity, when help lists the training tool,
/// then it explains which reserves work harder and how to keep sessions light.
#[test]
fn the_catalog_explains_how_low_intensity_spares_the_reserves() {
    let (_, description, _) = tool_catalog()
        .into_iter()
        .find(|(name, _, _)| *name == "training_set_focus_intensity")
        .unwrap();
    assert!(description.contains("outside the likely XI"));
    assert!(description.contains("over 85% condition train at High"));
    assert!(description.contains("Low keeps sessions light for everyone"));
}

/// Given an agent looking for "recent results"
/// When it searches the catalog, which matches a phrase of the description
/// Then `info_fixtures` is described by it
#[test]
fn the_fixtures_tool_is_found_by_recent_results() {
    assert!(tool_catalog()
        .iter()
        .any(|(name, description, _)| *name == "info_fixtures"
            && description.contains("recent results")));
}

/// Given either tool in the catalog, when I look up the IDs, then the entry
/// tells me how to go from the fixture list to today's match.
#[test]
fn the_catalog_links_the_fixture_list_to_match_start() {
    for (tool, other) in [
        ("info_fixtures", "match_start"),
        ("match_start", "info_fixtures"),
    ] {
        let (_, description, _) = tool_catalog()
            .into_iter()
            .find(|(name, _, _)| *name == tool)
            .expect("catalog entry");
        for term in [other, "competition_id", "fixture_id", "today"] {
            assert!(
                description.contains(term),
                "{tool} lacks {term}: {description}"
            );
        }
    }
}

/// Given the match_start schema, when I read either ID, then it points to info_fixtures.
#[test]
fn both_match_start_ids_point_to_the_fixture_list() {
    let schema = match_start_schema();
    for id in ["competition_id", "fixture_id"] {
        let description = schema["properties"][id]["description"].as_str().unwrap();
        assert!(description.contains("info_fixtures"), "{description}");
    }
}

/// Given the info_match_report tool as an agent lists it and as it finds it in the help
/// When the agent reads which ids to send
/// Then each place says where in info_game_state's reply they are
#[test]
fn a_match_reports_ids_are_named_by_their_place_in_the_game_state() {
    let (_, help, _) = tool_catalog()
        .into_iter()
        .find(|(name, _, _)| *name == "info_match_report")
        .unwrap();
    let schema = info_match_report_schema();
    let properties = &schema["properties"];
    for (id, place) in [
        ("competition_id", "game.competitions[i].id"),
        ("fixture_id", "game.competitions[i].fixtures[j].id"),
    ] {
        let parameter = properties[id]["description"].as_str().unwrap();
        assert!(parameter.contains(place), "{parameter}");
        assert!(help.contains(&format!("{id} = {place}")), "{help}");
    }
}

/// Given an agent request with a numeric focus, when routed, then the stored focus survives without an event.
#[test]
fn a_focus_of_the_wrong_type_reaches_the_command_as_supplied() {
    use crate::commands::game::testkit::make_bootstrap_test_game;
    use crate::mcp_server::tools_impl::testkit::McpTestApp;
    use domain::team::TrainingFocus;

    let mut game = make_bootstrap_test_game();
    game.manager.hire("team1".into());
    game.players[0].training_focus = Some(TrainingFocus::Technical);
    let app = McpTestApp::with_game(game);
    let revision = app.game().revision;
    let input = args(serde_json::json!({"player_id":"team1-player-0", "focus":0}));
    let result = player_focus_request(app.ctx.clone(), &input);
    assert_eq!(
        result.structured_content.unwrap()["error"]["key"],
        "be.error.unknownTrainingFocus"
    );
    assert_eq!(
        app.game().players[0].training_focus,
        Some(TrainingFocus::Technical)
    );
    assert_eq!(app.game().revision, revision);
    assert_eq!(app.changes_announced(), 0);
}

/// Given an agent reading what `time_advance` offers
/// When it reads the schema and the catalog entry
/// Then both name `continue_anyway`, and the schema does not require it.
#[test]
fn time_advance_tells_agents_they_may_continue_anyway() {
    let schema = time_advance_schema();
    let (_, description, _) = tool_catalog()
        .into_iter()
        .find(|(name, _, _)| *name == "time_advance")
        .expect("the catalog lists time_advance");

    assert_eq!(schema["properties"][CONTINUE_ANYWAY]["type"], "boolean");
    assert_eq!(schema.get("required"), None);
    assert!(description.contains(CONTINUE_ANYWAY), "{description}");
}

use std::collections::{BTreeMap, BTreeSet};

/// Given the competition-mode decision (the raw dump is not available to a competition agent)
/// When the docs and the registration are read
/// Then both say so, and every tool the mode hides is named in the docs.
#[test]
fn the_docs_match_the_competition_mode_decision() {
    let docs = include_str!("../../../../docs/MCP_SERVER.md");
    let competition_docs = docs
        .split("## Competition Mode\n")
        .nth(1)
        .expect("competition-mode documentation")
        .split("\n---")
        .next()
        .unwrap();
    for tool in crate::mcp_server::config::McpMode::Competition.disabled_tools() {
        assert!(
            competition_docs.contains(&format!("- `{tool}`")),
            "the competition-mode docs list no bullet for the hidden tool {tool}"
        );
    }
    let info_source = include_str!("../tools_impl/info.rs");
    let info_comment = info_source.split("pub fn info_game_state").next().unwrap();
    assert!(
        info_comment.contains("not available in competition mode"),
        "the implementation comment must state the decision"
    );
    let sources = source();
    let registration = sources
        .split("// info_game_state")
        .nth(1)
        .unwrap()
        .split("tools_impl::info::info_game_state")
        .next()
        .unwrap();
    assert!(registration.contains("hidden in competition mode"));
    let description = registration
        .lines()
        .filter_map(first_string_literal)
        .nth(1)
        .expect("registered tool description");
    assert!(description.contains("not available in competition mode"));
}

/// The tool reference of `docs/MCP_SERVER.md`.
fn tool_reference() -> &'static str {
    include_str!("../../../../docs/MCP_SERVER.md")
        .split_once("\n## Tool Reference\n")
        .expect("the docs have a tool reference")
        .1
        .split("\n## ")
        .next()
        .unwrap()
}

/// A category heading's name and tool count: `### Club (8 tools)` gives `("Club", 8)`. A heading
/// without a count is not a category.
fn category_heading(line: &str) -> Option<(&str, usize)> {
    let (name, count) = line.strip_prefix("### ")?.rsplit_once(" (")?;
    let count = count
        .strip_suffix(" tools)")
        .or_else(|| count.strip_suffix(" tool)"))?;
    Some((name, count.parse().ok()?))
}

/// The (category, tool) pair of every row in the category tables of `reference`.
fn documented_tools(reference: &str) -> Vec<(&str, &str)> {
    let mut category = None;
    let mut tools = Vec::new();
    for line in reference.lines() {
        if line.starts_with("### ") {
            category = category_heading(line).map(|(name, _)| name);
        }
        let row = line
            .strip_prefix("| `")
            .and_then(|first_cell| first_cell.split_once("` |"));
        if let (Some(category), Some((tool, _))) = (category, row) {
            tools.push((category, tool));
        }
    }
    tools
}

/// Given an agent looking up game_list_saves
/// When the catalog and the docs describe it
/// Then both say the same, the in-game progress included.
#[test]
fn the_save_list_is_described_alike_in_the_catalog_and_the_docs() {
    let (_, description, _) = tool_catalog()
        .into_iter()
        .find(|(name, _, _)| *name == "game_list_saves")
        .expect("the save list in the catalog");

    assert!(description.contains("in-game progress"));
    assert!(tool_reference().contains(&format!("| `game_list_saves` | {description} |")));
}

/// Given the tool catalog
/// When the first line of the docs' tool reference is read
/// Then it states how many tools and how many categories the catalog has.
#[test]
fn the_docs_state_how_many_tools_and_categories_there_are() {
    let catalog = tool_catalog();
    let categories: BTreeSet<_> = catalog.iter().map(|(_, _, category)| category).collect();
    let stated = format!(
        "{} tools are available across {} categories.",
        catalog.len(),
        categories.len()
    );

    // At the start of a line: "197 tools" also contains "97 tools".
    assert!(
        tool_reference()
            .lines()
            .any(|line| line.starts_with(&stated)),
        "docs/MCP_SERVER.md does not say: {stated}"
    );
}

/// Given the tool catalog
/// When the category headings in the docs are read
/// Then there is one for each category, with the number of tools the catalog has in it.
#[test]
fn each_category_heading_in_the_docs_counts_its_tools() {
    let mut in_catalog = BTreeMap::new();
    for (_, _, category) in tool_catalog() {
        *in_catalog.entry(category).or_insert(0_usize) += 1;
    }
    let mut in_docs: Vec<_> = tool_reference()
        .lines()
        .filter_map(category_heading)
        .collect();
    in_docs.sort_unstable();

    assert_eq!(in_docs, in_catalog.into_iter().collect::<Vec<_>>());
}

/// Given the tool catalog
/// When the rows of the category tables in the docs are read
/// Then every tool has exactly one, under its own category, and no row names another tool.
#[test]
fn the_docs_list_every_tool_once_under_its_category() {
    let mut in_catalog: Vec<_> = tool_catalog()
        .into_iter()
        .map(|(tool, _, category)| (category, tool))
        .collect();
    in_catalog.sort_unstable();
    let mut in_docs = documented_tools(tool_reference());
    in_docs.sort_unstable();

    assert_eq!(in_docs, in_catalog);
}

/// Given the supported press answers, when an agent reads the parameter or a refusal,
/// then both name exactly the IDs the conference accepts.
#[test]
fn the_press_answer_instructions_list_every_accepted_response_id() {
    use ofm_core::news::press_conference::PressReaction;

    let schema = press_conference_schema();
    let description = schema["properties"]["answers_json"]["description"]
        .as_str()
        .unwrap();
    let refusal =
        crate::mcp_server::formatting::translate_error("be.error.liveMatch.unknownPressAnswer");
    let mut expected = [
        "humble",
        "fair",
        "positive",
        "focused",
        "grateful",
        "patience",
        "appreciate",
        "understand",
        "confident",
        "ambitious",
        "shared",
        "defiant",
        "frustrated",
        "curt",
        "evasive",
        "accept",
        "detailed",
        "apologize",
        "deflect",
        "praise",
        "demanding",
        "brief",
    ];
    expected.sort_unstable();
    for text in [description, refusal.as_str()] {
        let (_, choices) = text.split_once("response_id must be one of ").unwrap();
        let mut ids: Vec<_> = choices.trim_end_matches('.').split(", ").collect();
        ids.sort_unstable();
        assert_eq!(ids, expected);
        for id in ids {
            assert!(PressReaction::for_answer(id).is_ok(), "{id}");
        }
    }
}

/// Given the live match schema, when its required selectors are read,
/// then mode is required and either an index or both identity fields select the fixture.
#[test]
fn the_match_start_schema_allows_either_selector() {
    let schema = match_start_schema();
    assert_eq!(schema.get("required"), Some(&serde_json::json!(["mode"])));
    assert_eq!(
        schema.get("anyOf"),
        Some(&serde_json::json!([
            {"required":["fixture_index"]}, {"required":["competition_id", "fixture_id"]}
        ]))
    );
}

/// Given the router source
/// When every `Err(..) =>` arm in it is read
/// Then each one builds its result through `err_result` or `Failure`, never by hand, so a
/// refusal always carries its key.
#[test]
fn every_error_arm_routes_through_the_one_builder() {
    let sources = source();
    let offenders: Vec<&str> = sources
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("Err(") && line.contains("=>"))
        .filter(|line| {
            let result = line
                .split_once("=>")
                .map_or("", |(_, result)| result.trim());
            !(result.starts_with("Ok(err_result(")
                || result.starts_with("return Ok(e)")
                || result.contains("Failure::"))
        })
        .collect();

    assert!(
        offenders.is_empty(),
        "error arms that do not go through `err_result` or `Failure`:\n{}",
        offenders.join("\n")
    );
}

/// Given every production source file of the MCP server
/// When they are searched for the ways to build an error result
/// Then those appear only in `result.rs`, so no tool can return an
/// error result without a structured key.
#[test]
fn only_the_result_builder_makes_error_results() {
    const FORBIDDEN: &[&str] = &[
        "is_error",
        "structured_error",
        "CallToolResult::success",
        "CallToolResult::error",
    ];
    let mut offenders = Vec::new();
    for (path, text) in server_sources() {
        for token in FORBIDDEN {
            if text.contains(token) {
                offenders.push(format!("{}: {token}", path.display()));
            }
        }
    }

    assert!(
        offenders.is_empty(),
        "built outside result.rs:\n{}",
        offenders.join("\n")
    );
}

// Walk the disk so even an area missing from mod.rs gets checked. Only these two
// files may quote the error constructors, one to use them and one to test for them.
fn server_sources() -> Vec<(std::path::PathBuf, String)> {
    fn collect(
        root: &std::path::Path,
        dir: &std::path::Path,
        found: &mut Vec<(std::path::PathBuf, String)>,
    ) {
        for entry in std::fs::read_dir(dir).expect("readable directory") {
            let path = entry.expect("readable entry").path();
            if path.is_dir() {
                collect(root, &path, found);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let relative = path.strip_prefix(root).unwrap();
                if relative != std::path::Path::new("result.rs")
                    && relative != std::path::Path::new("tools/tests.rs")
                {
                    found.push((
                        relative.to_owned(),
                        std::fs::read_to_string(path).expect("readable source"),
                    ));
                }
            }
        }
    }

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/mcp_server");
    let mut found = Vec::new();
    collect(&root, &root, &mut found);
    found
}

fn source() -> String {
    server_sources()
        .into_iter()
        .filter(|(path, _)| path.starts_with("tools"))
        .map(|(_, text)| text)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The macros every bulk registration goes through.
const REGISTRATION_MACROS: &[&str] = &["real_tool!(", "id_tool!(", "custom_tool!("];

/// Route registrations that live inside a `macro_rules!` definition rather than being a
/// registration in their own right — one per macro above.
const REGISTRATIONS_INSIDE_MACRO_DEFINITIONS: usize = REGISTRATION_MACROS.len();

fn first_string_literal(line: &str) -> Option<&str> {
    let after_quote = line.find('"')? + 1;
    let rest = &line[after_quote..];
    let closing = rest.find('"')?;
    Some(&rest[..closing])
}

fn is_macro_invocation(line: &str) -> bool {
    REGISTRATION_MACROS
        .iter()
        .any(|macro_name| line.starts_with(macro_name))
}

/// The first string literal at or after `start`, searching at most a few lines.
///
/// The bound matters: without it a registration whose name went missing would silently adopt
/// the next literal anywhere below it, which is how a text parser turns a real defect into a
/// plausible wrong answer. Nothing in this file puts more than three lines between a
/// registration and its name.
fn literal_at_or_after(lines: &[&str], start: usize) -> Option<String> {
    const LOOKAHEAD: usize = 3;

    lines
        .iter()
        .skip(start)
        .take(LOOKAHEAD + 1)
        .find_map(|line| first_string_literal(line))
        .map(String::from)
}

/// Tools registered through one of the registration macros, in registration order.
///
/// The name is taken from the invocation line *or the lines just below it*. Requiring it on
/// the invocation line looks simpler and is a trap: `rustfmt` splits
/// `real_tool!("name", "desc", path);` across four lines, and it does so for 82 of the 86
/// invocations in this file. A same-line parser therefore loses 82 names the moment the
/// pending repo-wide format sweep lands — every check here fails at once, for no defect.
fn macro_registered_names_in(source: &str) -> Vec<String> {
    let lines: Vec<&str> = source.lines().map(str::trim).collect();

    lines
        .iter()
        .enumerate()
        .filter(|(_, line)| is_macro_invocation(line))
        .filter_map(|(index, _)| literal_at_or_after(&lines, index))
        .collect()
}

fn macro_registered_names() -> Vec<String> {
    macro_registered_names_in(&source())
}

fn macro_invocation_line_count() -> usize {
    source()
        .lines()
        .map(str::trim)
        .filter(|line| is_macro_invocation(line))
        .count()
}

/// The name each hand-rolled block *guards* on, paired with the name it actually *registers*.
///
/// These are two independent spellings of the same tool — `if !disabled.contains(&"ping")`
/// and `simple_tool("ping", …)` — and only the second one reaches an agent. Reading just the
/// guard, as this module first did, means a block whose two spellings disagree passes every
/// check while the router serves a name the catalog has never heard of.
///
/// Inside the macro definitions the same guard reads `$name`, so it does not match here.
/// The literal opening a hand-rolled registration's disable guard.
const GUARD: &str = "if !disabled.contains(&\"";

/// The name a hand-rolled block registers, read from the `Tool` beneath its guard at `start`.
///
/// Bounded to the guard's own block — guard, an optional `let ctx = …`,
/// `router.add_route(ToolRoute::new_dyn(`, then the name. Searching further would let a guard
/// that wraps no registration pair up with the *next* block's tool, reporting a mismatch
/// against a block that is perfectly correct while the recognition count stays balanced.
fn registered_name_below(lines: &[&str], start: usize) -> Option<String> {
    const BLOCK: usize = 4;
    const REGISTRARS: &[&str] = &["simple_tool(", "Tool::new("];

    lines
        .iter()
        .enumerate()
        .skip(start)
        .take(BLOCK + 1)
        .find(|(_, below)| REGISTRARS.iter().any(|start| below.starts_with(start)))
        .and_then(|(at, _)| literal_at_or_after(lines, at))
}

fn hand_rolled_guard_and_registered_names_in(source: &str) -> Vec<(String, Option<String>)> {
    let lines: Vec<&str> = source.lines().map(str::trim).collect();

    lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.starts_with(GUARD))
        .filter_map(|(index, line)| {
            let guard = String::from(first_string_literal(line)?);
            Some((guard, registered_name_below(&lines, index)))
        })
        .collect()
}

/// Every routed name, in the order `build_tool_router` registers them, including repeats.
///
/// One pass over the source rather than "all macro registrations, then all hand-rolled ones":
/// the router interleaves the two forms, so concatenating them produces a plausible list in
/// the wrong order. Nothing asserts on position today — `no_tool_is_routed_twice` reports
/// which names repeat, not which registration won — but a list that claims an order it does
/// not have is a trap for whatever asks next.
fn routed_names_in_order_of(source: &str) -> Vec<String> {
    let lines: Vec<&str> = source.lines().map(str::trim).collect();

    lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| {
            if is_macro_invocation(line) {
                literal_at_or_after(&lines, index)
            } else if line.starts_with(GUARD) {
                registered_name_below(&lines, index)
            } else {
                None
            }
        })
        .collect()
}

/// Tools registered by hand rather than through a macro, named as the router names them.
///
/// A guard whose registration could not be read is dropped here rather than guessed at, which
/// makes `router_registrations_are_all_recognised` fall out of balance and say so.
fn hand_rolled_names() -> Vec<String> {
    hand_rolled_guard_and_registered_names_in(&source())
        .into_iter()
        .filter_map(|(_, registered)| registered)
        .collect()
}

/// `routed_names` collapses these into a set, which is what the catalog comparisons need but
/// is also exactly what hides a name registered twice.
fn routed_names_in_order() -> Vec<String> {
    routed_names_in_order_of(&source())
}

fn routed_names() -> BTreeSet<String> {
    routed_names_in_order().into_iter().collect()
}

fn catalogued_names() -> BTreeSet<String> {
    tool_catalog()
        .into_iter()
        .map(|(name, _, _)| String::from(name))
        .collect()
}

/// Guards every other test in this module against parsing nothing and passing anyway.
///
/// A registration written in a style the parser does not recognise still adds a route, so
/// pinning those two counts against each other turns an unrecognised style into a loud
/// failure rather than a silently uncounted tool.
#[test]
fn router_registrations_are_all_recognised() {
    let registrations = source().matches("add_route(").count();
    let hand_rolled = hand_rolled_names().len();

    assert_eq!(
        registrations,
        REGISTRATIONS_INSIDE_MACRO_DEFINITIONS + hand_rolled,
        "found {registrations} route registrations but recognised {hand_rolled} hand-rolled \
         ones plus {REGISTRATIONS_INSIDE_MACRO_DEFINITIONS} inside macro definitions. A tool \
         was registered in a style this test cannot see — teach it the new style rather than \
         deleting the assertion, or the catalog checks below start passing for tools they \
         never examined.",
    );

    assert_eq!(
        macro_registered_names().len(),
        macro_invocation_line_count(),
        "a registration macro was invoked without a tool name in the three lines below it, so \
         its name could not be extracted",
    );
}

/// The other half of the recognition guard: every *textual* use of a registration macro has
/// to be one this parser counted.
///
/// `is_macro_invocation` asks whether the trimmed line *starts with* the macro name, so
/// anything sharing that line — `#[cfg(feature = "x")] real_tool!("secret", …)` — is invisible
/// and its tool would be routed without ever being compared against the catalog. Counting
/// occurrences instead of trusting the line shape turns that into a failure.
#[test]
fn every_macro_invocation_is_recognised() {
    let occurrences: usize = REGISTRATION_MACROS
        .iter()
        .map(|macro_name| source().matches(macro_name).count())
        .sum();

    assert_eq!(
        occurrences,
        macro_invocation_line_count(),
        "found {occurrences} uses of a registration macro but only \
         {} of them begin a line. One is written in a shape this parser skips — most likely \
         an attribute or another statement sharing the line — so its tool is routed without \
         ever being checked against the catalog.",
        macro_invocation_line_count(),
    );
}

/// A hand-rolled tool spells its name twice: once in the disable guard and once in the `Tool`
/// handed to `add_route`. Only the second reaches an agent, and nothing makes them agree.
///
/// This is the gap that made the rest of this module honest-looking rather than honest: the
/// checks below all read the guard, so renaming only the registered tool left every one of
/// them green while `help_find_tool` advertised a name the router no longer served.
#[test]
fn hand_rolled_guards_match_the_names_they_register() {
    let pairs = hand_rolled_guard_and_registered_names_in(&source());

    let unreadable: Vec<&String> = pairs
        .iter()
        .filter(|(_, registered)| registered.is_none())
        .map(|(guard, _)| guard)
        .collect();

    assert!(
        unreadable.is_empty(),
        "no `simple_tool(\"…\")` or `Tool::new(\"…\")` found beneath these disable guards: \
         {unreadable:?}. Either the guard wraps no registration, or the registration is \
         written in a shape this parser cannot read — in which case its tool is routed \
         without ever being compared against the catalog.",
    );

    let disagreements: Vec<(&String, &String)> = pairs
        .iter()
        .filter_map(|(guard, registered)| Some((guard, registered.as_ref()?)))
        .filter(|(guard, registered)| guard != registered)
        .collect();

    assert!(
        disagreements.is_empty(),
        "these hand-rolled tools guard on one name and register another (guard, registered): \
         {disagreements:?}. Agents call the registered name; the disable list and this test \
         read the guard. Make them the same literal.",
    );
}

/// A hand-rolled block with only one route in it, so the fixtures below stay readable.
fn hand_rolled_block(guard: &str, registered: &str) -> String {
    format!(
        "if !disabled.contains(&\"{guard}\".to_string()) {{\n    \
         router.add_route(ToolRoute::new_dyn(\n        \
         simple_tool(\"{registered}\", \"desc\"),\n    ));\n}}\n"
    )
}

/// Proves the guard/registration comparison actually bites. Without it the assertion above
/// would pass just as happily against a parser that compared a name with itself.
#[test]
fn a_guard_that_disagrees_with_its_registration_is_caught() {
    let agreeing = hand_rolled_block("ping", "ping");
    let disagreeing = hand_rolled_block("ping", "pong");

    assert_eq!(
        hand_rolled_guard_and_registered_names_in(&agreeing),
        vec![(String::from("ping"), Some(String::from("ping")))],
    );
    assert_eq!(
        hand_rolled_guard_and_registered_names_in(&disagreeing),
        vec![(String::from("ping"), Some(String::from("pong")))],
        "the parser must report the registered name, not the guard name twice",
    );
}

/// A guard that wraps no registration must come back empty-handed rather than adopting the
/// next block's tool.
///
/// Searching the whole remaining file for a `Tool` looks harmless and is not: a stray guard
/// then pairs with a registration far below it, and the mismatch is reported against a block
/// that is perfectly correct. It also lets the recognition count stay balanced — one
/// unreadable registration cancelling one stray guard — which is precisely the arithmetic
/// that check exists to prevent.
#[test]
fn a_guard_with_no_registration_beneath_it_pairs_with_nothing() {
    let stray = format!(
        "if !disabled.contains(&\"stray\".to_string()) {{\n    tidy_up();\n}}\n\n{}",
        hand_rolled_block("ping", "ping"),
    );

    assert_eq!(
        hand_rolled_guard_and_registered_names_in(&stray),
        vec![
            (String::from("stray"), None),
            (String::from("ping"), Some(String::from("ping"))),
        ],
    );
}

/// The two registration forms are interleaved in `build_tool_router`, so the ordered list has
/// to be read in one pass rather than assembled form by form.
#[test]
fn routed_names_follow_the_order_the_router_registers_them() {
    let source = format!(
        "real_tool!(\"first\", \"desc\", path);\n{}real_tool!(\"third\", \"desc\", path);\n",
        hand_rolled_block("second", "second"),
    );

    assert_eq!(
        routed_names_in_order_of(&source),
        vec!["first", "second", "third"],
        "a macro registration between two hand-rolled ones must keep its place",
    );
}

/// Proves the name extraction survives `rustfmt`.
///
/// The second fixture is the exact shape the formatter produces, and it is not hypothetical:
/// running `rustfmt` over this file today reflows 82 of its 86 invocations into it. Before
/// this test existed the parser read only the invocation line and would have found nothing
/// there.
#[test]
fn a_registration_split_across_lines_is_still_read() {
    let same_line = "real_tool!(\"game_status\", \"desc\", tools_impl::info::game_status);\n";
    let reflowed = "real_tool!(\n    \"game_status\",\n    \"desc\",\n    \
                    tools_impl::info::game_status\n);\n";

    assert_eq!(macro_registered_names_in(same_line), vec!["game_status"]);
    assert_eq!(
        macro_registered_names_in(reflowed),
        vec!["game_status"],
        "rustfmt splits long registrations across lines; a same-line parser loses the name",
    );
}

/// `ToolRouter::add_route` stores routes with `HashMap::insert` (rmcp 1.7,
/// `handler/server/router/tool.rs`), so registering a name twice does not fail — the second
/// registration silently replaces the first handler, and the tool starts answering with
/// another tool's implementation.
///
/// Nothing else here can see that. The set comparisons below dedupe, and the recognition
/// count rises consistently because both the invocation count and the extracted-name count go
/// up together.
#[test]
fn no_tool_is_routed_twice() {
    let mut seen = BTreeSet::new();
    let duplicates: Vec<String> = routed_names_in_order()
        .into_iter()
        .filter(|name| !seen.insert(name.clone()))
        .collect();

    assert!(
        duplicates.is_empty(),
        "these tools are registered more than once: {duplicates:?}. The router keeps the last \
         registration, so the earlier handler is unreachable and the tool answers as whatever \
         was registered after it.",
    );
}

/// `help_find_tool` searches only the catalog, so a routed tool missing from it is callable
/// but undiscoverable. Until now this was prevented only by a ⚠️ in a comment.
#[test]
fn every_routed_tool_is_in_the_catalog() {
    let catalogued = catalogued_names();
    let missing: Vec<String> = routed_names()
        .into_iter()
        .filter(|name| !catalogued.contains(name))
        .collect();

    assert!(
        missing.is_empty(),
        "registered in build_tool_router() but absent from tool_catalog():\n\n  {missing:?}\n\n\
         help_find_tool searches only the catalog, so an agent can never discover these. Add a \
         (name, description, category) entry — see the checklist above tool_catalog().",
    );
}

/// The reverse direction, which is worse: a catalogued tool with no route is advertised to
/// agents and then fails when called.
#[test]
fn every_catalogued_tool_has_a_route() {
    let routed = routed_names();
    let missing: Vec<String> = catalogued_names()
        .into_iter()
        .filter(|name| !routed.contains(name))
        .collect();

    assert!(
        missing.is_empty(),
        "listed in tool_catalog() but never registered in build_tool_router():\n\n  \
         {missing:?}\n\n\
         Agents will find these via help_find_tool and get an unknown-tool error on call.",
    );
}

/// Given the end-to-end client's list of tools and its typed methods
/// When each is compared with the tools the router registers
/// Then the three name the same tools. Parameters and their types are compared by
///      `catalog_matches_the_live_server`, which needs a running server.
#[test]
fn the_end_to_end_client_covers_every_routed_tool() {
    let client = include_str!("../../../crates/mcp-e2e/src/tools.rs");
    let names_after = |text: &str, opening: &str| -> BTreeSet<String> {
        text.split(opening)
            .skip(1)
            .filter_map(|entry| entry.split('"').nth(1))
            .map(String::from)
            .collect()
    };
    let listed = client
        .split_once("pub const CATALOG")
        .and_then(|(_, rest)| rest.split_once("\n];"))
        .map(|(entries, _)| names_after(entries, "\n    ("))
        .expect("the client's CATALOG");

    assert_eq!(
        listed,
        routed_names(),
        "CATALOG in crates/mcp-e2e/src/tools.rs"
    );
    assert_eq!(
        names_after(client, "self.call("),
        routed_names(),
        "the typed methods in crates/mcp-e2e/src/tools.rs"
    );
}

/// Given all catalog entries, when grouped by name, then each tool appears once.
#[test]
fn the_catalog_has_no_duplicate_entries() {
    let catalog = tool_catalog();
    let unique: BTreeSet<&str> = catalog.iter().map(|(name, _, _)| *name).collect();

    assert_eq!(
        catalog.len(),
        unique.len(),
        "tool_catalog() lists {} entries but only {} distinct names; a duplicate makes \
         help_find_tool report the same tool twice",
        catalog.len(),
        unique.len(),
    );
}
