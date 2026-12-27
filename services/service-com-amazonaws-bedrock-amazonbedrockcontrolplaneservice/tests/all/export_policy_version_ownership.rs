// SPDX-License-Identifier: CC0-1.0

//! WHO an `AutomatedReasoningPolicyArn` was ISSUED TO, read by
//! `ExportAutomatedReasoningPolicyVersion` before the revision it names is resolved, end to
//! end over the same `MultiServiceRouter` the emulator boots (`crate::support`).
//!
//! THE RULE UNDER TEST: **a policy id is MINTED by the service for the account that created
//! the policy and is never a name a caller chooses, so a `policyArn` of this endpoint
//! carrying an id this account's service never issued names a policy of SOMEBODY ELSE: the
//! export answers the modelled `AccessDeniedException` (403) with this service's own sentence
//! for that class — "The provided resource ARN is from a different account." — before the
//! policy is looked up, while an ARN whose id this account DID issue is resolved and reports
//! the policy's own state (the revision it holds, the version it has not cut, or the policy
//! it no longer holds).** The refusal is therefore a property of the ARN rather than of what
//! the store happens to hold under it, and the 404 a client reads is kept for a policy this
//! account really owns: a caller cannot use the export to learn whether a policy it may not
//! reach exists.
//!
//! The rows span what the rule generalises over rather than the one recorded request:
//!
//! * the ID an ARN carries — ids of letters only, ids mixing letters and digits, and the
//!   FIRST id past the ones this account has issued, which is the boundary the reading turns
//!   on;
//! * whether the ARN carries the `:<version>` suffix the shape admits, since the owner of a
//!   revision is the owner of its policy;
//! * and, against them, the three answers an ARN this account issued the id of draws: the
//!   exported revision, the version the policy has not cut, and the policy it has deleted.
//!
//! Every expectation is derived from the model
//! (`smithy_query(query="operation",operation="ExportAutomatedReasoningPolicyVersion")`:
//! `policyArn` is an `@httpLabel`/`@required` `AutomatedReasoningPolicyArn` whose `@pattern`
//! admits `automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?`, and the operation
//! declares `AccessDeniedException` at `@httpError(403)` beside `ResourceNotFoundException`
//! at 404) or from the sentence this service is recorded answering, which the crate states
//! once (`crate::state::CROSS_ACCOUNT_RESOURCE_ARN`).

use serde_json::{json, Value};

use crate::automated_reasoning_policy_test_cases::create_policy;
use crate::support::{emulator, label, Emulator, Reply, ACCOUNT, REGION};

/// The sentence an ARN naming a policy of another account is refused with, spelled here so
/// this suite pins the bytes a client reads rather than reading them off the service.
const CROSS_ACCOUNT_REFUSAL: &str = "The provided resource ARN is from a different account.";

/// What the refusal of an ARN this account issued the id of but holds no policy under says.
const POLICY_NOT_FOUND: &str = "Policy does not exist";

/// What the refusal of an ARN naming a version the addressed policy has not cut says.
const VERSION_NOT_FOUND: &str = "Policy version does not exist";

/// How many characters the leading half of a minted id carries — the half that records the
/// mint ORDINAL the id was issued under, the rest being drawn from the issuing instant.
const MINT_ORDINAL_DIGITS: usize = 6;

/// The ordinal half of the FIRST id this service's mint issues, as the six base-36 digits it
/// writes there.
const FIRST_MINTED_ORDINAL: &str = "000001";

/// The ordinal half one past it: the first id this account has NOT issued once exactly one
/// policy has been created.
const SECOND_MINTED_ORDINAL: &str = "000002";

/// The `AutomatedReasoningPolicyArn` of the policy `id` names in the Region these suites
/// address, under the account this endpoint serves.
fn policy_arn(id: &str) -> String {
    format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:automated-reasoning-policy/{id}")
}

/// Export the revision `policy_arn` names.
async fn export(emu: &Emulator, policy_arn: &str) -> Reply {
    emu.call(
        "GET",
        &format!(
            "/automated-reasoning-policies/{}/export",
            label(policy_arn)
        ),
        None,
    )
    .await
}

/// The id the ARN of a policy of this account carries.
fn id_of(policy_arn: &str) -> String {
    let prefix = format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:automated-reasoning-policy/");
    policy_arn
        .strip_prefix(&prefix)
        .unwrap_or_else(|| panic!("case setup: ARN {policy_arn:?} is not under {prefix:?}"))
        .to_string()
}

/// Assert `reply` is the ownership refusal, whole: the status, the error shape and the
/// sentence a client branches on.
fn assert_refused(case: &str, reply: &Reply) {
    assert_eq!(
        reply.status, 403,
        "case {case:?}: AccessDeniedException is modelled @httpError(403), got {} {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error.as_deref(),
        Some("AccessDeniedException"),
        "case {case:?}: expected AccessDeniedException, got {:?}",
        reply.error
    );
    assert_eq!(
        reply.get("message"),
        json!(CROSS_ACCOUNT_REFUSAL),
        "case {case:?}: expected {CROSS_ACCOUNT_REFUSAL:?}, got {:?}",
        reply.body
    );
}

/// Assert `reply` is the not-found refusal carrying `message`.
fn assert_not_found(case: &str, reply: &Reply, message: &str) {
    assert_eq!(
        reply.status, 404,
        "case {case:?}: ResourceNotFoundException is modelled @httpError(404), got {} {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error.as_deref(),
        Some("ResourceNotFoundException"),
        "case {case:?}: expected ResourceNotFoundException, got {:?}",
        reply.error
    );
    assert_eq!(
        reply.get("message"),
        json!(message),
        "case {case:?}: expected {message:?}, got {:?}",
        reply.body
    );
}

#[tokio::test]
async fn an_id_this_account_never_issued_is_refused_before_the_policy_is_resolved() {
    let emu = emulator();

    // One policy of this account, so the rows below differ from a policy this account really
    // holds in the ID they carry and in nothing else.
    let held = create_policy(&emu, "an owned policy").await;
    let held_id = id_of(&held);
    assert_eq!(
        held_id.get(..MINT_ORDINAL_DIGITS),
        Some(FIRST_MINTED_ORDINAL),
        "case setup: the first policy this store mints carries the first mint ordinal, got \
         {held_id:?}"
    );

    // (case, the id the ARN carries). Every id is one the member's own `@pattern` admits
    // (`[a-z0-9]{12}`), so what the rows differ in is whether this account issued it.
    let unissued: Vec<(&str, String)> = vec![
        (
            "the first id past the ones this account has issued",
            format!("{SECOND_MINTED_ORDINAL}aaaaaa"),
        ),
        ("an id of letters only", "zzzzzzzzzzzz".to_string()),
        ("an id mixing letters and digits", "mn4qp7abc123".to_string()),
        (
            "an id whose ordinal half is the widest the form admits",
            format!("zzzzzz{}", &held_id[MINT_ORDINAL_DIGITS..]),
        ),
    ];

    for (case, id) in &unissued {
        // The same id unversioned and under the version suffix the shape admits: who owns a
        // revision is who owns its policy, so the suffix cannot change the answer.
        for (spelling, arn) in [
            ("unversioned", policy_arn(id)),
            ("the first version", format!("{}:1", policy_arn(id))),
            ("a far version", format!("{}:4096", policy_arn(id))),
        ] {
            let case = format!("{case} / {spelling}");
            let refused = export(&emu, &arn).await;
            assert_refused(&case, &refused);
            // The refusal names NOTHING of the request: not the ARN it carried, not the id
            // inside it and not the account, so it cannot be used to probe who holds what.
            let message = refused.get("message").as_str().unwrap_or_default().to_string();
            for (what, value) in [
                ("the rejected ARN", arn.clone()),
                ("the policy id", id.clone()),
                ("this account", ACCOUNT.to_string()),
            ] {
                assert!(
                    !message.contains(&value),
                    "case {case:?}: the refusal must not carry {what} ({value:?}), got \
                     {message:?}"
                );
            }
        }
    }

    // And the policy this account holds is untouched by every refused call: the export reads.
    let served = export(&emu, &held).await;
    assert_eq!(
        served.status, 200,
        "case the policy this account holds: the export must be served, got {} {:?}",
        served.status, served.body
    );
    // `policyDefinition` is this operation's `@httpPayload`, so the exported document IS the
    // body: it states the format version every definition this service holds is written in.
    assert!(
        served.body.get("version").and_then(Value::as_str).is_some(),
        "case the policy this account holds: the export reports its definition, got {:?}",
        served.body
    );
}

#[tokio::test]
async fn an_id_this_account_issued_reports_the_policy_s_own_state() {
    let emu = emulator();

    let held = create_policy(&emu, "an owned policy").await;
    let held_id = id_of(&held);

    // The exported revision: the control the rows below are read against.
    let served = export(&emu, &held).await;
    assert_eq!(
        served.status, 200,
        "case the policy's own ARN: the export must be served, got {} {:?}",
        served.status, served.body
    );

    // An id this account ISSUED, carrying another issuing instant behind the same mint
    // ordinal, names no policy the store holds — and is reported as the policy that is
    // missing rather than as one of somebody else's.
    let issued_absent = format!("{}zzzzzz", &held_id[..MINT_ORDINAL_DIGITS]);
    assert_ne!(
        issued_absent, held_id,
        "case setup: the row must name an id other than the one the store holds"
    );
    assert_not_found(
        "an id this account issued that names no policy",
        &export(&emu, &policy_arn(&issued_absent)).await,
        POLICY_NOT_FOUND,
    );

    // A version of a policy this account holds that the policy has not cut is the missing
    // VERSION, the policy itself being there.
    for version in [1, 2, 99] {
        assert_not_found(
            &format!("a version this policy has not cut ({version})"),
            &export(&emu, &format!("{held}:{version}")).await,
            VERSION_NOT_FOUND,
        );
    }

    // A policy this account issued and then DELETED is still its own: the export reports the
    // policy that is gone, not an ARN of another account.
    let deleted = emu
        .call(
            "DELETE",
            &format!("/automated-reasoning-policies/{}", label(&held)),
            None,
        )
        .await;
    assert_eq!(
        deleted.status, 202,
        "case setup: DeleteAutomatedReasoningPolicy must answer 202, got {} {:?}",
        deleted.status, deleted.body
    );
    assert_not_found(
        "the ARN of a policy this account deleted",
        &export(&emu, &held).await,
        POLICY_NOT_FOUND,
    );
}
