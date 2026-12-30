// SPDX-License-Identifier: CC0-1.0

//! WHERE the malformed-ARN class of this service is decided — and what taking a member off
//! the framework's constraint boundary does NOT change.
//!
//! The rule under test: a value that is not a well-formed MPA ARN of the kind its member
//! carries is refused by the OPERATION that takes the member, on that operation's own
//! modelled error channel — `ValidationException` (400), whose one `@required` member is
//! `Message` with no `jsonName`
//! (`smithy_query(query="shape",shape="ValidationException")`) — and never by the
//! framework's constraint boundary, WHETHER OR NOT the model gives the member an ARN
//! `@pattern`. A member the model does pattern is taken OFF that boundary
//! (`skip_validation` for it on its input shape) because only a modelled error publishes
//! the sentence under the member the model declares for it.
//!
//! `malformed_arn_wording_census.rs` drives that refusal over the wire for every member an
//! operation of this service is addressed by, and pins the sentence each earns. What this
//! suite adds are the two halves of the rule that census cannot see:
//!
//! 1. taking a member off the boundary drops THAT member's constraints alone — every
//!    constraint the same input shapes leave on the boundary (a `@range` on a page size, a
//!    `@length` on a description, on a token and on a list) is still enforced, so no
//!    request those shapes could refuse became acceptable when their ARN member moved;
//! 2. every member this crate takes off the boundary is judged by the operation that takes
//!    it, read off the `skip_validation` lists on disk, so a member moved off the boundary
//!    later cannot end up refused by nothing.
//!
//! Every request goes over the wire through the `MultiServiceRouter` the harness in
//! `approval_team_lifecycle.rs` mounts.

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::{json, Value};
use service_com_amazonaws_mpa_awsfluffycoreservice::state;

use crate::approval_team_lifecycle::{encode_label, error_code, expected_arn, text, Harness};
use crate::clock_materialisation_rule::{handler_modules, snake_case};

/// The key the protocol's pre-handler envelope writes its text under, which is not a member
/// of `ValidationException` — the reason a refusal whose sentence the model places on
/// `ValidationException$Message` cannot be raised at the boundary.
const ENVELOPE_KEY: &str = "message";

/// The member `ValidationException` declares, as the model names it.
const MODELLED_KEY: &str = "Message";

/// `Token` is `@length(max: 4096)`, and `ListSessions$NextToken` targets it.
const MAX_TOKEN: usize = 4096;

/// `MaxResults` is `@range(min: 1, max: 20)` on both paginated listings called here.
const MAX_RESULTS_CEILING: i64 = 20;

/// `Description` is `@length(min: 1, max: 256)`.
const MAX_DESCRIPTION: usize = 256;

/// `StartApprovalTeamBaselineApproverIds` is `@length(max: 20)`.
const MAX_APPROVER_IDS: usize = 20;

/// How many members of this service the model gives an ARN `@pattern`, each of which this
/// crate therefore takes off the boundary: ten carried as a path label (six addressing an
/// approval team, two a session, both policy references) and two carried in a request body
/// (`PolicyReference$PolicyArn`, `IamIdentityCenter$InstanceArn`)
/// (`smithy_query(query="shape",shape="ApprovalTeamArn,SessionArn,QualifiedPolicyArn,\
/// UnqualifiedPolicyArn,IdcInstanceArn")` names the shapes that declare the patterns).
const PATTERNED_ARN_MEMBERS: usize = 12;

/// The input-shape modules whose shape is shared by several operations, with the handler
/// that judges the shared member: a module named for no single operation has no owner to
/// resolve, so the handler that screens the member is named here rather than guessed.
const SHARED_SHAPE_JUDGES: [(&str, &str); 1] = [("shared_types", "create_approval_team.rs")];

/// Rule 1: taking a member off the boundary drops that member's constraints ALONE — every
/// constraint the same input shapes leave on the boundary is still enforced.
#[tokio::test]
async fn the_constraints_left_on_the_boundary_are_still_enforced() {
    let harness = Harness::new();
    // A well-formed ARN in the ARN member of each request, so the only thing wrong with it
    // is the member whose constraint stayed on the boundary. Nothing need be stored under
    // either ARN: a constraint is decided before any handler reads the store.
    let team = encode_label(&expected_arn("some-team"));
    let policy = encode_label(&state::policy_arn("IdentityCenter", "MPAApprovalTeamPolicy"));

    // (case, method, uri, body) — one row per constraint, spanning a `@range` on a page
    // size (both bounds, on both listings that declare one), a `@length` on a string (both
    // bounds), a token's `@length` and a list's.
    let rows: Vec<(&str, &str, String, Option<Value>)> = vec![
        (
            "ListSessions$MaxResults below its range",
            "POST",
            format!("/approval-teams/{team}/sessions/?List"),
            Some(json!({ "MaxResults": 0 })),
        ),
        (
            "ListSessions$MaxResults past its range",
            "POST",
            format!("/approval-teams/{team}/sessions/?List"),
            Some(json!({ "MaxResults": MAX_RESULTS_CEILING + 1 })),
        ),
        (
            "ListSessions$NextToken past Token's length",
            "POST",
            format!("/approval-teams/{team}/sessions/?List"),
            Some(json!({ "NextToken": "t".repeat(MAX_TOKEN + 1) })),
        ),
        (
            "UpdateApprovalTeam$Description below Description's length",
            "PATCH",
            format!("/approval-teams/{team}"),
            Some(json!({ "Description": "" })),
        ),
        (
            "UpdateApprovalTeam$Description past Description's length",
            "PATCH",
            format!("/approval-teams/{team}"),
            Some(json!({ "Description": "d".repeat(MAX_DESCRIPTION + 1) })),
        ),
        (
            "StartApprovalTeamBaseline$ApproverIds past its length",
            "POST",
            format!("/approval-teams/{team}/baseline"),
            Some(json!({
                "ApproverIds": (0..=MAX_APPROVER_IDS)
                    .map(|n| format!("approver-{n:012}"))
                    .collect::<Vec<String>>()
            })),
        ),
        (
            "ListPolicyVersions$MaxResults past its range",
            "POST",
            format!(
                "/policies/{policy}/?List&MaxResults={}",
                MAX_RESULTS_CEILING + 1
            ),
            None,
        ),
    ];

    for (case, method, uri, body) in rows {
        let (status, answered) = harness.call(method, &uri, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {answered:?}"
        );
        assert_eq!(
            error_code(&answered),
            "ValidationException",
            "case {case:?}: expected error code ValidationException, got {answered:?}"
        );
        // Read through both spellings: the rule here is that the constraint is still
        // enforced AND reported, whichever rendering answers it.
        let reported = if text(&answered, MODELLED_KEY).is_empty() {
            text(&answered, ENVELOPE_KEY)
        } else {
            text(&answered, MODELLED_KEY)
        };
        assert!(
            !reported.is_empty(),
            "case {case:?}: the refusal states nothing at all: {answered:?}"
        );
    }

    // The control: the same requests with those members INSIDE their constraints are not
    // refused for one, so the rows above are the constraint and not the answer to every
    // call of these shapes. Nothing is stored under the ARN, so they reach the handler and
    // earn its not-found instead.
    for (case, method, uri, body) in [
        (
            "ListSessions$MaxResults at its ceiling",
            "POST",
            format!("/approval-teams/{team}/sessions/?List"),
            Some(json!({ "MaxResults": MAX_RESULTS_CEILING })),
        ),
        (
            "UpdateApprovalTeam$Description at its ceiling",
            "PATCH",
            format!("/approval-teams/{team}"),
            Some(json!({ "Description": "d".repeat(MAX_DESCRIPTION) })),
        ),
    ] {
        let (status, answered) = harness.call(method, &uri, body).await;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: a request inside every constraint was answered {status} with \
             {answered:?}"
        );
    }
}

/// Rule 2, read off the source: every member this crate takes OFF the boundary is judged by
/// the operation that takes it.
///
/// The rows are found on disk — every `skip_validation` entry under `src/ops/types/` —
/// rather than listed here, so a member taken off the boundary later cannot escape the
/// rule. For each, the handler that owns the shape passes THAT member to one of
/// `crate::state`'s own malformed-ARN screens; a member off the boundary that no handler
/// judges would be accepted by neither and refused by nothing.
#[test]
fn every_member_taken_off_the_boundary_is_judged_by_a_handler() {
    let types = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ops/types");
    let handlers = handler_modules();
    let mut rows: BTreeSet<String> = BTreeSet::new();

    let entries = std::fs::read_dir(&types)
        .unwrap_or_else(|error| panic!("reading {}: {error}", types.display()));
    for entry in entries {
        let path = entry
            .unwrap_or_else(|error| panic!("reading {}: {error}", types.display()))
            .path();
        if path.extension().is_none_or(|extension| extension != "rs") {
            continue;
        }
        let module = path
            .file_stem()
            .expect("a module file name")
            .to_string_lossy()
            .to_string();
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()));

        for member in skipped_members(&source) {
            // The handler of the operation whose input shape this module declares, or —
            // for a shape several operations share — the one handler named for it.
            let owner = SHARED_SHAPE_JUDGES
                .iter()
                .find(|(shared, _)| *shared == module)
                .map_or_else(
                    || format!("{}.rs", module.strip_suffix("_types").unwrap_or(&module)),
                    |(_, judge)| (*judge).to_string(),
                );
            let handler = handlers
                .iter()
                .find(|(name, _)| *name == owner)
                .unwrap_or_else(|| {
                    panic!(
                        "case {module}/{member}: no handler {owner:?} owns this input shape, so \
                         the member it takes off the boundary is judged by nobody this suite \
                         can name — add it to SHARED_SHAPE_JUDGES with the handler that screens \
                         it"
                    )
                });
            assert!(
                screens_member(&handler.1, &snake_case(&member)),
                "case {module}/{member}: the member is taken off the framework's boundary and \
                 {owner} does not pass it to one of crate::state's malformed-ARN screens, so \
                 nothing refuses a value outside its grammar"
            );
            rows.insert(format!("{module}/{member}"));
        }
    }

    // The two members the crate's prose used to attribute to the boundary are among the
    // rows, so an empty or mis-collected table cannot pass this suite.
    for expected in [
        "get_approval_team_types/Arn",
        "get_policy_version_types/PolicyVersionArn",
    ] {
        assert!(
            rows.contains(expected),
            "case {expected:?}: the member must be among the rows read off disk, got {rows:?}"
        );
    }
    assert_eq!(
        rows.len(),
        PATTERNED_ARN_MEMBERS,
        "the rows must be every member the model gives an ARN pattern, got {rows:?}"
    );
}

/// Whether a handler passes the field named by `snake` to one of `crate::state`'s
/// malformed-ARN screens.
///
/// A call and its arguments are read TOGETHER — the call's own line and the few that carry
/// its arguments — so a handler that screens some other member and merely mentions this one
/// elsewhere does not pass.
fn screens_member(handler: &str, snake: &str) -> bool {
    let code: Vec<&str> = handler
        .lines()
        .map(str::trim_start)
        .filter(|line| !line.starts_with("//"))
        .collect();
    let field = format!(".{snake}");
    code.iter().enumerate().any(|(index, line)| {
        let is_screen = line.contains("crate::state::addressed_arn::")
            || line.contains("crate::state::screen_")
            || line.contains("crate::state::malformed_");
        is_screen
            && code[index..code.len().min(index + 7)]
                .iter()
                .any(|argument| argument.contains(&field))
    })
}

/// The members one input-shape module takes off the boundary, read out of its
/// `skip_validation` list.
fn skipped_members(source: &str) -> Vec<String> {
    let mut members = Vec::new();
    for line in source.lines() {
        // The attribute as the macro takes it, not a comment quoting it.
        if line.trim_start().starts_with("//") {
            continue;
        }
        let Some((_, list)) = line.split_once("skip_validation") else {
            continue;
        };
        let Some(list) = list.split_once('[').and_then(|(_, rest)| rest.split_once(']')) else {
            continue;
        };
        members.extend(
            list.0
                .split(',')
                .map(|entry| entry.trim().trim_matches('"').to_string())
                .filter(|entry| !entry.is_empty()),
        );
    }
    members
}
