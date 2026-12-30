// SPDX-License-Identifier: CC0-1.0

//! The patch baseline a stack declares, read back through the LISTING of the service that owns
//! it rather than through a read addressed by its id.
//!
//! RULE: a resource a stack provisions in another service is that service's own resource, so
//! every read path that service serves reports it — its listing included — under the identifier
//! the stack published as the resource's `PhysicalResourceId`, and stops reporting it once the
//! stack that created it has released it. A resource a by-id read resolves while the owning
//! service's own listing denies it is a resource that service does not really hold: a client
//! cannot find it, narrow a listing to it, or reconcile it against what it deployed.
//!
//! `ssm_patch_estate_lifecycle.rs` holds the BY-ID half of the same rule (`GetPatchBaseline`
//! resolves the published id, and the estate derived from the registration follows from it);
//! this suite is the LISTING half, which is the path a client finds a baseline it did not
//! already know the id of by.
//!
//! The rows differ along what the rule generalises over: whether the declaration states a
//! `Name` of its own or has one generated for it, which operating system the baseline applies
//! to (including a declaration stating none, which is the modelled default), and how many
//! baselines one stack declares — each of which the listing must report separately, under its
//! own minted id.
//!
//! Every criterion the listing accepts is exercised against each row: the baseline's own name
//! as a `NAME_PREFIX`, the `OWNER` of a baseline the account created, and the
//! `OPERATING_SYSTEM` it applies to — beside one operating system it does NOT apply to, which
//! must not report it.
//!
//! Nothing here waits a fixed time: a stack operation's terminal status is a stored due
//! instant, so every deployment and teardown is LOOKED AT AGAIN until the stack settles or the
//! shared waiter's deadline passes, and no assertion is made about elapsed time.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::dynamic_references::ssm;
use crate::dynamodb_table_resources::failure_reasons;
use crate::rds_stack_resources::physical_id;
use crate::stack_lifecycle::{
    call, create_stack, is_service_assigned_id, member, router, settled_stack, xml_text,
};

/// The status a stack that deployed reports, and the one a deleted stack reports.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// The criteria a baseline listing accepts: "Supported keys for DescribePatchBaselines include
/// the following: NAME_PREFIX … OWNER … OPERATING_SYSTEM"
/// (`smithy_query(query="operation", operation="DescribePatchBaselines")`, the `Filters`
/// member).
const FILTER_NAME_PREFIX: &str = "NAME_PREFIX";
const FILTER_OWNER: &str = "OWNER";
const FILTER_OPERATING_SYSTEM: &str = "OPERATING_SYSTEM";

/// The `OWNER` of a baseline the account created itself, from that member's own sample values
/// ("OWNER Sample values: AWS | Self").
const OWNER_SELF: &str = "Self";

/// The operating system a baseline whose declaration states none applies to: "Defines the
/// operating system the patch baseline applies to. The default value is WINDOWS"
/// (`CreatePatchBaselineRequest$OperatingSystem`).
const DEFAULT_OPERATING_SYSTEM: &str = "WINDOWS";

/// One baseline a row's template declares.
struct Declared {
    /// The logical id the template declares it under.
    logical_id: &'static str,
    /// The properties the `AWS::SSM::PatchBaseline` carries.
    properties: Value,
    /// The `Name` the declaration states, or `None` for one CloudFormation generates.
    name: Option<&'static str>,
    /// The operating system the listing must report the baseline applies to.
    operating_system: &'static str,
    /// An operating system the baseline does NOT apply to, which must not report it.
    not_for: &'static str,
}

/// One row: a stack and the baselines its template declares.
struct Row {
    case: &'static str,
    stack: &'static str,
    baselines: Vec<Declared>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a baseline whose declaration names it, for Amazon Linux, registered for a \
                   patch group",
            stack: "listed-baseline-named",
            baselines: vec![Declared {
                logical_id: "Baseline",
                properties: json!({
                    "Name": "listed-baseline-named-production",
                    "OperatingSystem": "AMAZON_LINUX_2023",
                    "Description": "the production baseline",
                    "ApprovedPatches": ["kernel"],
                    "PatchGroups": ["listed-baseline-named-group"]
                }),
                name: Some("listed-baseline-named-production"),
                operating_system: "AMAZON_LINUX_2023",
                not_for: "UBUNTU",
            }],
        },
        Row {
            case: "a baseline whose declaration states neither a name nor an operating system",
            stack: "listed-baseline-generated",
            baselines: vec![Declared {
                logical_id: "Fallback",
                properties: json!({
                    "Description": "the account's fallback baseline",
                    "ApprovedPatches": ["KB5000001"]
                }),
                name: None,
                operating_system: DEFAULT_OPERATING_SYSTEM,
                not_for: "AMAZON_LINUX_2023",
            }],
        },
        Row {
            case: "two baselines of one stack, for two operating systems, one of them the \
                   default for its own",
            stack: "listed-baseline-pair",
            baselines: vec![
                Declared {
                    logical_id: "Primary",
                    properties: json!({
                        "Name": "listed-baseline-pair-ubuntu",
                        "OperatingSystem": "UBUNTU",
                        "DefaultBaseline": true,
                        "RejectedPatches": ["linux-image-generic"],
                        "ApprovalRules": {
                            "PatchRules": [{
                                "PatchFilterGroup": {
                                    "PatchFilters": [
                                        { "Key": "PRIORITY", "Values": ["required"] }
                                    ]
                                },
                                "ApproveAfterDays": 0,
                                "ComplianceLevel": "MEDIUM"
                            }]
                        }
                    }),
                    name: Some("listed-baseline-pair-ubuntu"),
                    operating_system: "UBUNTU",
                    not_for: "SUSE",
                },
                Declared {
                    logical_id: "Secondary",
                    properties: json!({
                        "Name": "listed-baseline-pair-suse",
                        "OperatingSystem": "SUSE",
                        "Description": "the SUSE baseline",
                        "ApprovedPatches": ["kernel-default"]
                    }),
                    name: Some("listed-baseline-pair-suse"),
                    operating_system: "SUSE",
                    not_for: "UBUNTU",
                },
            ],
        },
    ]
}

/// The template one row deploys.
fn template(baselines: &[Declared]) -> String {
    let mut resources = Map::new();
    for baseline in baselines {
        resources.insert(
            baseline.logical_id.to_string(),
            json!({
                "Type": "AWS::SSM::PatchBaseline",
                "Properties": baseline.properties
            }),
        );
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": Value::Object(resources)
    })
    .to_string()
}

/// The identities `DescribePatchBaselines` reports for `filters`.
async fn listed(router: &MultiServiceRouter, case: &str, filters: &Value) -> Vec<Value> {
    let body = json!({ "Filters": filters });
    let (status, answered) = ssm(router, "DescribePatchBaselines", &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribePatchBaselines {body} must answer 200, got {status} {answered}"
    );
    answered
        .get("BaselineIdentities")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The baseline ids a listing reported, in the order it reported them.
fn ids(identities: &[Value]) -> Vec<String> {
    identities
        .iter()
        .filter_map(|identity| identity.get("BaselineId").and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

/// One criterion, as the listing's filter list spells it.
fn filter(key: &str, value: &str) -> Value {
    json!([{ "Key": key, "Values": [value] }])
}

/// Deploy `template` as `stack` and assert it settled on `CREATE_COMPLETE`.
async fn deployed(router: &MultiServiceRouter, case: &str, stack: &str, template: &str) {
    let (status, created) = create_stack(router, stack, template, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack must answer 200 — the stack reports the outcome — got \
         {status} {created}"
    );
    let described = settled_stack(router, case, stack).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        settled, CREATE_COMPLETE,
        "case {case:?}: expected {CREATE_COMPLETE}, got {settled:?} with the failures {:?}",
        failure_reasons(router, stack).await
    );
}

/// Delete `stack` and assert the teardown concluded.
async fn torn_down(router: &MultiServiceRouter, case: &str, stack: &str) {
    let (status, body) = call(router, "DeleteStack", &[member("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DeleteStack must answer 200, got {status} {body}"
    );
    let described = settled_stack(router, case, stack).await;
    let reported = xml_text(&described, "StackStatus").unwrap_or_default();
    assert!(
        described.is_empty() || reported == DELETE_COMPLETE,
        "case {case:?}: expected the teardown to reach {DELETE_COMPLETE}, got {reported:?} with \
         the failures {:?}",
        failure_reasons(router, stack).await
    );
}

/// RULE: every baseline a settled stack reports is served by the owning service's own listing,
/// under the id the stack published, and is gone from it once the stack is deleted.
#[tokio::test]
async fn a_stack_created_patch_baseline_is_served_by_the_baseline_listing() {
    for row in rows() {
        let case = row.case;
        let router = router();
        deployed(&router, case, row.stack, &template(&row.baselines)).await;

        // What each declared baseline is called in the owning service, and the id the stack
        // published for it — the pair every later read is addressed by.
        let mut published: Vec<(&Declared, String, String)> = Vec::new();
        for baseline in &row.baselines {
            let baseline_id = physical_id(&router, row.stack, baseline.logical_id).await;
            assert!(
                is_service_assigned_id(&baseline_id, "pb"),
                "case {case:?}: expected {} to publish the id Systems Manager mints, got \
                 {baseline_id:?}",
                baseline.logical_id
            );

            // The UNFILTERED listing: the baseline is in it exactly once, reported with the
            // name and the operating system it really has.
            let all = listed(&router, case, &json!([])).await;
            let reported: Vec<&Value> = all
                .iter()
                .filter(|identity| {
                    identity.get("BaselineId").and_then(Value::as_str) == Some(&baseline_id)
                })
                .collect();
            assert_eq!(
                reported.len(),
                1,
                "case {case:?}: expected the listing to report {baseline_id} exactly once, got \
                 {reported:?} in {all:?}"
            );
            let identity = reported[0];
            let reported_name = identity
                .get("BaselineName")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            match baseline.name {
                Some(declared) => assert_eq!(
                    reported_name, declared,
                    "case {case:?}: expected the listing to report the declared name, got \
                     {identity:?}"
                ),
                // "<stack>-<logical id>-<unique>": the form CloudFormation generates a name in
                // for a declaration that states none.
                None => assert!(
                    reported_name.starts_with(&format!("{}-{}-", row.stack, baseline.logical_id)),
                    "case {case:?}: expected a generated name of the stack and logical id, got \
                     {identity:?}"
                ),
            }
            assert_eq!(
                identity.get("OperatingSystem").and_then(Value::as_str),
                Some(baseline.operating_system),
                "case {case:?}: expected the listing to report the baseline's operating system, \
                 got {identity:?}"
            );
            published.push((baseline, baseline_id, reported_name));
        }

        // ...and every criterion the listing accepts selects it.
        for (baseline, baseline_id, name) in &published {
            let by_name = listed(&router, case, &filter(FILTER_NAME_PREFIX, name)).await;
            assert_eq!(
                ids(&by_name),
                vec![baseline_id.clone()],
                "case {case:?}: expected the baseline's own name to select exactly it, got \
                 {by_name:?}"
            );
            let by_owner = listed(&router, case, &filter(FILTER_OWNER, OWNER_SELF)).await;
            assert!(
                ids(&by_owner).contains(baseline_id),
                "case {case:?}: expected a baseline the account created to be its own, got \
                 {by_owner:?}"
            );
            let by_system = listed(
                &router,
                case,
                &filter(FILTER_OPERATING_SYSTEM, baseline.operating_system),
            )
            .await;
            assert!(
                ids(&by_system).contains(baseline_id),
                "case {case:?}: expected {} to select {baseline_id}, got {by_system:?}",
                baseline.operating_system
            );
            let elsewhere = listed(
                &router,
                case,
                &filter(FILTER_OPERATING_SYSTEM, baseline.not_for),
            )
            .await;
            assert!(
                !ids(&elsewhere).contains(baseline_id),
                "case {case:?}: expected {} not to select {baseline_id}, got {elsewhere:?}",
                baseline.not_for
            );
        }

        // The stack releases what it created: the listing stops reporting the baseline, by its
        // name and at all.
        torn_down(&router, case, row.stack).await;
        for (_, baseline_id, name) in &published {
            let by_name = listed(&router, case, &filter(FILTER_NAME_PREFIX, name)).await;
            assert!(
                by_name.is_empty(),
                "case {case:?}: expected the deleted baseline's name to select nothing, got \
                 {by_name:?}"
            );
            let all = listed(&router, case, &json!([])).await;
            assert!(
                !ids(&all).contains(baseline_id),
                "case {case:?}: expected the listing to have released {baseline_id}, got {all:?}"
            );
        }
    }
}
