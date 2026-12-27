// SPDX-License-Identifier: CC0-1.0

//! A backup plan RULE states the tags its scheduled jobs assign to every
//! recovery point they write, and those tags are held to the tag-key namespace
//! AWS keeps for itself.
//!
//! The rule under test is the service's one reading of the reserved namespace: a
//! tag key opening with the prefix AWS reserves for the tags it assigns itself
//! may not be stated by a caller, so a call asking this service to STORE one is
//! refused 400 `InvalidParameterValueException` with the fixed sentence that
//! states the rule, before anything it would create exists. It holds wherever in
//! a request the tags sit — the tags a plan's create or update puts on the plan
//! itself (`reserved_tag_keys.rs`) and the `RecoveryPointTags` of each of its
//! rules, which are the tags the plan's jobs will carry onto the points they
//! write.
//!
//! The rows differ along what the rule generalises over: the CASE of the prefix,
//! where in the key the prefix sits, where among the plan's rules the reserved
//! key sits, and whether the body is a create or an update.
//!
//! Every case drives real HTTP through the router; the harness is the shared one
//! in `vault_and_backup_job.rs`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::vault_and_backup_job::{call, create_vault, error_code, router, string_at};

/// The vault every rule in this suite targets.
const VAULT: &str = "plan-rule-vault";

/// How AWS states the tag-key rule itself — wholly fixed text, naming the
/// reserved prefix and nothing of the request.
const RESERVED_PREFIX_REFUSAL: &str =
    "Invalid tag key, tag keys must not contain reserved prefix \"aws:\"";

/// `PUT /backup/plans` — `CreateBackupPlan`'s HTTP binding.
async fn create_plan(router: &MultiServiceRouter, plan: &Value) -> (u16, Value) {
    call(
        router,
        "PUT",
        "/backup/plans",
        Some(&json!({"BackupPlan": plan}).to_string()),
    )
    .await
}

/// `POST /backup/plans/{BackupPlanId}` — `UpdateBackupPlan`'s HTTP binding.
async fn update_plan(router: &MultiServiceRouter, plan_id: &str, plan: &Value) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!("/backup/plans/{plan_id}"),
        Some(&json!({"BackupPlan": plan}).to_string()),
    )
    .await
}

/// The `BackupPlanId`s `ListBackupPlans` reports.
async fn listed_plan_ids(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, body) = call(router, "GET", "/backup/plans", None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListBackupPlans 200, got {status} {body:?}"
    );
    body["BackupPlansList"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|plan| string_at(plan, "BackupPlanId"))
        .collect()
}

/// A plan body of one rule whose `RecoveryPointTags` are `tags`.
fn plan_with_rule_tags(name: &str, tags: &Value) -> Value {
    json!({
        "BackupPlanName": name,
        "Rules": [{
            "RuleName": "daily",
            "TargetBackupVaultName": VAULT,
            "ScheduleExpression": "cron(0 5 * * ? *)",
            "RecoveryPointTags": tags,
        }],
    })
}

/// A plan body of three rules, the MIDDLE one carrying `tags`, so the rule a key
/// is stated in is not the first one walked.
fn plan_with_tags_on_the_middle_rule(name: &str, tags: &Value) -> Value {
    json!({
        "BackupPlanName": name,
        "Rules": [
            {
                "RuleName": "hourly",
                "TargetBackupVaultName": VAULT,
                "ScheduleExpression": "cron(0 * * * ? *)",
                "RecoveryPointTags": {"origin": "check"},
            },
            {
                "RuleName": "daily",
                "TargetBackupVaultName": VAULT,
                "ScheduleExpression": "cron(0 5 * * ? *)",
                "RecoveryPointTags": tags,
            },
            {
                "RuleName": "weekly",
                "TargetBackupVaultName": VAULT,
                "ScheduleExpression": "cron(0 5 ? * SAT *)",
            },
        ],
    })
}

/// The tag sets the table walks: (case, the tags a rule states, whether any key
/// in it is one AWS keeps for itself).
fn rule_tag_cases() -> Vec<(&'static str, Value, bool)> {
    vec![
        ("a key of the caller's own", json!({"origin": "check"}), false),
        (
            "a key naming aws without the colon",
            json!({"awsorigin": "check"}),
            false,
        ),
        (
            "the prefix later in the key",
            json!({"team:aws:origin": "check"}),
            false,
        ),
        ("the reserved namespace", json!({"aws:origin": "check"}), true),
        (
            "the upper-case spelling",
            json!({"AWS:origin": "check"}),
            true,
        ),
        ("a mixed-case spelling", json!({"Aws:Origin": "check"}), true),
        (
            "an AWS-assigned key",
            json!({"aws:cloudformation:stack-name": "check"}),
            true,
        ),
        (
            "a reserved key beside a legal one",
            json!({"origin": "check", "aws:assigned": "by-aws"}),
            true,
        ),
    ]
}

/// A create whose rule states a reserved recovery-point tag key is refused and
/// stores no plan; a create whose keys are the caller's own is stored and reads
/// its rule's tags back.
#[tokio::test]
async fn a_plan_rule_may_not_state_a_reserved_recovery_point_tag_key() {
    for (case, tags, reserved) in rule_tag_cases() {
        // One router per row: the row's account holds only what the row stored.
        let router = router();
        let (status, created) = create_vault(&router, VAULT, "{}").await;
        assert_eq!(
            status, 200,
            "setup {case:?}: expected CreateBackupVault 200, got {status} {created:?}"
        );

        let (status, answer) =
            create_plan(&router, &plan_with_rule_tags("tag-key-plan", &tags)).await;

        if reserved {
            assert_eq!(
                (status, error_code(&answer).as_str()),
                (400, "InvalidParameterValueException"),
                "case {case:?} ({tags}): expected 400 InvalidParameterValueException, got \
                 {status} {answer:?}"
            );
            assert_eq!(
                string_at(&answer, "Message"),
                RESERVED_PREFIX_REFUSAL,
                "case {case:?} ({tags}): expected AWS's tag-key sentence, got {answer:?}"
            );
            let plans = listed_plan_ids(&router, case).await;
            assert!(
                plans.is_empty(),
                "case {case:?}: a refused create must store no plan, got {plans:?}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?} ({tags}): expected CreateBackupPlan 200, got {status} {answer:?}"
            );
            let plan_id = string_at(&answer, "BackupPlanId");
            let (status, read) = call(
                &router,
                "GET",
                &format!("/backup/plans/{plan_id}"),
                None,
            )
            .await;
            assert_eq!(
                (status, read["BackupPlan"]["Rules"][0].get("RecoveryPointTags")),
                (200, Some(&tags)),
                "case {case:?}: expected the rule's stated tags back, got {status} {read:?}"
            );
        }
    }
}

/// The key may sit in ANY of the plan's rules: a body whose middle rule states
/// one is refused the same way, and the plan it would have stored does not exist.
#[tokio::test]
async fn a_reserved_key_in_any_rule_of_the_body_refuses_the_whole_create() {
    let router = router();
    let (status, created) = create_vault(&router, VAULT, "{}").await;
    assert_eq!(
        status, 200,
        "setup: expected CreateBackupVault 200, got {status} {created:?}"
    );

    let (status, refused) = create_plan(
        &router,
        &plan_with_tags_on_the_middle_rule("many-rule-plan", &json!({"aws:assigned": "by-aws"})),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str(), string_at(&refused, "Message")),
        (
            400,
            "InvalidParameterValueException",
            RESERVED_PREFIX_REFUSAL.to_string()
        ),
        "case \"a reserved key on the middle rule\": expected AWS's tag-key sentence, got \
         {status} {refused:?}"
    );
    let plans = listed_plan_ids(&router, "a reserved key on the middle rule").await;
    assert!(
        plans.is_empty(),
        "case \"a reserved key on the middle rule\": a refused create must store no plan, got \
         {plans:?}"
    );

    // The same body with the caller's own key on that rule is stored, so the
    // refusal is about the namespace and not about the body.
    let (status, accepted) = create_plan(
        &router,
        &plan_with_tags_on_the_middle_rule("many-rule-plan", &json!({"origin": "check"})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the same body with a legal key\": expected CreateBackupPlan 200, got {status} \
         {accepted:?}"
    );
}

/// The UPDATE that stores another version of a plan body applies the same rule,
/// and a refused update leaves the stored version it would have superseded
/// exactly as it was.
#[tokio::test]
async fn an_update_may_not_state_a_reserved_recovery_point_tag_key_either() {
    let router = router();
    let (status, created) = create_vault(&router, VAULT, "{}").await;
    assert_eq!(
        status, 200,
        "setup: expected CreateBackupVault 200, got {status} {created:?}"
    );
    let (status, plan) = create_plan(
        &router,
        &plan_with_rule_tags("updated-plan", &json!({"origin": "check"})),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: expected CreateBackupPlan 200, got {status} {plan:?}"
    );
    let plan_id = string_at(&plan, "BackupPlanId");
    let version_before = string_at(&plan, "VersionId");

    for (case, key) in [
        ("the reserved namespace", "aws:assigned"),
        ("the upper-case spelling", "AWS:assigned"),
        ("an AWS-assigned key", "aws:cloudformation:stack-name"),
    ] {
        let (status, refused) = update_plan(
            &router,
            &plan_id,
            &plan_with_rule_tags("updated-plan", &json!({key: "by-aws"})),
        )
        .await;
        assert_eq!(
            (
                status,
                error_code(&refused).as_str(),
                string_at(&refused, "Message")
            ),
            (
                400,
                "InvalidParameterValueException",
                RESERVED_PREFIX_REFUSAL.to_string()
            ),
            "case {case:?} ({key:?}): expected AWS's tag-key sentence, got {status} {refused:?}"
        );

        // Nothing was stored: the plan still reads back the version and the tags
        // its create stored.
        let (status, read) = call(&router, "GET", &format!("/backup/plans/{plan_id}"), None).await;
        assert_eq!(
            (status, string_at(&read, "VersionId")),
            (200, version_before.clone()),
            "case {case:?}: a refused update must store no version, got {status} {read:?}"
        );
        assert_eq!(
            read["BackupPlan"]["Rules"][0].get("RecoveryPointTags"),
            Some(&json!({"origin": "check"})),
            "case {case:?}: the stored rule must keep the tags its create stored, got {read:?}"
        );
    }

    // An update stating the caller's own key is stored, so the refusal is about
    // the namespace and not about the update.
    let (status, accepted) = update_plan(
        &router,
        &plan_id,
        &plan_with_rule_tags("updated-plan", &json!({"origin": "updated"})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"an update with a legal key\": expected UpdateBackupPlan 200, got {status} \
         {accepted:?}"
    );
}
