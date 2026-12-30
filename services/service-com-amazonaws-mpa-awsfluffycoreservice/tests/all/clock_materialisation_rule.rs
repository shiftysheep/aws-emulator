// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the one rule this crate states about the clock: WHO materialises
//! the changes it owes, and which handlers are the exception.
//!
//! The rule under test: a handler that reads or writes a stored RECORD applies every
//! change the clock already owed at that instant before it answers, so what a caller is
//! told never depends on which handler it asked or on how long it waited; the published
//! policy catalog is the one exception — nothing in this model creates, updates or deletes
//! a policy and no catalog entry changes with time — so the catalog reads take the store
//! immutably, materialise nothing, and answer the same whether a clock-owed change is
//! outstanding or not.
//!
//! The rows below span the class the rule generalises over rather than one handler:
//!
//! * the record rows span both sides of the pass — the two tag WRITES and two READS keyed
//!   by `ResourceArn` — and are asserted on the store itself rather than through a second
//!   handler, which would run the pass of its own and could not tell which call applied
//!   what;
//! * the catalog rows span all three catalog reads, each asked once with nothing owed and
//!   once with a change owed, so the answer is pinned against the clock;
//! * the census is read off disk, which holds the statement to the handlers themselves:
//!   the handlers that really skip the pass must be exactly the ones the rule names as the
//!   exception, and no handler header may restate the rule for itself.
//!
//! Only DUE INSTANTS are arranged, never a status: every transition asserted below is the
//! service's own, and nothing here waits on the wall clock.
//!
//! Every request goes over the wire through the `MultiServiceRouter` the harness in
//! `approval_team_lifecycle.rs` mounts, so the routes, the URI labels, the JSON envelope
//! and the HTTP status are all exercised.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_mpa_awsfluffycoreservice::state;

use crate::approval_team_lifecycle::{encode_label, text, Harness, REGION};

/// The tag key a row's team is created with, so the `UntagResource` row removes one it
/// really carries.
const TAG_KEY: &str = "env";

/// The heading of the section `state.rs` states the clock rule under.
const CLOCK_SECTION_HEADING: &str = "# The clock, and who materialises it";

/// The words in that section's statement of WHICH handlers are excepted from the pass.
const EXCEPTION_MARKER: &str = "the one exception";

/// The published catalog entry the catalog rows read, taken from the catalog a fresh store
/// seeds rather than written down here.
fn seeded_policy() -> state::CatalogPolicy {
    state::seeded_policy_catalog()
        .into_values()
        .next()
        .expect("the seeded catalog holds at least one policy")
}

/// A team whose single approver has not answered their invitation yet, so exactly one
/// clock-owed change is outstanding on a stored record. Created over the wire; nothing
/// about it is arranged.
async fn pending_team(harness: &Harness, name: &str) -> String {
    let source_arn = format!(
        "arn:aws:mpa:{REGION}:{}:identity-source/ids-{:012}",
        engine::emulator_account_id(),
        1
    );
    let body = json!({
        "Name": name,
        "Description": "clock materialisation rule",
        "ApprovalStrategy": { "MofN": { "MinApprovalsRequired": 1 } },
        "Approvers": [{
            "PrimaryIdentityId": "identity-0001",
            "PrimaryIdentitySourceArn": source_arn,
        }],
        "Policies": [{ "PolicyArn": format!("{}/$DEFAULT", seeded_policy().arn) }],
        "Tags": { TAG_KEY: "test" },
    });
    let (status, created) = harness.create(&body).await;
    assert_eq!(
        status, 200,
        "case {name:?}: create returned {status} with {created:?}"
    );
    text(&created, "Arn")
}

/// The status the STORE holds for a team, read straight out of it: a read taken through a
/// handler would run the pass itself and could not tell which call materialised what.
fn stored_team_status(harness: &Harness, team_arn: &str) -> String {
    let store = state::service_state(&*harness.engine).expect("the service store");
    let guard = store.lock();
    guard
        .team(team_arn)
        .expect("a stored team to read")
        .status
        .as_wire()
        .to_string()
}

/// What the store recorded for each of a team's approvers: `(identity status, the instant
/// their response is stamped with, whether a response is still OWED)`.
fn stored_responses(harness: &Harness, team_arn: &str) -> Vec<(String, Option<SystemTime>, bool)> {
    let store = state::service_state(&*harness.engine).expect("the service store");
    let guard = store.lock();
    guard
        .team(team_arn)
        .expect("a stored team to read")
        .approvers
        .iter()
        .map(|approver| {
            (
                approver.primary_identity_status.as_wire().to_string(),
                approver.response_time,
                approver.invitation_response_due.is_some(),
            )
        })
        .collect()
}

/// Pull every outstanding invitation response into the past, so the change the clock owes
/// is already DUE at the next call and no row waits for it. Only the DUE INSTANTS are
/// moved; the response itself stays the service's own.
fn owe_invitation_responses(harness: &Harness, team_arn: &str) -> SystemTime {
    let due = SystemTime::now() - Duration::from_secs(1);
    let store = state::service_state(&*harness.engine).expect("the service store");
    let mut guard = store.lock();
    let team = guard.team_mut(team_arn).expect("a stored team to arrange");
    for approver in team.approver_records_mut() {
        if approver.invitation_response_due.is_some() {
            approver.invitation_response_due = Some(due);
        }
    }
    due
}

/// One row of the record table: an operation that reads or writes a stored record.
#[derive(Clone, Copy, Debug)]
enum RecordCall {
    /// A write, and one of the headers that used to restate the rule.
    UntagResource,
    /// The other write of the tag family.
    TagResource,
    /// A read, and the other header that used to restate the rule.
    ListResourcePolicies,
    /// A read of the same resource's tags.
    ListTagsForResource,
}

impl RecordCall {
    fn case(self) -> &'static str {
        match self {
            Self::UntagResource => "UntagResource",
            Self::TagResource => "TagResource",
            Self::ListResourcePolicies => "ListResourcePolicies",
            Self::ListTagsForResource => "ListTagsForResource",
        }
    }

    async fn call(self, harness: &Harness, team_arn: &str) -> (u16, Value) {
        let label = encode_label(team_arn);
        match self {
            Self::UntagResource => {
                harness
                    .call(
                        "POST",
                        &format!("/tags/{label}"),
                        Some(json!({ "TagKeys": [TAG_KEY] })),
                    )
                    .await
            }
            Self::TagResource => {
                harness
                    .call(
                        "PUT",
                        &format!("/tags/{label}"),
                        Some(json!({ "Tags": { "owner": "platform" } })),
                    )
                    .await
            }
            Self::ListResourcePolicies => {
                harness
                    .call("POST", &format!("/resource-policies/{label}/?List"), None)
                    .await
            }
            Self::ListTagsForResource => harness.call("GET", &format!("/tags/{label}"), None).await,
        }
    }
}

/// One row of the catalog table: a read of the published catalog, the operations the rule
/// names as the exception to the pass.
#[derive(Clone, Copy, Debug)]
enum CatalogRead {
    ListPolicies,
    ListPolicyVersions,
    GetPolicyVersion,
}

impl CatalogRead {
    fn case(self) -> &'static str {
        match self {
            Self::ListPolicies => "ListPolicies",
            Self::ListPolicyVersions => "ListPolicyVersions",
            Self::GetPolicyVersion => "GetPolicyVersion",
        }
    }

    async fn call(self, harness: &Harness) -> (u16, Value) {
        let policy = seeded_policy();
        match self {
            Self::ListPolicies => harness.call("POST", "/policies/?List", None).await,
            Self::ListPolicyVersions => {
                harness
                    .call(
                        "POST",
                        &format!("/policies/{}/?List", encode_label(&policy.arn)),
                        None,
                    )
                    .await
            }
            Self::GetPolicyVersion => {
                let version_arn = state::policy_version_arn(&policy.arn, policy.default_version);
                harness
                    .call(
                        "GET",
                        &format!("/policy-versions/{}", encode_label(&version_arn)),
                        None,
                    )
                    .await
            }
        }
    }
}

/// A handler that reads or writes a stored record applies what the clock already owed
/// before it answers — whichever side of the pass it is on, and whether or not its own
/// answer reports the record the change was owed on.
#[tokio::test]
async fn a_handler_that_touches_a_record_materialises_what_the_clock_owes() {
    let rows = [
        RecordCall::UntagResource,
        RecordCall::TagResource,
        RecordCall::ListResourcePolicies,
        RecordCall::ListTagsForResource,
    ];
    for (index, row) in rows.into_iter().enumerate() {
        let case = row.case();
        let harness = Harness::new();
        let arn = pending_team(&harness, &format!("clock-rule-record-{index}")).await;
        assert_eq!(
            stored_team_status(&harness, &arn),
            state::TeamStatus::Pending.as_wire(),
            "case {case:?}: a team whose approver has not answered must start PENDING, got \
             {:?}",
            stored_team_status(&harness, &arn)
        );

        let due = owe_invitation_responses(&harness, &arn);
        let (status, body) = row.call(&harness, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the call returned {status} with {body:?}"
        );

        let actual = stored_team_status(&harness, &arn);
        assert_eq!(
            actual,
            state::TeamStatus::Active.as_wire(),
            "case {case:?}: the call must materialise the invitation response the clock \
             owed, leaving the team ACTIVE, got {actual:?}"
        );
        for (position, (identity_status, response_time, still_owed)) in
            stored_responses(&harness, &arn).into_iter().enumerate()
        {
            assert_eq!(
                identity_status,
                state::ApproverIdentityStatus::Accepted.as_wire(),
                "case {case:?}: approver {position}: expected the owed response to have been \
                 recorded, got {identity_status:?}"
            );
            assert_eq!(
                response_time,
                Some(due),
                "case {case:?}: approver {position}: the response is stamped with the instant \
                 it was DUE ({due:?}), got {response_time:?}"
            );
            assert!(
                !still_owed,
                "case {case:?}: approver {position}: nothing may stay owed once it is \
                 materialised"
            );
        }
    }
}

/// The published catalog is the exception: a catalog read materialises nothing, answers
/// the same whether or not a change is owed on a stored record, and loses nothing — the
/// next handler that touches the record applies what was owed all along.
#[tokio::test]
async fn a_policy_catalog_read_materialises_nothing() {
    let rows = [
        CatalogRead::ListPolicies,
        CatalogRead::ListPolicyVersions,
        CatalogRead::GetPolicyVersion,
    ];
    for (index, row) in rows.into_iter().enumerate() {
        let case = row.case();
        let harness = Harness::new();

        let (status, before) = row.call(&harness).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the catalog read returned {status} with {before:?}"
        );

        let arn = pending_team(&harness, &format!("clock-rule-catalog-{index}")).await;
        owe_invitation_responses(&harness, &arn);

        let (status, after) = row.call(&harness).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the catalog read returned {status} with {after:?}"
        );
        assert_eq!(
            after, before,
            "case {case:?}: a catalog answer must not depend on the clock: expected \
             {before:?}, got {after:?}"
        );

        let actual = stored_team_status(&harness, &arn);
        assert_eq!(
            actual,
            state::TeamStatus::Pending.as_wire(),
            "case {case:?}: a catalog read must materialise nothing, so the team must still \
             be PENDING, got {actual:?}"
        );
        let responses = stored_responses(&harness, &arn);
        assert!(
            responses.iter().all(|(_, _, still_owed)| *still_owed),
            "case {case:?}: the owed invitation response must still be owed after a catalog \
             read, got {responses:?}"
        );

        let (status, team) = harness.get(&arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: get returned {status} with {team:?}"
        );
        assert_eq!(
            text(&team, "Status"),
            state::TeamStatus::Active.as_wire(),
            "case {case:?}: a handler that touches the record must still apply what the \
             catalog read left owed, got {team:?}"
        );
    }
}

/// The doc text of `state.rs`'s clock section, one entry per `//!` line, with the marker
/// stripped: the statement of the rule, as it stands on disk.
fn clock_section() -> Vec<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/state.rs");
    let source = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()));
    let mut section = Vec::new();
    let mut inside = false;
    for line in source.lines() {
        let Some(text) = line.strip_prefix("//!") else {
            if inside {
                break;
            }
            continue;
        };
        let text = text.trim();
        if text == CLOCK_SECTION_HEADING {
            inside = true;
            continue;
        }
        if inside {
            if text.starts_with("# ") {
                break;
            }
            section.push(text.to_string());
        }
    }
    assert!(
        !section.is_empty(),
        "state.rs must state the clock rule under {CLOCK_SECTION_HEADING:?}"
    );
    section
}

/// The module file names the clock rule names as the exception to the pass: the operations
/// backquoted in the SENTENCE that states the exception, as `<snake_case>.rs`.
fn excepted_modules(section: &[String]) -> BTreeSet<String> {
    // A sentence of a header wraps over several lines, so each paragraph is read whole and
    // only the sentence that states the exception is scanned: a name backquoted in the rest
    // of the rule is not one of the handlers it excepts.
    let paragraph = section
        .split(|line| line.is_empty())
        .map(|paragraph| {
            paragraph
                .iter()
                .map(String::as_str)
                .collect::<Vec<&str>>()
                .join(" ")
        })
        .find(|paragraph| paragraph.contains(EXCEPTION_MARKER))
        .unwrap_or_else(|| {
            panic!("the clock rule must state which handlers are {EXCEPTION_MARKER}: {section:?}")
        });
    let (_, from_marker) = paragraph
        .split_once(EXCEPTION_MARKER)
        .expect("the paragraph was found by that marker");
    let sentence = from_marker
        .split_once(". ")
        .map_or(from_marker, |(sentence, _)| sentence);
    sentence
        .split('`')
        .skip(1)
        .step_by(2)
        .filter(|token| is_operation_name(token))
        .map(|token| format!("{}.rs", snake_case(token)))
        .collect()
}

/// Whether a backquoted token is an operation name: the `PascalCase` the model spells an
/// operation's shape name in, which is how this crate's headers name one.
fn is_operation_name(token: &str) -> bool {
    token.starts_with(|first: char| first.is_ascii_uppercase())
        && token.chars().all(|c| c.is_ascii_alphanumeric())
        && token.chars().any(|c| c.is_ascii_lowercase())
}

/// An operation name as this crate spells its module: `ListPolicyVersions` ->
/// `list_policy_versions`.
pub(crate) fn snake_case(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for (index, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() && index > 0 {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// Every handler module of this crate, as `(file name, source)`.
pub(crate) fn handler_modules() -> Vec<(String, String)> {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ops");
    let entries = std::fs::read_dir(&directory)
        .unwrap_or_else(|error| panic!("reading {}: {error}", directory.display()));
    let mut modules = Vec::new();
    for entry in entries {
        let path = entry
            .unwrap_or_else(|error| panic!("reading {}: {error}", directory.display()))
            .path();
        if !path.is_file() || path.extension().is_none_or(|extension| extension != "rs") {
            continue;
        }
        let name = path
            .file_name()
            .expect("a file walked has a name")
            .to_string_lossy()
            .to_string();
        if name == "mod.rs" {
            continue;
        }
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()));
        modules.push((name, source));
    }
    modules.sort();
    modules
}

/// Whether a module's CODE (not its prose) runs the clock pass.
fn runs_the_pass(source: &str) -> bool {
    source.lines().any(|line| {
        let code = line.trim_start();
        !code.starts_with("//") && code.contains(".materialize_due(")
    })
}

/// The statement is held to the handlers: the modules that skip the clock pass are exactly
/// the ones it excepts, and no handler header restates the rule for itself.
#[test]
fn the_handlers_that_skip_the_clock_pass_are_the_ones_the_rule_excepts() {
    let section = clock_section();
    let excepted = excepted_modules(&section);
    assert!(
        !excepted.is_empty(),
        "the clock rule must name the handlers it excepts, found none in {section:?}"
    );

    let modules = handler_modules();
    assert!(
        modules.len() >= 20,
        "the census must span this service's handlers, found {} in src/ops: {:?}",
        modules.len(),
        modules.iter().map(|(name, _)| name).collect::<Vec<_>>()
    );

    let skipping: BTreeSet<String> = modules
        .iter()
        .filter(|(_, source)| !runs_the_pass(source))
        .map(|(name, _)| name.clone())
        .collect();
    assert_eq!(
        skipping, excepted,
        "the handlers that skip the clock pass must be the ones the rule excepts: it \
         excepts {excepted:?}, the crate skips it in {skipping:?}"
    );

    for (name, source) in &modules {
        for (number, line) in source.lines().enumerate() {
            let Some(doc) = line.strip_prefix("//!") else {
                continue;
            };
            assert!(
                !doc.contains("every handler"),
                "case {name:?}: line {} states a rule about every handler ({doc:?}); a \
                 service-wide rule is stated once, in state.rs",
                number + 1
            );
        }
    }
}
