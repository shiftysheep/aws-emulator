// SPDX-License-Identifier: CC0-1.0

//! The DATE an Automated Reasoning policy's working draft carries, in the unfiltered listing
//! and in the read of that policy, over the same `MultiServiceRouter` the emulator boots.
//!
//! The rule under test, asserted over a SET of inputs rather than over one recorded request:
//! **the UNFILTERED `ListAutomatedReasoningPolicies` dates each policy's draft row by the
//! latest version cut from it, while the read of that draft and the listing SCOPED to the
//! policy's own ARN report the draft's own last write — and those two agree member for
//! member.** `CreateAutomatedReasoningPolicyVersion` "creates a new version of an existing
//! Automated Reasoning policy" (`smithy_query(query="operation",
//! operation="CreateAutomatedReasoningPolicyVersion,ListAutomatedReasoningPolicies,GetAutomatedReasoningPolicy")`):
//! the version freezes a copy of the draft and leaves the draft itself as it was, so a read of
//! the draft reports the same instant it reported before the cut, while the listing of every
//! policy reports each one as of its newest REVISION. A client that lists one policy's ARN and
//! then reads it therefore sees one account of when its draft last changed, and a client that
//! lists everything learns when each policy last produced a version.
//!
//! The rows differ along what the rule generalises over: how many versions have been cut (none,
//! one, several), whether the draft carries a definition at all, and whether the draft was
//! rewritten between cuts — and the agreement is asserted on every member the two surfaces
//! share rather than on the instants alone.
//!
//! The requests go through `crate::support` — the ONE harness every suite in this crate drives
//! the emulator with.

use serde_json::{json, Value};

use crate::support::{emulator, label, Emulator, Reply};

/// The `version` token a policy's working draft carries, which the create documents as always
/// `DRAFT` (`smithy_query(query="operation",operation="CreateAutomatedReasoningPolicy")`).
const DRAFT: &str = "DRAFT";

/// The members a draft's listing row and the read of that draft both carry
/// (`AutomatedReasoningPolicySummary` against `GetAutomatedReasoningPolicyResponse`), which is
/// what a client comparing the two compares.
const SHARED_MEMBERS: [&str; 6] = [
    "policyArn",
    "name",
    "description",
    "version",
    "policyId",
    "createdAt",
];

/// A policy definition the definition shapes admit, with `rules` as `(id, expression)` pairs
/// over the one variable it declares.
fn definition(rules: &[(&str, &str)]) -> Value {
    json!({
        "version": "1",
        "types": [],
        "variables": [{
            "name": "returnWindow",
            "type": "bool",
            "description": "whether the return window is open",
        }],
        "rules": rules
            .iter()
            .map(|(id, expression)| json!({ "id": id, "expression": expression }))
            .collect::<Vec<Value>>(),
    })
}

/// `CreateAutomatedReasoningPolicy`: `(policyArn, definitionHash)`.
async fn create_policy(emu: &Emulator, name: &str, draft: Option<Value>) -> (String, String) {
    let mut body = json!({ "name": name, "description": format!("the {name} draft") });
    if let Some(definition) = draft {
        body["policyDefinition"] = definition;
    }
    let created = emu
        .call("POST", "/automated-reasoning-policies", Some(body))
        .await;
    assert_eq!(
        created.status, 200,
        "case {name:?}: CreateAutomatedReasoningPolicy must answer 200, got {} {:?}",
        created.status, created.body
    );
    (created.text("policyArn"), created.text("definitionHash"))
}

/// `GetAutomatedReasoningPolicy` on the policy's unversioned ARN — its working draft.
async fn read_draft(emu: &Emulator, case: &str, policy_arn: &str) -> Reply {
    let read = emu
        .call(
            "GET",
            &format!("/automated-reasoning-policies/{}", label(policy_arn)),
            None,
        )
        .await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: the read must answer 200, got {} {:?}",
        read.status, read.body
    );
    read
}

/// `CreateAutomatedReasoningPolicyVersion`, which carries the draft's current definition hash
/// as the concurrency token the model binds to `lastUpdatedDefinitionHash`; hands back the
/// `(version, createdAt)` the cut reports.
async fn cut_version(
    emu: &Emulator,
    case: &str,
    policy_arn: &str,
    definition_hash: &str,
) -> (String, String) {
    let created = emu
        .call(
            "POST",
            &format!(
                "/automated-reasoning-policies/{}/versions",
                label(policy_arn)
            ),
            Some(json!({ "lastUpdatedDefinitionHash": definition_hash })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateAutomatedReasoningPolicyVersion must answer 200, got {} {:?}",
        created.status, created.body
    );
    (created.text("version"), created.text("createdAt"))
}

/// `UpdateAutomatedReasoningPolicy` rewriting the draft's definition; hands back the hash the
/// rewritten draft carries.
async fn rewrite_draft(emu: &Emulator, case: &str, policy_arn: &str, draft: Value) -> String {
    let updated = emu
        .call(
            "PATCH",
            &format!("/automated-reasoning-policies/{}", label(policy_arn)),
            Some(json!({ "policyDefinition": draft })),
        )
        .await;
    assert_eq!(
        updated.status, 200,
        "case {case:?}: UpdateAutomatedReasoningPolicy must answer 200, got {} {:?}",
        updated.status, updated.body
    );
    updated.text("definitionHash")
}

/// The row the UNFILTERED `ListAutomatedReasoningPolicies` reports for `policy_arn`, walked page
/// by page: that listing names no policy on its own, so the row is found by walking the pages
/// the service hands out rather than by asking for one policy.
async fn listed_row(emu: &Emulator, case: &str, policy_arn: &str) -> Value {
    let mut next: Option<String> = None;
    loop {
        let path = match &next {
            None => "/automated-reasoning-policies".to_string(),
            Some(token) => format!("/automated-reasoning-policies?nextToken={}", label(token)),
        };
        let listed = emu.call("GET", &path, None).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: the listing must answer 200, got {} {:?}",
            listed.status, listed.body
        );
        let rows = listed
            .get("automatedReasoningPolicySummaries")
            .as_array()
            .cloned()
            .unwrap_or_default();
        if let Some(row) = rows.into_iter().find(|row| {
            row.get("policyArn").and_then(Value::as_str) == Some(policy_arn)
        }) {
            return row;
        }
        next = listed
            .body
            .get("nextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        assert!(
            next.is_some(),
            "case {case:?}: the unfiltered listing must report the policy {policy_arn}"
        );
    }
}

/// The DRAFT row the listing SCOPED to one policy's ARN reports: `policyArn` is "an optional
/// filter to list only the policy versions with the specified Amazon Resource Name", so the
/// scoped listing reports that policy's revisions — its draft and every version cut from it.
async fn scoped_draft_row(emu: &Emulator, case: &str, policy_arn: &str) -> Value {
    let listed = emu
        .call(
            "GET",
            &format!(
                "/automated-reasoning-policies?policyArn={}",
                label(policy_arn)
            ),
            None,
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: the scoped listing must answer 200, got {} {:?}",
        listed.status, listed.body
    );
    listed
        .get("automatedReasoningPolicySummaries")
        .as_array()
        .and_then(|rows| {
            rows.iter()
                .find(|row| row.get("version").and_then(Value::as_str) == Some(DRAFT))
                .cloned()
        })
        .unwrap_or_else(|| {
            panic!("case {case:?}: the scoped listing must report the policy's draft")
        })
}

/// Assert the draft's SCOPED listing row and the read of that draft agree member for member,
/// that the read reports `draft_written_at` as the draft's own last write, and that the
/// UNFILTERED listing dates the same draft by `latest_revision_at`.
async fn assert_dates(
    emu: &Emulator,
    case: &str,
    policy_arn: &str,
    draft_written_at: &str,
    latest_revision_at: &str,
) {
    let read = read_draft(emu, case, policy_arn).await;
    let scoped = scoped_draft_row(emu, case, policy_arn).await;
    for member in SHARED_MEMBERS {
        assert_eq!(
            scoped.get(member),
            read.body.get(member),
            "case {case:?}: the scoped row and the read must agree on {member:?}, got {:?} \
             against {:?}",
            scoped.get(member),
            read.body.get(member)
        );
    }
    assert_eq!(
        read.get("updatedAt"),
        json!(draft_written_at),
        "case {case:?}: the read must report the draft's own last write, got {:?}",
        read.get("updatedAt")
    );
    assert_eq!(
        scoped.get("updatedAt"),
        Some(&json!(draft_written_at)),
        "case {case:?}: the scoped row must carry the same instant as the read, got {:?}",
        scoped.get("updatedAt")
    );

    let row = listed_row(emu, case, policy_arn).await;
    assert_eq!(
        row.get("version").and_then(Value::as_str),
        Some(DRAFT),
        "case {case:?}: the unfiltered listing reports the policy's working draft, got {row:?}"
    );
    for member in SHARED_MEMBERS {
        assert_eq!(
            row.get(member),
            read.body.get(member),
            "case {case:?}: the unfiltered row and the read must agree on {member:?}, got {:?} \
             against {:?}",
            row.get(member),
            read.body.get(member)
        );
    }
    assert_eq!(
        row.get("updatedAt"),
        Some(&json!(latest_revision_at)),
        "case {case:?}: the unfiltered row must date the draft by the latest version cut from \
         it, got {:?}",
        row.get("updatedAt")
    );
}

#[tokio::test]
async fn the_draft_is_dated_by_the_latest_version_cut_from_it() {
    let emu = emulator();

    // Rows differ along the draft the versions are cut from, so the rule is not keyed to a
    // policy that carries a definition.
    let drafts: Vec<(&str, Option<Value>)> = vec![
        ("a draft with no definition", None),
        (
            "a draft carrying one rule",
            Some(definition(&[("R00000000001", "returnWindow is true")])),
        ),
    ];

    for (index, (case, draft)) in drafts.into_iter().enumerate() {
        let (policy_arn, hash) =
            create_policy(&emu, &format!("dated policy {index}"), draft.clone()).await;

        // No version yet: the draft is dated by its own creation on both surfaces.
        let created_at = read_draft(&emu, case, &policy_arn).await.text("updatedAt");
        assert_dates(
            &emu,
            &format!("{case}, no version cut"),
            &policy_arn,
            &created_at,
            &created_at,
        )
        .await;

        // The first version: the cut freezes a copy and leaves the draft as it was, so the
        // read still reports the draft's own write while the unfiltered listing dates it by
        // the version.
        let (_, first_cut) = cut_version(&emu, case, &policy_arn, &hash).await;
        assert_dates(
            &emu,
            &format!("{case}, one version cut"),
            &policy_arn,
            &created_at,
            &first_cut,
        )
        .await;

        // A rewrite of the draft between the cuts, and then a second version: the read follows
        // the rewrite and the unfiltered listing follows the LATEST cut.
        let rewritten = rewrite_draft(
            &emu,
            case,
            &policy_arn,
            definition(&[("R00000000002", "(not returnWindow)")]),
        )
        .await;
        let written_at = read_draft(&emu, case, &policy_arn).await.text("updatedAt");
        assert_ne!(
            written_at, created_at,
            "case {case:?}: rewriting the draft is a write to it, so its instant moves"
        );
        let (_, second_cut) = cut_version(&emu, case, &policy_arn, &rewritten).await;
        assert_ne!(
            second_cut, first_cut,
            "case {case:?}: the second cut is a later instant than the first"
        );
        assert_dates(
            &emu,
            &format!("{case}, a second version cut"),
            &policy_arn,
            &written_at,
            &second_cut,
        )
        .await;
    }
}
