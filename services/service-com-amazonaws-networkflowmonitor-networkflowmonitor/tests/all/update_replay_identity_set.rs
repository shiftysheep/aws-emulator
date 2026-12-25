// SPDX-License-Identifier: CC0-1.0

//! What a remembered `clientToken` means when an UPDATE's resource lists are
//! retried in another order, or with a repeated entry added or dropped.
//!
//! The RULE under test: an update of this service edits every resource list it
//! names as a SET keyed by an entry's `type` + `identifier`, so two requests whose
//! lists name the same identities ask for the SAME change however they order them
//! and however often they repeat one. A retry of such a request under the
//! `clientToken` the change was applied under is therefore the replay the token
//! exists for — "If the token matches a previous request, the service ignores the
//! request without returning an error"
//! (`smithy_query(query="doc",shape="UpdatePerformanceMonitorInput",member="clientToken")`)
//! — answered with the record as it stands and applying nothing, while a token
//! reused for a DIFFERENT identity set is still refused.
//!
//! Both `@idempotent` updates of this service are driven here: `UpdateMonitor`'s
//! four resource lists and `UpdatePerformanceMonitor`'s two target lists.

use serde_json::{json, Value};

use crate::harness::{await_condition, client_token, Answer, Emulator, REGION};

/// A monitor resource list as the wire carries it: one `{type, identifier}` entry
/// per pair. The types are the ones the model declares for
/// `MonitorLocalResourceType` / `MonitorRemoteResourceType`
/// (`smithy_query(query="shape",shape="MonitorLocalResourceType,MonitorRemoteResourceType")`).
fn resources(entries: &[(&str, &str)]) -> Value {
    Value::Array(
        entries
            .iter()
            .map(|(resource_type, identifier)| {
                json!({ "type": resource_type, "identifier": identifier })
            })
            .collect(),
    )
}

/// A `PerformanceMonitorTarget` for the `index`-th VPC of a test, with the one
/// target type the model declares
/// (`smithy_query(query="shape",shape="PerformanceMonitorTargetType")`).
fn vpc_target(index: usize) -> Value {
    json!({
        "type": "AWS::EC2::VPC",
        "identifier": format!("arn:aws:ec2:{REGION}:123456789012:vpc/vpc-{index:017x}"),
    })
}

/// `body` with `clientToken` set — the token whose remembered change a retry is
/// compared against.
fn with_token(body: &Value, token: &str) -> Value {
    let mut body = body.clone();
    body.as_object_mut()
        .expect("a JSON object request body")
        .insert("clientToken".to_string(), json!(token));
    body
}

/// The sentence `UpdateMonitor` refuses a token reused for a different change with
/// (`state::field_validation` naming `clientToken`).
const UPDATE_TOKEN_MISMATCH: &str =
    "clientToken: this token already applied a different update to this monitor";

/// Look again until the monitor reports the terminal status the clock owes it, so
/// a row that compares one record against itself is not racing the lifecycle.
async fn await_monitor_active(emulator: &Emulator, name: &str, case: &str) -> Answer {
    await_condition(
        || emulator.get_monitor(name),
        |read| read.text("monitorStatus") == "ACTIVE",
        case,
    )
    .await
}

/// One retry of an update: what the monitor is brought to (`setup`), the change the
/// token applies (`first`), the request that undoes that change under NO token
/// (`undo`, so a retry that APPLIED again would be visible in the record), and the
/// `retry` naming the same identities differently.
struct ReplayRow {
    case: &'static str,
    setup: Option<Value>,
    first: Value,
    undo: Value,
    retry: Value,
}

#[tokio::test]
async fn a_retry_naming_the_same_identities_is_the_replay_the_token_exists_for() {
    let emulator = Emulator::new();
    let scope_arn = emulator.scope_for_monitors().await;

    // The rows differ along what the rule generalises over: the ORDER of a list's
    // entries, how often one entry is REPEATED, how MANY entries a list names, the
    // resource TYPES it names and WHICH of the four members carries it.
    let rows = vec![
        ReplayRow {
            case: "two remote additions named in the other order",
            setup: None,
            first: json!({
                "remoteResourcesToAdd":
                    resources(&[("AWS::AWSService", "S3"), ("AWS::Region", REGION)])
            }),
            undo: json!({
                "remoteResourcesToRemove":
                    resources(&[("AWS::AWSService", "S3"), ("AWS::Region", REGION)])
            }),
            retry: json!({
                "remoteResourcesToAdd":
                    resources(&[("AWS::Region", REGION), ("AWS::AWSService", "S3")])
            }),
        },
        ReplayRow {
            case: "a repeated remote addition retried once",
            setup: None,
            first: json!({
                "remoteResourcesToAdd": resources(&[
                    ("AWS::Region", "eu-west-1"),
                    ("AWS::Region", "eu-west-1"),
                ])
            }),
            undo: json!({
                "remoteResourcesToRemove": resources(&[("AWS::Region", "eu-west-1")])
            }),
            retry: json!({
                "remoteResourcesToAdd": resources(&[("AWS::Region", "eu-west-1")])
            }),
        },
        ReplayRow {
            case: "a single remote addition retried twice over",
            setup: None,
            first: json!({
                "remoteResourcesToAdd": resources(&[("AWS::EC2::Subnet", "subnet-remote")])
            }),
            undo: json!({
                "remoteResourcesToRemove": resources(&[("AWS::EC2::Subnet", "subnet-remote")])
            }),
            retry: json!({
                "remoteResourcesToAdd": resources(&[
                    ("AWS::EC2::Subnet", "subnet-remote"),
                    ("AWS::EC2::Subnet", "subnet-remote"),
                ])
            }),
        },
        ReplayRow {
            case: "three remote additions reversed",
            setup: None,
            first: json!({
                "remoteResourcesToAdd": resources(&[
                    ("AWS::AWSService", "SQS"),
                    ("AWS::AvailabilityZone", "us-west-2c"),
                    ("AWS::EC2::VPC", "vpc-remote"),
                ])
            }),
            undo: json!({
                "remoteResourcesToRemove": resources(&[
                    ("AWS::AWSService", "SQS"),
                    ("AWS::AvailabilityZone", "us-west-2c"),
                    ("AWS::EC2::VPC", "vpc-remote"),
                ])
            }),
            retry: json!({
                "remoteResourcesToAdd": resources(&[
                    ("AWS::EC2::VPC", "vpc-remote"),
                    ("AWS::AvailabilityZone", "us-west-2c"),
                    ("AWS::AWSService", "SQS"),
                ])
            }),
        },
        ReplayRow {
            case: "an addition list and a removal list of one request, both reordered",
            setup: Some(json!({
                "remoteResourcesToAdd": resources(&[
                    ("AWS::EC2::Subnet", "subnet-east"),
                    ("AWS::EC2::Subnet", "subnet-west"),
                ])
            })),
            first: json!({
                "remoteResourcesToRemove": resources(&[
                    ("AWS::EC2::Subnet", "subnet-east"),
                    ("AWS::EC2::Subnet", "subnet-west"),
                ]),
                "remoteResourcesToAdd": resources(&[
                    ("AWS::AWSService", "DynamoDB"),
                    ("AWS::EC2::Subnet", "subnet-paired"),
                ]),
            }),
            undo: json!({
                "remoteResourcesToAdd": resources(&[
                    ("AWS::EC2::Subnet", "subnet-east"),
                    ("AWS::EC2::Subnet", "subnet-west"),
                ]),
                "remoteResourcesToRemove": resources(&[
                    ("AWS::AWSService", "DynamoDB"),
                    ("AWS::EC2::Subnet", "subnet-paired"),
                ]),
            }),
            retry: json!({
                "remoteResourcesToRemove": resources(&[
                    ("AWS::EC2::Subnet", "subnet-west"),
                    ("AWS::EC2::Subnet", "subnet-east"),
                ]),
                "remoteResourcesToAdd": resources(&[
                    ("AWS::EC2::Subnet", "subnet-paired"),
                    ("AWS::AWSService", "DynamoDB"),
                ]),
            }),
        },
        ReplayRow {
            case: "a local addition list reordered",
            setup: None,
            first: json!({
                "localResourcesToAdd": resources(&[
                    ("AWS::EC2::Subnet", "subnet-local"),
                    ("AWS::AvailabilityZone", "us-west-2a"),
                ])
            }),
            undo: json!({
                "localResourcesToRemove": resources(&[
                    ("AWS::EC2::Subnet", "subnet-local"),
                    ("AWS::AvailabilityZone", "us-west-2a"),
                ])
            }),
            retry: json!({
                "localResourcesToAdd": resources(&[
                    ("AWS::AvailabilityZone", "us-west-2a"),
                    ("AWS::EC2::Subnet", "subnet-local"),
                ])
            }),
        },
        ReplayRow {
            case: "a local removal list reordered",
            setup: Some(json!({
                "localResourcesToAdd": resources(&[
                    ("AWS::EKS::Cluster", "cluster-1"),
                    ("AWS::Region", REGION),
                ])
            })),
            first: json!({
                "localResourcesToRemove": resources(&[
                    ("AWS::EKS::Cluster", "cluster-1"),
                    ("AWS::Region", REGION),
                ])
            }),
            undo: json!({
                "localResourcesToAdd": resources(&[
                    ("AWS::EKS::Cluster", "cluster-1"),
                    ("AWS::Region", REGION),
                ])
            }),
            retry: json!({
                "localResourcesToRemove": resources(&[
                    ("AWS::Region", REGION),
                    ("AWS::EKS::Cluster", "cluster-1"),
                ])
            }),
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let case = row.case;
        let name = format!("replay-row-{index}");
        let created = emulator
            .create_monitor(json!({
                "monitorName": name,
                "scopeArn": scope_arn,
                "localResources": resources(&[
                    ("AWS::EC2::VPC", "vpc-1"),
                    ("AWS::EC2::VPC", "vpc-2"),
                ]),
            }))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the monitor under test must be created, got {} with body {}",
            created.status, created.body
        );
        // Settled before anything is compared, so the lifecycle is not what makes
        // two reads of one record differ.
        await_monitor_active(&emulator, &name, case).await;

        if let Some(setup) = row.setup {
            let prepared = emulator.update_monitor(&name, setup).await;
            assert_eq!(
                prepared.status, 200,
                "case {case:?}: the setup update must be applied, got {} with body {}",
                prepared.status, prepared.body
            );
        }

        let token = client_token(700 + index as u32);
        let first = emulator
            .update_monitor(&name, with_token(&row.first, &token))
            .await;
        assert_eq!(
            first.status, 200,
            "case {case:?}: the first update must be applied, got {} with body {}",
            first.status, first.body
        );

        // Something else happens to the monitor between the call and its retry, so
        // the retry cannot be answered by "nothing changed anyway": a retry that was
        // APPLIED instead of recognised would be visible in the record below.
        let undone = emulator.update_monitor(&name, row.undo).await;
        assert_eq!(
            undone.status, 200,
            "case {case:?}: the intervening change must be applied, got {} with body {}",
            undone.status, undone.body
        );
        let expected = emulator.get_monitor(&name).await.body;

        let replay = emulator
            .update_monitor(&name, with_token(&row.retry, &token))
            .await;
        assert_eq!(
            replay.status, 200,
            "case {case:?}: a retry naming the identities the token already applied is the \
             replay, got {} with body {}",
            replay.status, replay.body
        );
        assert_eq!(
            replay.body, expected,
            "case {case:?}: the replay answers the record as it stands, got {} instead of \
             {expected}",
            replay.body
        );
        let read = emulator.get_monitor(&name).await.body;
        assert_eq!(
            read, expected,
            "case {case:?}: the replay applies nothing, got {read} instead of {expected}"
        );
    }
}

#[tokio::test]
async fn a_token_reused_for_another_identity_set_is_still_refused() {
    let emulator = Emulator::new();
    let scope_arn = emulator.scope_for_monitors().await;
    let name = "replay-mismatch";
    let created = emulator
        .create_monitor(json!({
            "monitorName": name,
            "scopeArn": scope_arn,
            "localResources": resources(&[("AWS::EC2::VPC", "vpc-1")]),
        }))
        .await;
    assert_eq!(
        created.status, 200,
        "the monitor under test must be created, got {} with body {}",
        created.status, created.body
    );
    await_monitor_active(&emulator, name, "the monitor under test").await;

    let token = client_token(800);
    let applied = emulator
        .update_monitor(
            name,
            json!({
                "clientToken": token,
                "remoteResourcesToAdd":
                    resources(&[("AWS::AWSService", "S3"), ("AWS::Region", REGION)]),
            }),
        )
        .await;
    assert_eq!(
        applied.status, 200,
        "the first update must be applied, got {} with body {}",
        applied.status, applied.body
    );
    let before = emulator.get_monitor(name).await.body;

    // Each row names a DIFFERENT identity set than the token applied — fewer, more,
    // another identifier, or the same identities asked of another member — so each
    // is a different ask and stays refused.
    let rows = vec![
        (
            "one of the two additions dropped",
            json!({ "remoteResourcesToAdd": resources(&[("AWS::AWSService", "S3")]) }),
        ),
        (
            "one addition more than the token applied",
            json!({
                "remoteResourcesToAdd": resources(&[
                    ("AWS::AWSService", "S3"),
                    ("AWS::Region", "us-east-2"),
                    ("AWS::Region", "eu-central-1"),
                ])
            }),
        ),
        (
            "one addition's identifier changed",
            json!({
                "remoteResourcesToAdd":
                    resources(&[("AWS::AWSService", "S3"), ("AWS::Region", "us-east-1")])
            }),
        ),
        (
            "one addition's type changed",
            json!({
                "remoteResourcesToAdd":
                    resources(&[("AWS::AWSService", "S3"), ("AWS::EC2::VPC", "us-east-2")])
            }),
        ),
        (
            "the same identities moved to the removal member",
            json!({
                "remoteResourcesToRemove":
                    resources(&[("AWS::Region", "us-east-2"), ("AWS::AWSService", "S3")])
            }),
        ),
    ];

    for (case, body) in rows {
        let refused = emulator
            .update_monitor(name, with_token(&body, &token))
            .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: a token reused for a different change is refused, got {} with \
             body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.class(),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {:?} with body {}",
            refused.class(),
            refused.body
        );
        assert_eq!(
            refused.sentence(),
            UPDATE_TOKEN_MISMATCH,
            "case {case:?}: expected {UPDATE_TOKEN_MISMATCH:?}, got {:?}",
            refused.sentence()
        );
        let after = emulator.get_monitor(name).await.body;
        assert_eq!(
            after, before,
            "case {case:?}: a refused update changes nothing, got {after} instead of {before}"
        );
    }
}

#[tokio::test]
async fn a_performance_monitor_retry_naming_the_same_targets_is_the_replay() {
    let emulator = Emulator::new();
    let name = "perf-replay";
    let created = emulator
        .create_performance_monitor(json!({
            "monitorName": name,
            "targets": json!([vpc_target(1), vpc_target(2), vpc_target(3)]),
        }))
        .await;
    assert_eq!(
        created.status, 201,
        "the monitor under test must be created, got {} with body {}",
        created.status, created.body
    );
    await_condition(
        || emulator.get_performance_monitor(name),
        |read| read.text("monitorStatus") == "ACTIVE",
        "the monitor under test",
    )
    .await;

    // (case, the change the token applies, the request that undoes it, the retry,
    // whether the retry names the identities the token applied).
    let rows = vec![
        (
            "two target additions named in the other order",
            json!({ "targetsToAdd": [vpc_target(4), vpc_target(5)] }),
            json!({ "targetsToRemove": [vpc_target(4), vpc_target(5)] }),
            json!({ "targetsToAdd": [vpc_target(5), vpc_target(4)] }),
            true,
        ),
        (
            "a repeated target addition retried once",
            json!({ "targetsToAdd": [vpc_target(6), vpc_target(6)] }),
            json!({ "targetsToRemove": [vpc_target(6)] }),
            json!({ "targetsToAdd": [vpc_target(6)] }),
            true,
        ),
        (
            // The monitor holds three targets here, so removing two leaves it
            // inside the bounds `targets` carries in the model.
            "a target removal list reordered",
            json!({ "targetsToRemove": [vpc_target(1), vpc_target(2)] }),
            json!({ "targetsToAdd": [vpc_target(1), vpc_target(2)] }),
            json!({ "targetsToRemove": [vpc_target(2), vpc_target(1)] }),
            true,
        ),
        (
            "another target under the same token",
            json!({ "targetsToAdd": [vpc_target(7)] }),
            json!({ "targetsToRemove": [vpc_target(7)] }),
            json!({ "targetsToAdd": [vpc_target(8)] }),
            false,
        ),
    ];

    for (index, (case, first, undo, retry, is_replay)) in rows.into_iter().enumerate() {
        let token = client_token(900 + index as u32);
        let applied = emulator
            .update_performance_monitor(name, with_token(&first, &token))
            .await;
        assert_eq!(
            applied.status, 200,
            "case {case:?}: the first update must be applied, got {} with body {}",
            applied.status, applied.body
        );
        let undone = emulator.update_performance_monitor(name, undo).await;
        assert_eq!(
            undone.status, 200,
            "case {case:?}: the intervening change must be applied, got {} with body {}",
            undone.status, undone.body
        );
        let expected = emulator.get_performance_monitor(name).await.body;

        let answer = emulator
            .update_performance_monitor(name, with_token(&retry, &token))
            .await;
        if is_replay {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: a retry naming the targets the token already applied is the \
                 replay, got {} with body {}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.body, expected,
                "case {case:?}: the replay answers the record as it stands, got {} instead of \
                 {expected}",
                answer.body
            );
        } else {
            assert_eq!(
                answer.status, 409,
                "case {case:?}: a token reused for a different change conflicts, got {} with \
                 body {}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.class(),
                "ConflictException",
                "case {case:?}: expected ConflictException, got {:?} with body {}",
                answer.class(),
                answer.body
            );
        }
        let read = emulator.get_performance_monitor(name).await.body;
        assert_eq!(
            read, expected,
            "case {case:?}: neither a replay nor a refusal applies anything, got {read} \
             instead of {expected}"
        );
    }
}
