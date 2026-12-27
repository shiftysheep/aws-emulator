// SPDX-License-Identifier: CC0-1.0

//! The ACCOUNT field of a resource ARN a caller submits, end to end over the same
//! `MultiServiceRouter` the emulator boots (`crate::support`).
//!
//! THE RULE UNDER TEST: **a resource ARN of one of this service's own families is a name the
//! service MINTED for the account that owns the resource, so an ARN this account's endpoint
//! could not have issued — one whose 12-digit account field is not the account this endpoint
//! serves, or, on the operations recorded reading it that way, one carrying a resource id this
//! account's endpoint never issued — names a resource of SOMEBODY ELSE and is refused with the
//! modelled `AccessDeniedException` (403) and this service's own sentence for that class —
//! "The provided resource ARN is from a different account." — before the resource it names is
//! resolved at all; an ARN this account WAS issued is answered by the family's own lookup
//! instead, whether or not the resource is still there.** The refusal is therefore a property
//! of the ARN and not of whether anything is stored under it: a client can tell "this resource
//! belongs to another account and you may not reach it" from "no such resource".
//!
//! The rows span what the rule generalises over rather than the one recorded request:
//!
//! * the OPERATION, hence the layer the ARN arrives at — a read, a write, a child listing,
//!   and the tagging surface whose ARN is in the BODY rather than in the URI;
//! * the RESOURCE FAMILY whose ARN is carried
//!   (`crate::state::CROSS_ACCOUNT_READ_RESOURCE_TYPES`);
//! * the foreign ACCOUNT's digits, and the control of this account's own;
//! * whether the resource id inside the ARN is one this account's endpoint ISSUED, never
//!   issued, or issued and since deleted;
//! * and, for a resource this account really holds, the same read answered 200 under its own
//!   ARN and 403 under the identical ARN with the account field swapped.
//!
//! Every expectation is derived from the model
//! (`smithy_query(query="operation",operation="ExportAutomatedReasoningPolicyVersion,GetAutomatedReasoningPolicy,DeleteAutomatedReasoningPolicy,ListAutomatedReasoningPolicyTestCases,TagResource,GetCustomModelDeployment,DeleteCustomModelDeployment,GetAdvancedPromptOptimizationJob,StopAdvancedPromptOptimizationJob")`:
//! each binds its identifier as an `@httpLabel` (or, for the tagging surface, as a body
//! member) and declares `AccessDeniedException` at `@httpError(403)` beside
//! `ResourceNotFoundException` at 404) or from the sentence this service is recorded
//! answering, which the crate states once
//! (`crate::state::CROSS_ACCOUNT_RESOURCE_ARN`).

use serde_json::{json, Value};
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use crate::automated_reasoning_policy_test_cases::create_policy;
use crate::support::{emulator, label, Emulator, Reply, ACCOUNT, REGION};

/// The sentence a cross-account resource ARN is refused with, spelled here so this suite
/// pins the bytes a client reads rather than reading them off the service.
const CROSS_ACCOUNT_REFUSAL: &str = "The provided resource ARN is from a different account.";

/// Accounts other than the one this endpoint serves, differing in their digits so no row
/// depends on one spelling.
const FOREIGN_ACCOUNTS: &[&str] = &["999999999999", "123456789012"];

/// A resource id of the form every family below mints (`[a-z0-9]{12}`), so what differs
/// between the rows is the ACCOUNT field and nothing else.
const RESOURCE_ID: &str = "abcdef123456";

/// One operation that carries a resource ARN of this service: how it addresses `arn`.
struct Call {
    case: &'static str,
    /// The ARN resource type this call's identifier carries.
    resource_type: &'static str,
    method: &'static str,
    /// The request path and body addressing `arn`.
    request: fn(&str) -> (String, Option<Value>),
    /// Whether this operation is recorded reading WHO the ARN was issued to, so an ARN of
    /// this account carrying a resource id this endpoint never issued draws the same refusal
    /// as one of another account. Every other operation of the same family keeps the answer
    /// its own lookup gives such an ARN.
    attributes_unissued_ids: bool,
}

/// The ARN of `resource_type` that `account` holds in the Region these suites address.
fn arn(account: &str, resource_type: &str) -> String {
    format!("arn:aws:bedrock:{REGION}:{account}:{resource_type}/{RESOURCE_ID}")
}

/// Every call under test, over the three families whose account this service reads.
fn calls() -> Vec<Call> {
    vec![
        Call {
            case: "ExportAutomatedReasoningPolicyVersion",
            resource_type: "automated-reasoning-policy",
            method: "GET",
            request: |arn| {
                (
                    format!("/automated-reasoning-policies/{}/export", label(arn)),
                    None,
                )
            },
            attributes_unissued_ids: true,
        },
        Call {
            case: "GetAutomatedReasoningPolicy",
            resource_type: "automated-reasoning-policy",
            method: "GET",
            request: |arn| (format!("/automated-reasoning-policies/{}", label(arn)), None),
            attributes_unissued_ids: false,
        },
        Call {
            // A WRITE: the account is read in front of every operation, not only the reads.
            case: "DeleteAutomatedReasoningPolicy",
            resource_type: "automated-reasoning-policy",
            method: "DELETE",
            request: |arn| (format!("/automated-reasoning-policies/{}", label(arn)), None),
            attributes_unissued_ids: false,
        },
        Call {
            // A child listing, addressed by the parent's ARN.
            case: "ListAutomatedReasoningPolicyTestCases",
            resource_type: "automated-reasoning-policy",
            method: "GET",
            request: |arn| {
                (
                    format!("/automated-reasoning-policies/{}/test-cases", label(arn)),
                    None,
                )
            },
            attributes_unissued_ids: false,
        },
        Call {
            // The ARN in the BODY rather than in the URI: `TaggableResourcesArn` admits a
            // policy ARN, so the same reading applies to the member that carries it there.
            case: "TagResource",
            resource_type: "automated-reasoning-policy",
            method: "POST",
            request: |arn| {
                (
                    "/tagResource".to_string(),
                    Some(json!({
                        "resourceARN": arn,
                        "tags": [{ "key": "owner", "value": "platform" }],
                    })),
                )
            },
            attributes_unissued_ids: false,
        },
        Call {
            case: "GetCustomModelDeployment",
            resource_type: "custom-model-deployment",
            method: "GET",
            request: |arn| {
                (
                    format!(
                        "/model-customization/custom-model-deployments/{}",
                        label(arn)
                    ),
                    None,
                )
            },
            attributes_unissued_ids: true,
        },
        Call {
            case: "DeleteCustomModelDeployment",
            resource_type: "custom-model-deployment",
            method: "DELETE",
            request: |arn| {
                (
                    format!(
                        "/model-customization/custom-model-deployments/{}",
                        label(arn)
                    ),
                    None,
                )
            },
            attributes_unissued_ids: false,
        },
        Call {
            case: "GetAdvancedPromptOptimizationJob",
            resource_type: "advanced-prompt-optimization-job",
            method: "GET",
            request: |arn| {
                (
                    format!("/advanced-prompt-optimization-jobs/{}", label(arn)),
                    None,
                )
            },
            attributes_unissued_ids: true,
        },
        Call {
            case: "StopAdvancedPromptOptimizationJob",
            resource_type: "advanced-prompt-optimization-job",
            method: "POST",
            request: |arn| {
                (
                    format!("/advanced-prompt-optimization-jobs/{}/stop", label(arn)),
                    None,
                )
            },
            attributes_unissued_ids: false,
        },
    ]
}

/// Issue `call` against `arn`.
async fn issue(emu: &Emulator, call: &Call, arn: &str) -> Reply {
    let (path, body) = (call.request)(arn);
    emu.call(call.method, &path, body).await
}

/// Assert `reply` is the cross-account refusal, whole: the status, the error shape and the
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

#[tokio::test]
async fn an_arn_of_another_account_is_refused_before_the_resource_it_names_is_resolved() {
    let emu = emulator();

    for call in calls() {
        for account in FOREIGN_ACCOUNTS {
            let foreign = arn(account, call.resource_type);
            let case = format!("{} / account {account}", call.case);
            let reply = issue(&emu, &call, &foreign).await;
            assert_refused(&case, &reply);
            // The refusal names NOTHING of the request: not the ARN it carried, not either
            // account, so it cannot be used to probe who holds what.
            let message = reply.get("message").as_str().unwrap_or_default().to_string();
            for (what, value) in [
                ("the rejected ARN", foreign.clone()),
                ("the foreign account", (*account).to_string()),
                ("this account", ACCOUNT.to_string()),
                ("the resource id", RESOURCE_ID.to_string()),
            ] {
                assert!(
                    !message.contains(&value),
                    "case {case:?}: the refusal must not carry {what} ({value:?}), got \
                     {message:?}"
                );
            }
        }

        // The CONTROL, for the ARN under the account this endpoint serves whose resource id
        // nothing ever issued: an operation recorded reading WHO the ARN was issued to
        // attributes it to another account all the same — the id is not one this endpoint
        // minted — while every other operation of the same family answers its own lookup.
        let own = arn(ACCOUNT, call.resource_type);
        let case = format!("{} / this account", call.case);
        let reply = issue(&emu, &call, &own).await;
        if call.attributes_unissued_ids {
            assert_refused(&case, &reply);
            continue;
        }
        assert_ne!(
            reply.status, 403,
            "case {case:?}: an ARN of this account is not a cross-account refusal, got {} {:?}",
            reply.status, reply.body
        );
        assert_ne!(
            reply.get("message"),
            json!(CROSS_ACCOUNT_REFUSAL),
            "case {case:?}: an ARN of this account draws the family's own answer, got {:?}",
            reply.body
        );
    }
}

#[tokio::test]
async fn an_arn_this_account_was_issued_is_answered_by_the_familys_own_lookup() {
    let emu = emulator();

    // The other half of the attribution, on the operations that read it: an ARN carrying a
    // resource id this account's endpoint DID issue is this caller's to ask about, so it is
    // resolved rather than attributed — served while the resource is there, and reported as
    // the resource being gone once it is not (`crate::automated_reasoning_policy_definition_export`
    // drives the deleted half).
    let policy_arn = create_policy(&emu, "issued policy").await;
    let exported = emu
        .call(
            "GET",
            &format!(
                "/automated-reasoning-policies/{}/export",
                label(&policy_arn)
            ),
            None,
        )
        .await;
    assert_eq!(
        exported.status, 200,
        "case \"the export of a policy this account was issued\": it must be served, got {} {:?}",
        exported.status, exported.body
    );

    // And the same for a job of the second family, whose ARN this service mints on the create
    // that accepts the job.
    let created = emu
        .call(
            "POST",
            "/advanced-prompt-optimization-jobs",
            Some(json!({
                "jobName": "issued-optimization-job",
                "inputConfig": { "s3Uri": "s3://prompt-optimization-input/templates.jsonl" },
                "outputConfig": { "s3Uri": "s3://prompt-optimization-output/results/" },
                "modelConfigurations": [{ "modelId": "anthropic.claude-v2" }],
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case setup: the job create must answer 200, got {} {:?}",
        created.status, created.body
    );
    let job_arn = created.text("jobArn");
    let read = emu
        .call(
            "GET",
            &format!("/advanced-prompt-optimization-jobs/{}", label(&job_arn)),
            None,
        )
        .await;
    assert_eq!(
        read.status, 200,
        "case \"the read of a job this account was issued\": it must be served, got {} {:?}",
        read.status, read.body
    );
}

#[tokio::test]
async fn the_account_field_alone_decides_the_refusal_of_a_resource_this_account_holds() {
    let emu = emulator();
    // A policy this account really holds: its own ARN reads back, and the identical ARN with
    // the account field swapped is refused — so the 403 is about the account field and not
    // about the resource being absent.
    let policy_arn = create_policy(&emu, "cross account policy").await;
    let read = emu
        .call(
            "GET",
            &format!("/automated-reasoning-policies/{}", label(&policy_arn)),
            None,
        )
        .await;
    assert_eq!(
        read.status, 200,
        "case the policy's own ARN: the read must be served, got {} {:?}",
        read.status, read.body
    );

    for account in FOREIGN_ACCOUNTS {
        let foreign = policy_arn.replace(&format!(":{ACCOUNT}:"), &format!(":{account}:"));
        assert_ne!(
            foreign, policy_arn,
            "case account {account}: the row must swap the account field"
        );
        let case = format!("the stored policy under account {account}");
        let refused = emu
            .call(
                "GET",
                &format!("/automated-reasoning-policies/{}", label(&foreign)),
                None,
            )
            .await;
        assert_refused(&case, &refused);
        // And the policy is untouched: a refused read removes nothing.
        let again = emu
            .call(
                "GET",
                &format!("/automated-reasoning-policies/{}", label(&policy_arn)),
                None,
            )
            .await;
        assert_eq!(
            again.status, 200,
            "case {case:?}: the stored policy must still read back, got {} {:?}",
            again.status, again.body
        );
    }
}

#[tokio::test]
async fn a_family_whose_account_this_service_does_not_read_keeps_its_own_answer() {
    let emu = emulator();

    // The catalog this check is keyed by, read off the service rather than restated here.
    let read_families = bedrock::state::CROSS_ACCOUNT_READ_RESOURCE_TYPES;
    assert!(
        !read_families.contains(&"evaluation-job"),
        "the evaluation job family is not one whose account this service reads, got \
         {read_families:?}"
    );

    // An evaluation job's read is recorded answering the family's own 404 for an ARN of
    // another account, so that ARN must NOT draw the cross-account refusal.
    for account in FOREIGN_ACCOUNTS {
        let foreign = format!("arn:aws:bedrock:{REGION}:{account}:evaluation-job/{RESOURCE_ID}");
        let case = format!("an evaluation job of account {account}");
        let reply = emu
            .call("GET", &format!("/evaluation-jobs/{}", label(&foreign)), None)
            .await;
        assert_eq!(
            (reply.status, reply.error.as_deref()),
            (404, Some("ResourceNotFoundException")),
            "case {case:?}: this family answers its own lookup, got {} {:?}",
            reply.status,
            reply.body
        );
    }
}
