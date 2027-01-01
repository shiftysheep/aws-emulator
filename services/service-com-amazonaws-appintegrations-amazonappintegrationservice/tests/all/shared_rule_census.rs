// SPDX-License-Identifier: CC0-1.0

//! The census `src/state.rs` prints at its front page held to the module it indexes:
//! every helper that file declares as the single home of something two or more handlers
//! apply is a member of a family the census names, and the census names no family the
//! module does not hold.
//!
//! The RULE: a module whose header enumerates the helpers its handlers share states that
//! list over the whole module, so every kind of shared helper it holds appears in the
//! list — a census is read as EXHAUSTIVE, and a maintainer who trusts one that omits the
//! shared VALIDATION rules looks for "where does this crate keep the rule both write paths
//! apply" outside the file that holds it, or writes a second copy of it in an operation
//! file, which is the drift the census exists to prevent.
//!
//! Both halves are read off the source this suite was compiled from, and the shared
//! helpers are DISCOVERED rather than listed here: one is a declaration whose own doc
//! states it as the single home of a rule several handlers share ([`SHARED_RULE_MARKERS`]),
//! so a rule added to `src/state.rs` tomorrow under the same wording has to be in a family
//! the census names, and a family whose last member leaves has to leave the census with it.
//!
//! The rows span what the rule generalises over: a free function and a trait, a private
//! helper and a `pub` one, an inherent method of the state struct and an item beside it,
//! and families with one member as well as with several.
//!
//! The suite reads source text only: it drives no request, so it owns no harness. What the
//! indexed rules DO is driven over the wire by `tests/all/application_auth_config.rs` (the
//! authentication rules both application write paths apply),
//! `tests/all/data_integration_associations.rs` and `tests/all/schedule_start_dates.rs`
//! (the execution and schedule configuration rules), `tests/all/name_already_in_use.rs` and
//! `tests/all/name_uniqueness_predicate.rs` (the uniqueness predicates),
//! `tests/all/client_token_index.rs` (both halves of the `ClientToken` indexes) and
//! `tests/all/update_clock.rs` (the comparison an update tells a changed member with).

use std::collections::BTreeSet;

/// The source of this service's store: the census at its top, and every shared helper the
/// census indexes.
const STATE_SOURCE: &str = include_str!("../../src/state.rs");

/// How `src/state.rs` declares a helper to be the single home of a rule its handlers
/// share. A doc carrying one of these states the property the census enumerates — "ONE
/// rule, shared by the create and the update …", "The ONE place this service decides …",
/// "The ONE implementation of the bound …", "written once for every handler instead of
/// once per operation file".
const SHARED_RULE_MARKERS: &[&str] = &[
    "ONE rule",
    "The ONE place",
    "The ONE implementation",
    "written once for every handler",
];

/// One family of shared helper the census names: what the failure calls it, the text the
/// census has to carry for it, and which declarations belong to it.
struct Family {
    /// Named in every assertion, so a failure says which family drifted.
    name: &'static str,
    /// What the module header has to say for this family to be in the census.
    census_phrase: &'static str,
    /// Whether a declared helper of this module is a member of the family.
    holds: fn(&str) -> bool,
}

/// The families of shared helper `src/state.rs` holds. A declaration no row here
/// classifies fails the census test by name, which is the signal to add its family both
/// here and to the header.
const FAMILIES: &[Family] = &[
    Family {
        name: "the request-validation rules",
        census_phrase: "request-validation rules",
        holds: |declaration| declaration.ends_with("_problem"),
    },
    Family {
        name: "the uniqueness predicates",
        census_phrase: "uniqueness predicates",
        holds: |declaration| declaration.ends_with("_taken"),
    },
    Family {
        name: "the ClientToken index halves",
        census_phrase: "`ClientToken` index",
        holds: |declaration| declaration.contains("minted_resource"),
    },
    Family {
        name: "the member-by-member value comparison",
        census_phrase: "`SameValue` comparison",
        holds: |declaration| declaration == "SameValue",
    },
];

/// The module header of `source`: its leading `//!` block, markers taken off and lines
/// joined, so a census that wraps over many lines is read as the one statement it is.
fn module_header(source: &str) -> String {
    let mut header: Vec<&str> = Vec::new();
    for line in source.lines() {
        let trimmed = line.trim_start();
        if let Some(body) = trimmed.strip_prefix("//!") {
            header.push(body.strip_prefix(' ').unwrap_or(body));
            continue;
        }
        // The license header and the blank lines around it sit above the module doc; the
        // first documented or undocumented item ends it.
        if trimmed.is_empty() || (trimmed.starts_with("//") && !trimmed.starts_with("///")) {
            continue;
        }
        break;
    }
    header.join(" ")
}

/// The name a declaration line declares — `fn`, `trait` or neither — with its visibility
/// taken off: `pub fn auth_config_problem(` is `auth_config_problem`, `pub trait SameValue
/// {` is `SameValue`.
fn declared_name(line: &str) -> Option<&str> {
    let mut rest = line.trim_start();
    for visibility in ["pub(crate) ", "pub(super) ", "pub "] {
        if let Some(stripped) = rest.strip_prefix(visibility) {
            rest = stripped;
            break;
        }
    }
    let rest = ["fn ", "trait "]
        .iter()
        .find_map(|keyword| rest.strip_prefix(keyword))?;
    let end = rest
        .find(|character: char| !character.is_alphanumeric() && character != '_')
        .unwrap_or(rest.len());
    if end == 0 {
        None
    } else {
        Some(&rest[..end])
    }
}

/// Every declaration of `source` whose OWN doc comment states it as the single home of a
/// rule several handlers share. A doc that merely points at another helper's oneness
/// belongs to that other helper, so only the markers above count, and an attribute between
/// a doc and its declaration does not break the pair.
fn shared_rule_declarations(source: &str) -> BTreeSet<String> {
    let mut declarations = BTreeSet::new();
    let mut doc = String::new();
    for line in source.lines() {
        let trimmed = line.trim_start();
        if let Some(body) = trimmed.strip_prefix("///") {
            doc.push_str(body);
            doc.push(' ');
            continue;
        }
        if trimmed.starts_with("#[") {
            continue;
        }
        if let Some(name) = declared_name(trimmed) {
            if SHARED_RULE_MARKERS.iter().any(|marker| doc.contains(marker)) {
                declarations.insert(name.to_string());
            }
        }
        doc.clear();
    }
    declarations
}

/// The family `declaration` belongs to, or `None` when no family of this suite holds it.
fn family_of(declaration: &str) -> Option<&'static Family> {
    FAMILIES.iter().find(|family| (family.holds)(declaration))
}

/// The census names every family of shared helper the module holds: each declaration that
/// states itself as the one home of a shared rule belongs to a family, and the family's
/// text is in the header.
#[test]
fn the_state_modules_census_names_every_family_of_shared_rule_it_holds() {
    let census = module_header(STATE_SOURCE);
    let declarations = shared_rule_declarations(STATE_SOURCE);
    assert!(
        declarations.len() > 1,
        "case \"src/state.rs\": expected the module to declare helpers as the one home of a \
         shared rule, got {declarations:?}"
    );

    for declaration in &declarations {
        let case = format!("the shared rule {declaration}");
        let family = family_of(declaration);
        assert!(
            family.is_some(),
            "case {case:?}: expected a family of this suite's table to classify it, got none — \
             name its family in the census and add it to FAMILIES"
        );
        let family = family.expect("a classified declaration has a family");
        assert!(
            census.contains(family.census_phrase),
            "case {case:?}: expected the census to name {} by carrying {:?}, got {census:?}",
            family.name,
            family.census_phrase
        );
    }
}

/// And names no family the module does not hold: a census entry whose last member left is
/// as misleading as a member the census never named.
#[test]
fn the_state_modules_census_names_no_family_it_does_not_hold() {
    let census = module_header(STATE_SOURCE);
    let declarations = shared_rule_declarations(STATE_SOURCE);

    for family in FAMILIES {
        let case = format!("the census entry for {}", family.name);
        let members: Vec<&String> = declarations
            .iter()
            .filter(|declaration| (family.holds)(declaration))
            .collect();
        if census.contains(family.census_phrase) {
            assert!(
                !members.is_empty(),
                "case {case:?}: expected the module to hold a helper of that family, got none"
            );
            continue;
        }
        assert!(
            members.is_empty(),
            "case {case:?}: expected the census to carry {:?}, got {members:?} held and unnamed",
            family.census_phrase
        );
    }
}

/// The reading itself, over fabricated sources that each differ from an agreeing one in
/// ONE way — so the readings above are assertions and not artefacts of checks that pass
/// everything.
#[test]
fn the_reading_tells_a_shared_rule_declaration_from_its_neighbours() {
    let fabricated = concat!(
        "// SPDX-License-Identifier: CC0-1.0\n",
        "\n",
        "//! The census of the module below,\n",
        "//! stated over two lines.\n",
        "\n",
        "/// ONE rule, shared by two write paths.\n",
        "pub fn shared_problem(config: &Config) -> Option<String> {\n",
        "}\n",
        "/// The sentence the breach is worded with. The PREDICATE is shared: `taken` is the\n",
        "/// one place that says which names collide.\n",
        "pub fn already_exists(name: &str) -> String {\n",
        "}\n",
        "/// The ONE place this service decides what collides.\n",
        "    pub fn pair_taken(&self, name: &str) -> bool {\n",
        "}\n",
        "/// written once for every handler instead of once per operation file.\n",
        "#[derive(Debug)]\n",
        "pub trait SameValue {\n",
        "}\n",
        "fn undocumented_helper(value: &str) -> bool {\n",
        "}\n",
    );

    assert_eq!(
        module_header(fabricated),
        "The census of the module below, stated over two lines.",
        "case \"a census printed above a module\": expected both lines joined, got {:?}",
        module_header(fabricated)
    );

    let discovered = shared_rule_declarations(fabricated);
    let expected: BTreeSet<String> = ["shared_problem", "pair_taken", "SameValue"]
        .iter()
        .map(|name| (*name).to_string())
        .collect();
    assert_eq!(
        discovered, expected,
        "case \"a module of documented and undocumented helpers\": expected the declarations \
         stating themselves as a shared rule's one home ({expected:?}), got {discovered:?}"
    );

    // A census that omits one family is told from one that names every family, which is
    // what the tests above rest on.
    for (case, census, expects) in [
        (
            "a census naming every family",
            "ARN construction, the request-validation rules, the uniqueness predicates, the \
             `ClientToken` index halves and the `SameValue` comparison",
            true,
        ),
        (
            "a census of the spellings only",
            "ARN construction, identifier resolution, the not-found wording and the list page \
             size and cursor codec",
            false,
        ),
    ] {
        let named = FAMILIES
            .iter()
            .all(|family| census.contains(family.census_phrase));
        assert_eq!(
            named, expects,
            "case {case:?}: expected every family named to read as {expects}, got {named}"
        );
    }

    // A declaration's name is read off its line, whatever visibility it carries.
    for (line, expected) in [
        (
            "pub fn auth_config_problem(config: &AuthConfig) -> Option<String> {",
            Some("auth_config_problem"),
        ),
        ("fn remember_minted_resource(", Some("remember_minted_resource")),
        (
            "pub(crate) fn minted_resource_replay<'a, R>(",
            Some("minted_resource_replay"),
        ),
        (
            "    pub fn data_integration_name_taken(&self, name: &str) -> bool {",
            Some("data_integration_name_taken"),
        ),
        ("pub trait SameValue {", Some("SameValue")),
        ("pub const ARN_NAMESPACE: &str = \"app-integrations\";", None),
        ("pub struct ApplicationRecord {", None),
    ] {
        let reported = declared_name(line);
        assert_eq!(
            reported, expected,
            "case {line:?}: expected the declaration {expected:?}, got {reported:?}"
        );
    }
}
