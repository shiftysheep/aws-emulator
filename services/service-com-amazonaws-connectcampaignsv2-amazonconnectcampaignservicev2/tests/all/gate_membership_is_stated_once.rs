// SPDX-License-Identifier: CC0-1.0

//! WHERE this crate says which writers of a campaign the shared configuration-state gate
//! judges — one home for that membership, read back out of the source this suite was
//! compiled from.
//!
//! The rule: whether the gate judges a writer of a campaign is a fact of that writer's OWN
//! model, so a handler states only its own operation's declaration, and the membership of
//! the gate is enumerated in ONE place — the gate itself — where every operation that
//! enumeration names is on the side the model puts it on and the writers it leaves alone
//! are all of them. A second statement of the membership, in a handler that characterises
//! the other writers or in an enumeration naming a subset of them, is how a reader concludes
//! that an operation whose own model declares no state error IS state-gated and routes it
//! through the gate — which would make it answer an error its model does not declare.
//!
//! [`membership_claims`] is the whole reading: handed a comment paragraph that mentions the
//! state error and the operation whose file it sits in, it answers every claim that
//! paragraph makes about operations OTHER than that one — a named operation, or a phrase
//! characterising the rest of them as a group. The model is the only authority here: which
//! operations exist, which of them write a campaign and which the gate judges are all read
//! out of `smithy-model/` (through the sibling census's [`model`] and
//! [`declares_the_state_error`]), so this suite restates no membership of its own.
//!
//! The rows span what the rule generalises over: every handler of the crate rather than the
//! writers of one resource, both comment markers these files are written with (the `//!`
//! headers and the `//` bodies), both sides of the gate, the gate's own enumeration, and a
//! table of fabricated paragraphs that each differ from an agreeing one in ONE way. The wire
//! side is driven too, through one writer from each of the two handlers whose statement of
//! the membership drifted.

use serde_json::{json, Value};

use super::common::{
    call, campaign_state, create_campaign_with, describe_campaign, drive_lifecycle, instant,
    router, two_channel_config,
};
use super::configuration_gate_membership_is_the_models::{declares_the_state_error, model};

/// The error whose declaration decides the membership, as the model names it.
const STATE_ERROR: &str = "InvalidCampaignStateException";

/// The lifecycle actions, by the `{id}`-relative routes the model binds them to: they move
/// a campaign's state rather than write its record, so they are not writers of it.
const LIFECYCLE: [&str; 4] = ["/start", "/stop", "/pause", "/resume"];

/// Phrases that characterise operations OTHER than the one whose file they sit in, without
/// naming one. A statement of the gate's membership need not name an operation to make a
/// claim about the rest of them — the drift this rule guards against read "unlike the other
/// campaign updates" — so the reading answers a group reference as well as a name.
const GROUP_REFERENCES: [&str; 6] = [
    "unlike the",
    "the other",
    "every other",
    "all other",
    "the only",
    "the sibling",
];

/// A file of this crate's source, read from disk rather than embedded, so a census over a
/// directory spans whatever that directory holds rather than a list compiled in here.
///
/// Reachable from the sibling suites: a case elsewhere that reads this crate's own source
/// reads it through this one reader rather than a second copy of it
/// (`instance_refusal_census_is_one_size.rs` is one).
pub(crate) fn crate_file(relative: &str) -> String {
    let path = format!("{}/{relative}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("expected to read {path}: {err}"))
}

/// Every handler of this crate, as the path the assertions name and that file's source.
/// Read off `src/ops/` itself: a handler added later is censused without being listed here.
///
/// Reachable from the sibling suites for the same reason [`crate_file`] is.
pub(crate) fn handler_sources() -> Vec<(String, String)> {
    let directory = format!("{}/src/ops", env!("CARGO_MANIFEST_DIR"));
    let mut handlers: Vec<(String, String)> = std::fs::read_dir(&directory)
        .unwrap_or_else(|err| panic!("expected to read {directory}: {err}"))
        .map(|entry| {
            entry
                .unwrap_or_else(|err| panic!("expected a readable entry of {directory}: {err}"))
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        // `mod.rs` declares the handlers; `types/` is a directory, which ends in no `.rs`.
        .filter(|name| name.ends_with(".rs") && name != "mod.rs")
        .map(|name| {
            let relative = format!("src/ops/{name}");
            let source = crate_file(&relative);
            (relative, source)
        })
        .collect();
    handlers.sort();
    handlers
}

/// The operation a handler file serves, as its own `@op` header names it.
///
/// Reachable from the sibling suites for the same reason [`crate_file`] is.
pub(crate) fn handled_operation(source: &str, path: &str) -> String {
    source
        .lines()
        .find_map(|line| line.trim_start().strip_prefix("//! @op "))
        .map(|name| name.trim().to_string())
        .unwrap_or_else(|| panic!("expected {path} to name the operation it serves in its header"))
}

/// Every operation the model declares, by the short name this crate's prose writes.
///
/// Reachable from the sibling suites for the same reason [`crate_file`] is.
pub(crate) fn operation_names(model: &Value) -> Vec<String> {
    model["shapes"]
        .as_object()
        .unwrap_or_else(|| panic!("the model declares shapes, got {}", model["shapes"]))
        .iter()
        .filter(|(_, shape)| shape["type"].as_str() == Some("operation"))
        .map(|(id, _)| {
            id.rsplit('#')
                .next()
                .unwrap_or_else(|| panic!("a shape id names a shape, got {id}"))
                .to_string()
        })
        .collect()
}

/// Every operation the model binds to a write of a campaign's own record: a POST or DELETE
/// under the `/v2/campaigns/{id}` label, less the lifecycle actions.
fn campaign_writers(model: &Value) -> Vec<String> {
    let mut writers: Vec<String> = model["shapes"]
        .as_object()
        .unwrap_or_else(|| panic!("the model declares shapes, got {}", model["shapes"]))
        .iter()
        .filter(|(_, shape)| shape["type"].as_str() == Some("operation"))
        .filter(|(_, shape)| {
            let http = &shape["traits"]["smithy.api#http"];
            matches!(http["method"].as_str(), Some("POST" | "DELETE"))
                && http["uri"].as_str().is_some_and(|uri| {
                    uri.strip_prefix("/v2/campaigns/{id}").is_some_and(|suffix| {
                        suffix.starts_with('/') && !LIFECYCLE.contains(&suffix)
                    })
                })
        })
        .map(|(id, _)| {
            id.rsplit('#')
                .next()
                .unwrap_or_else(|| panic!("a shape id names a shape, got {id}"))
                .to_string()
        })
        .collect();
    writers.sort();
    writers
}

/// The writers of a campaign the gate leaves alone: those whose own model declares no state
/// error. Read off the model, never listed.
fn writers_outside_the_gate(model: &Value) -> Vec<String> {
    campaign_writers(model)
        .into_iter()
        .filter(|operation| !declares_the_state_error(model, operation))
        .collect()
}

/// Whether `text` names `operation` as a name of its own — a name another operation's name
/// merely extends (`GetCampaignState` inside `GetCampaignStateBatch`) is not a mention of it.
///
/// Reachable from the sibling suites for the same reason [`crate_file`] is: a case elsewhere
/// that reads a name out of this crate's prose reads it through this one matcher.
pub(crate) fn names(text: &str, operation: &str) -> bool {
    let boundary = |character: Option<char>| {
        !character.is_some_and(|c| c.is_alphanumeric() || c == '_')
    };
    text.match_indices(operation).any(|(at, _)| {
        boundary(text[..at].chars().next_back())
            && boundary(text[at + operation.len()..].chars().next())
    })
}

/// A comment paragraph of a source file: a run of comment lines (`//`, `///` or `//!`) with
/// their marker taken off, joined, broken wherever an empty comment line or a line of code
/// ends it — the unit a statement of one fact is written in.
///
/// Reachable from the sibling suites for the same reason [`crate_file`] is.
pub(crate) fn comment_paragraphs(source: &str) -> Vec<String> {
    let mut paragraphs: Vec<String> = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    for line in source.lines() {
        let trimmed = line.trim_start();
        let body = trimmed
            .strip_prefix("//!")
            .or_else(|| trimmed.strip_prefix("///"))
            .or_else(|| trimmed.strip_prefix("//"));
        match body {
            Some(text) if !text.trim().is_empty() => current.push(text.trim()),
            _ => {
                if !current.is_empty() {
                    paragraphs.push(current.join(" "));
                    current.clear();
                }
            }
        }
    }
    if !current.is_empty() {
        paragraphs.push(current.join(" "));
    }
    paragraphs
}

/// Every claim `paragraph` makes about an operation other than `own`: the operations it
/// names, and the phrases it characterises the rest of them with. Empty when the paragraph
/// speaks only of the operation whose file it sits in.
fn membership_claims(paragraph: &str, own: &str, operations: &[String]) -> Vec<String> {
    let mut claims: Vec<String> = operations
        .iter()
        .filter(|operation| *operation != own && names(paragraph, operation))
        .map(|operation| format!("it names {operation}"))
        .collect();
    let lowered = paragraph.to_ascii_lowercase();
    claims.extend(
        GROUP_REFERENCES
            .iter()
            .filter(|phrase| lowered.contains(*phrase))
            .map(|phrase| format!("it speaks of {phrase:?} operations")),
    );
    claims
}

/// Which side of the gate an enumeration that names operations beside the state error puts
/// them on, read off the enumeration's own sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    /// The writers whose own model declares the state error, which the gate judges.
    Judged,
    /// The writers whose own model declares none, which resolve their campaign without it.
    Outside,
}

/// [`Side`] for a paragraph that enumerates part of the membership, or `None` for one that
/// names operations beside the state error without saying which side it puts them on.
fn enumerated_side(paragraph: &str) -> Option<Side> {
    let lowered = paragraph.to_ascii_lowercase();
    let error = STATE_ERROR.to_ascii_lowercase();
    if lowered.contains(&format!("declares no `{error}`")) {
        Some(Side::Outside)
    } else if lowered.contains(&format!("declares `{error}`")) {
        Some(Side::Judged)
    } else {
        None
    }
}

/// A handler says of the state error only what its OWN model declares: no handler of this
/// crate characterises another operation's relation to the gate, whichever side of it the
/// handler is on, and each writer the gate leaves alone says in its own file that it is one.
#[test]
fn no_handler_restates_which_writers_the_gate_judges() {
    let model = model();
    let operations = operation_names(&model);
    // The handlers that state anything at all about the state error, so neither half of
    // this can be satisfied by a census that read nothing.
    let mut speakers: Vec<String> = Vec::new();

    for (path, source) in handler_sources() {
        let own = handled_operation(&source, &path);
        for paragraph in comment_paragraphs(&source) {
            if !paragraph.contains(STATE_ERROR) {
                continue;
            }
            let claims = membership_claims(&paragraph, &own, &operations);
            assert!(
                claims.is_empty(),
                "case {path:?}: a handler states only its own model's declaration of \
                 {STATE_ERROR} — the membership of the gate is enumerated on the gate itself \
                 — got {claims:?} in {paragraph:?}"
            );
            speakers.push(own.clone());
        }
    }

    for writer in writers_outside_the_gate(&model) {
        assert!(
            speakers.contains(&writer),
            "case {writer:?}: expected the handler of a writer the gate does not judge to say \
             so in its own file, got the handlers that state it {speakers:?}"
        );
    }
}

/// The gate's own enumeration is the model's: every operation named beside the state error
/// in the store is on the side the model puts it on, both sides are named, and the side the
/// gate leaves alone is named in full — a subset of it read as the whole is exactly how a
/// writer ends up routed through a gate its model does not declare the error for.
#[test]
fn the_gates_enumeration_is_the_models() {
    let model = model();
    let operations = operation_names(&model);
    let mut enumerated: Vec<(Side, String)> = Vec::new();

    for paragraph in comment_paragraphs(&crate_file("src/state.rs")) {
        if !paragraph.contains(STATE_ERROR) {
            continue;
        }
        let named: Vec<&String> = operations
            .iter()
            .filter(|operation| names(&paragraph, operation))
            .collect();
        if named.is_empty() {
            continue;
        }
        let Some(side) = enumerated_side(&paragraph) else {
            panic!(
                "case \"src/state.rs\": a paragraph naming {named:?} beside {STATE_ERROR} must \
                 say which side of the gate it puts them on, got {paragraph:?}"
            );
        };
        for operation in named {
            let declares = declares_the_state_error(&model, operation);
            assert_eq!(
                declares,
                side == Side::Judged,
                "case {operation:?}: expected the enumeration to put it where its own model \
                 does, got it enumerated as {side:?} while its model declares {STATE_ERROR}: \
                 {declares}"
            );
            enumerated.push((side, operation.clone()));
        }
    }

    for writer in writers_outside_the_gate(&model) {
        assert!(
            enumerated
                .iter()
                .any(|(side, operation)| *side == Side::Outside && *operation == writer),
            "case {writer:?}: expected the enumeration of the writers outside the gate to name \
             it, got {enumerated:?}"
        );
    }
    assert!(
        enumerated.iter().any(|(side, _)| *side == Side::Judged),
        "case \"the gate's enumeration\": expected it to name a writer the gate judges too, got \
         {enumerated:?}"
    );
}

/// The reading itself, over fabricated paragraphs that each differ from an agreeing one in
/// ONE way — so the census above is an assertion and not an artefact of a reading that
/// answers everything clean.
#[test]
fn a_restated_membership_is_answered() {
    let operations: Vec<String> = ["UpdateCampaignName", "UpdateCampaignSource"]
        .iter()
        .map(|name| name.to_string())
        .collect();
    let own = "UpdateCampaignName";
    let cases: Vec<(&str, &str, usize)> = vec![
        (
            "a statement of this operation's own declaration",
            "THIS operation's own model declares no `InvalidCampaignStateException`, so the \
             state a campaign is at does not decide whether it can be renamed.",
            0,
        ),
        (
            "the same statement pointing at the gate for the membership",
            "THIS operation's own model declares no `InvalidCampaignStateException`. Which \
             writers the gate judges is enumerated once, on the gate itself.",
            0,
        ),
        (
            "a paragraph about something else entirely",
            "A campaign is reachable only through the endpoint of the region it was created \
             in, so the rename never reaches another region's campaign.",
            0,
        ),
        (
            "a statement characterising the rest of the writers as a group",
            "The model declares no `InvalidCampaignStateException` for this operation, unlike \
             the other campaign updates, so the state a campaign is at does not decide \
             whether it can be renamed.",
            2,
        ),
        (
            "a statement claiming to be the only writer outside the gate",
            "This is the only campaign update whose model declares no \
             `InvalidCampaignStateException`.",
            1,
        ),
        (
            "a statement naming another operation",
            "`UpdateCampaignSource` declares `InvalidCampaignStateException` and this \
             operation does not.",
            1,
        ),
        (
            "a statement naming the operation whose file it sits in",
            "`UpdateCampaignName` declares no `InvalidCampaignStateException`, so a campaign \
             takes a new name in every state.",
            0,
        ),
    ];

    for (case, paragraph, expected) in cases {
        let claims = membership_claims(paragraph, own, &operations);
        assert_eq!(
            claims.len(),
            expected,
            "case {case:?}: expected {expected} claim(s) about another operation, got {claims:?}"
        );
    }

    // A name another operation's name extends is not a mention of it, and a paragraph that
    // mentions no error is not one this rule reads at all.
    assert!(
        !names("GetCampaignStateBatch answers a batch", "GetCampaignState"),
        "case \"an extended name\": expected the longer name not to count as a mention"
    );
    assert!(
        names("`GetCampaignState` answers one", "GetCampaignState"),
        "case \"a backticked name\": expected the name to count as a mention"
    );
}

/// The claim those statements make, on the wire: a writer whose own model declares no state
/// error is served a campaign the lifecycle moves nothing out of, and its write lands. Driven
/// through one writer from each of the two handlers whose statement of the membership
/// drifted; which values each writer stores is its own suite's.
#[tokio::test]
async fn the_writers_outside_the_gate_are_served_a_terminal_campaign() {
    let model = model();
    let region = "us-west-2";
    let instance = "gate-membership-one-home";
    let router = router();
    let case = "a campaign whose run window has closed";

    // A run window already closed: the terminal state the CLOCK owns, which every writer
    // the gate judges is refused in.
    let id = create_campaign_with(
        &router,
        region,
        instance,
        "gate-one-home-campaign",
        json!({"schedule": {"startTime": instant(-7_200.0), "endTime": instant(-3_600.0)}}),
    )
    .await;
    drive_lifecycle(&router, region, &id, &["start"], case).await;
    let reported = campaign_state(&router, region, &id, case).await;
    assert_eq!(
        reported, "Completed",
        "case {case:?}: expected the closed window to leave the campaign Completed, got \
         {reported:?}"
    );

    let renamed = "gate-one-home-renamed";
    let replacement = two_channel_config();
    let writes: Vec<(&str, &str, Value, &str, Value)> = vec![
        (
            "UpdateCampaignName",
            "/name",
            json!({"name": renamed}),
            "name",
            json!(renamed),
        ),
        (
            "UpdateCampaignChannelSubtypeConfig",
            "/channel-subtype-config",
            json!({"channelSubtypeConfig": replacement.clone()}),
            "channelSubtypeConfig",
            replacement.clone(),
        ),
    ];

    for (operation, suffix, body, member, written) in writes {
        assert!(
            !declares_the_state_error(&model, operation),
            "case {operation:?}: expected the model to declare no {STATE_ERROR} for it"
        );
        let (status, answer) = call(
            &router,
            region,
            "POST",
            &format!("/v2/campaigns/{id}{suffix}"),
            &body,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {operation:?}: a writer whose model declares no {STATE_ERROR} is served in \
             every state the store holds a campaign in, got {status} {answer}"
        );
        let after = describe_campaign(&router, region, &id, case).await;
        assert_eq!(
            after[member], written,
            "case {operation:?}: expected {member} to carry {written}, got {}",
            after[member]
        );
        let moved = campaign_state(&router, region, &id, case).await;
        assert_eq!(
            moved, reported,
            "case {operation:?}: a write moves no lifecycle, expected {reported:?}, got {moved:?}"
        );
    }
}
