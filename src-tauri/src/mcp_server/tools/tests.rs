use super::*;
use std::collections::{BTreeMap, BTreeSet};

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

    let registration = include_str!("info.rs")
        .split_once("// info_game_state")
        .unwrap()
        .1
        .split_once("tools_impl::info::info_game_state")
        .unwrap()
        .0;
    assert!(registration.contains("hidden in competition mode"));
    let router = build_tool_router(&config(), &[]);
    let description = router
        .get("info_game_state")
        .unwrap()
        .description
        .as_deref()
        .unwrap();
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

/// Given an inline match with a stray result, when checked, then its bad arm is reported.
#[test]
fn an_inline_error_cannot_bypass_the_builder() {
    let source = "match input { Ok(v) => v, Err(e) => Ok(other(e)) }";
    assert_eq!(invalid_error_arms(source), ["Ok(other(e))"]);
}

/// Given a guarded refusal, when it builds its own result, then the guard cannot hide the error.
#[test]
fn a_guarded_error_cannot_bypass_the_builder() {
    let source = "match input { Err(e) if ready => Ok(other(e)), _ => Ok(value) }";
    assert_eq!(invalid_error_arms(source), ["Ok(other(e))"]);
}

/// Given a macro with an error arm, when it returns a structured refusal, then the check accepts it.
#[test]
fn a_parameter_macro_can_return_a_structured_refusal() {
    let source = "macro_rules! read { () => { match input { Err(e) => return Ok(e) } } }";
    assert!(invalid_error_arms(source).is_empty());
}

/// Given a macro with a line break before the arrow, when it bypasses the builder,
/// then its error arm is still reported.
#[test]
fn a_split_error_arm_in_a_macro_cannot_bypass_the_builder() {
    let source = "macro_rules! read { () => { match input { Err(e)
        => Ok(other(e)) } } }";
    assert_eq!(invalid_error_arms(source), ["Ok(other(e))"]);
}

// Rust's syntax visitor treats the inside of parameter! as opaque. Walking token
// groups also covers the macro definition and keeps nested commas inside their calls.
fn invalid_error_arms(source: &str) -> Vec<String> {
    use proc_macro2::{TokenStream, TokenTree};

    fn inspect(stream: TokenStream, offenders: &mut Vec<String>) {
        let tokens: Vec<_> = stream.into_iter().collect();
        for (index, token) in tokens.iter().enumerate() {
            if let TokenTree::Group(group) = token {
                inspect(group.stream(), offenders);
            }
            if !matches!(token, TokenTree::Ident(name) if name == "Err") {
                continue;
            }
            let [TokenTree::Group(_), rest @ ..] = &tokens[index + 1..] else {
                continue;
            };
            let arm: String = rest
                .iter()
                .take_while(|token| !matches!(token, TokenTree::Punct(p) if p.as_char() == ','))
                .map(ToString::to_string)
                .collect::<String>()
                .split_whitespace()
                .collect();
            let Some((_, result)) = arm.split_once("=>") else {
                continue;
            };
            if !(result.starts_with("Ok(err_result(")
                || result == "returnOk(e)"
                || result.contains("Failure::"))
            {
                offenders.push(result.to_owned());
            }
        }
    }

    let mut offenders = Vec::new();
    inspect(source.parse().expect("valid Rust tokens"), &mut offenders);
    offenders
}

/// Given all router files, when a handler refuses a call, then its error keeps the structured key.
#[test]
fn every_error_arm_routes_through_the_one_builder() {
    let mut offenders = Vec::new();
    for (path, source) in server_sources() {
        if path.starts_with("tools") {
            for result in invalid_error_arms(&source) {
                offenders.push(format!("{}: {result}", path.display()));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "error arms outside the builder: {offenders:?}"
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

fn config() -> McpConfig {
    crate::mcp_server::config::parse_mcp_config_from_iter([
        "--mcp-port",
        "4321",
        "--dev-full-state",
    ])
    .unwrap()
    .unwrap()
}

fn routed_names() -> BTreeSet<String> {
    build_tool_router(&config(), &[])
        .list_all()
        .into_iter()
        .map(|tool| tool.name.into_owned())
        .collect()
}

// rmcp sorts list_all and replaces duplicates. Inspect the routes before either operation.
fn routed_names_in_order() -> Vec<String> {
    registrations(&config())
        .into_iter()
        .map(|route| route.attr.name.into_owned())
        .collect()
}

// A router cannot report a forgotten file or a registration function nobody called.
#[derive(Default)]
struct Declarations {
    names: Vec<String>,
    insertions: usize,
}

impl<'ast> syn::visit::Visit<'ast> for Declarations {
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if call.method == "add_route" {
            self.insertions += 1;
        }
        if matches!(call.method.to_string().as_str(), "simple" | "id" | "custom") {
            if let Some(syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(name),
                ..
            })) = call.args.first()
            {
                self.names.push(name.value());
            } else {
                panic!("a registration must start with its literal tool name");
            }
        }
        syn::visit::visit_expr_method_call(self, call);
    }
}

fn declarations(source: &str) -> Declarations {
    use syn::visit::Visit;
    let mut found = Declarations::default();
    found.visit_file(&syn::parse_file(source).expect("valid Rust"));
    found
}

/// Given the unfiltered router, when listed, then every registration is visible.
#[test]
fn router_registrations_are_all_recognised() {
    let listed = routed_names();
    assert!(!listed.is_empty());
    assert_eq!(
        listed,
        routed_names_in_order().into_iter().collect::<BTreeSet<_>>()
    );
}

/// Given the files under tools, when an area is added, then the module tree includes its file.
#[test]
fn every_tool_source_is_part_of_the_module_tree() {
    let mut modules = BTreeSet::new();
    for item in syn::parse_file(include_str!("mod.rs")).unwrap().items {
        if let syn::Item::Mod(module) = item {
            modules.insert(module.ident.to_string());
        }
    }
    assert!(modules.contains("registrar"));
    for (path, _) in server_sources() {
        if path.parent() == Some(std::path::Path::new("tools")) {
            let name = path.file_stem().unwrap().to_str().unwrap();
            assert!(
                name == "mod" || modules.contains(name),
                "unlinked {}",
                path.display()
            );
        }
    }
}

/// Given every file on disk, when the router is built, then every declaration runs once
/// and all insertions go through the same loop.
#[test]
fn every_declared_registration_reaches_the_router() {
    let mut declared = Vec::new();
    let mut insertions = 0;
    for (path, text) in server_sources() {
        if path.starts_with("tools") {
            let found = declarations(&text);
            declared.extend(found.names);
            insertions += found.insertions;
        }
    }
    assert_eq!(insertions, 1);
    assert!(!declared.is_empty());
    declared.sort_unstable();
    let mut registered = routed_names_in_order();
    registered.sort_unstable();
    assert_eq!(declared, registered);
}

/// Given a call split across lines and another sharing a line, when read, then neither is skipped.
#[test]
fn a_registration_split_across_lines_is_still_read() {
    let found = declarations(
        r#"fn register() {
        routes.simple(
            "first", "description", handler,
        ); routes.custom("second", "description", schema, handler);
    }"#,
    );
    assert_eq!(found.names, ["first", "second"]);
}

/// Given each registered name, when disabled alone, then only that route disappears.
#[test]
fn disabling_each_tool_removes_only_that_tool() {
    let config = config();
    let all = build_tool_router(&config, &[]).list_all();
    assert!(!all.is_empty());
    for tool in &all {
        let filtered = build_tool_router(&config, &[tool.name.to_string()]);
        assert!(!filtered.has_route(tool.name.as_ref()), "{}", tool.name);
        let mut expected = all.clone();
        expected.retain(|other| other.name != tool.name);
        assert_eq!(filtered.list_all(), expected, "{}", tool.name);
    }
}

/// Given a competition and an extra disabled tool, when listed, then both restrictions apply.
#[test]
fn competition_and_explicit_restrictions_hide_all_named_tools() {
    let config = crate::mcp_server::config::parse_mcp_config_from_iter([
        "--mcp-port",
        "4321",
        "--mcp-mode",
        "competition",
        "--mcp-auto-start",
        "world.json",
        "--mcp-disable-tools",
        "ping",
    ])
    .unwrap()
    .unwrap();
    let router = build_tool_router(&config, &config.hidden_tools());

    assert!(router.has_route("info_fixtures"));
    for hidden in [
        "game_new",
        "info_match_report",
        "dev_full_game_state",
        "ping",
    ] {
        assert!(!router.has_route(hidden), "{hidden}");
    }
}

/// Given two distinct names, when ping is disabled, then the categories route remains callable.
#[test]
fn disabling_ping_keeps_the_categories_route() {
    let router = build_tool_router(&config(), &["ping".into()]);
    assert!(router.has_route("help_list_categories"));
    assert!(!router.has_route("ping"));
}

/// Given a name without a route, when disabled, then it cannot hide another tool.
#[test]
fn disabling_an_unknown_name_keeps_all_routes() {
    let config = config();
    let all = build_tool_router(&config, &[]).list_all();
    assert!(!all.is_empty());
    assert_eq!(
        build_tool_router(&config, &["unknown".into()]).list_all(),
        all
    );
}

/// Given interleaved areas and handler types, when registered, then they keep their positions.
#[test]
fn routed_names_follow_the_order_the_router_registers_them() {
    let names = routed_names_in_order();
    assert_eq!(names.first().unwrap(), "ping");
    assert!(names
        .windows(3)
        .any(|group| group == ["game_save", "time_advance", "squad_auto_set_pieces"]));
    assert!(names
        .windows(3)
        .any(|group| group == ["game_new", "game_export_world", "info_game_state"]));
    assert_eq!(names.last().unwrap(), "match_press_conference");
}

fn catalogued_names() -> BTreeSet<String> {
    tool_catalog()
        .into_iter()
        .map(|(name, _, _)| String::from(name))
        .collect()
}

/// Given all registrations, when counted before insertion, then none can replace another handler.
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

/// Given the router, when a tool is listed, then help can find it.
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
         (name, description, category) entry. See the checklist above tool_catalog().",
    );
}

/// Given the catalog, when help offers a tool, then it can be called.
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
