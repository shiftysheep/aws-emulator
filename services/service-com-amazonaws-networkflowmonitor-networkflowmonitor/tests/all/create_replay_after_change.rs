// SPDX-License-Identifier: CC0-1.0

//! RULE: a create's `@idempotencyToken` is answered by comparing the request
//! against the request the token is remembered as having minted its record for —
//! not against the record as it stands now. So a create retried verbatim under the
//! token that minted it is a replay, answered with the record as it stands, however
//! many legal calls have rewritten that record in between; and a token carried by a
//! create asking for something ELSE is still the modelled 409, even when what it
//! asks for happens to describe the record as it now stands.
//!
//! Every member the three creates of this service carry is mutable by a later,
//! perfectly legal call — `TagResource`/`UntagResource` rewrite `tags`, and each
//! resource's own update rewrites its resource lists — so a comparison against the
//! live record turns the exact case an `@idempotencyToken` exists for into a
//! refusal claiming the parameters differ.
//!
//! The suite drives the rule over a TABLE whose rows differ along what it
//! generalises over: which create carries the token (`CreateScope`,
//! `CreateMonitor`, `CreatePerformanceMonitor`), which member the intervening call
//! rewrote (tags, or a resource/target list), how it rewrote it (added, removed),
//! and how many calls touched the record before the retry.
//!
//! Every call goes over the service's own `restJson1` wire protocol through the one
//! harness this crate shares; the tag-plane calls are the ones `resource_tags.rs`
//! adds.

use serde_json::{json, Value};

use crate::harness::{client_token, targets, Answer, Emulator, REGION};

/// The status a successful tag mutation answers with: its output declares no
/// members, so there is no content to report.
const NO_CONTENT: u16 = 204;

/// Which create carries the token, and so which store, reader and update the row
/// drives. The rule is one rule, so every row names one of these rather than a
/// suite of its own.
#[derive(Clone, Copy, Debug)]
enum Plane {
    Scope,
    Monitor,
    PerformanceMonitor,
}

impl Plane {
    /// The success status the create's own `@http` trait names.
    fn created_status(self) -> u16 {
        match self {
            Self::PerformanceMonitor => 201,
            _ => 200,
        }
    }

    /// The member the create answers the record's ARN in.
    fn arn_member(self) -> &'static str {
        match self {
            Self::Scope => "scopeArn",
            _ => "monitorArn",
        }
    }

    /// The ARN resource type the idempotency refusal names the record by
    /// (`state::SCOPE_RESOURCE`, `state::MONITOR_RESOURCE`,
    /// `state::PERFORMANCE_MONITOR_RESOURCE`).
    fn resource_type(self) -> &'static str {
        match self {
            Self::Scope => "scope",
            Self::Monitor => "monitor",
            Self::PerformanceMonitor => "performancemonitor",
        }
    }

    /// The members BOTH the create's output and the record's reader carry, which is
    /// what a replay's own answer is held to.
    fn replayed_members(self) -> &'static [&'static str] {
        match self {
            // `CreateScopeOutput` carries no `targets`, so what a scope's replay
            // answers of the live record is its tags.
            Self::Scope => &["tags"],
            Self::Monitor => &["localResources", "remoteResources", "tags"],
            Self::PerformanceMonitor => &["targets", "tags"],
        }
    }

    /// The members of the stored record a replay must leave exactly as it found.
    fn stored_members(self) -> &'static [&'static str] {
        match self {
            Self::Scope => &["targets", "tags"],
            Self::Monitor => &["localResources", "remoteResources", "tags"],
            Self::PerformanceMonitor => &["targets", "tags"],
        }
    }

    async fn create(self, emulator: &Emulator, body: Value) -> Answer {
        match self {
            Self::Scope => emulator.create_scope(body).await,
            Self::Monitor => emulator.create_monitor(body).await,
            Self::PerformanceMonitor => emulator.create_performance_monitor(body).await,
        }
    }

    async fn read(self, emulator: &Emulator, id: &str) -> Answer {
        match self {
            Self::Scope => emulator.get_scope(id).await,
            Self::Monitor => emulator.get_monitor(id).await,
            Self::PerformanceMonitor => emulator.get_performance_monitor(id).await,
        }
    }

    async fn update(self, emulator: &Emulator, id: &str, body: Value) -> Answer {
        match self {
            Self::Scope => emulator.update_scope(id, body).await,
            Self::Monitor => emulator.update_monitor(id, body).await,
            Self::PerformanceMonitor => emulator.update_performance_monitor(id, body).await,
        }
    }

    /// The id the record is read and refused by: a `scopeId` the create minted, or
    /// the `monitorName` the request named.
    fn id_of(self, created: &Answer, request: &Value) -> String {
        match self {
            Self::Scope => created.text("scopeId"),
            _ => request["monitorName"].as_str().unwrap_or_default().to_string(),
        }
    }
}

/// One call that touches the record between the create and its verbatim retry.
#[derive(Clone, Debug)]
enum Change {
    /// `TagResource` writing the tags named.
    Tag(Value),
    /// `UntagResource` removing the keys named.
    Untag(Vec<&'static str>),
    /// The record's own update, with the body given.
    Update(Value),
}

/// One row of the table: a create, what happens to its record, and a create the
/// same token must still refuse.
struct Row {
    case: &'static str,
    plane: Plane,
    /// The create the token mints the record with — carried VERBATIM again as the
    /// retry.
    create: Value,
    /// What touches the record between the two, in order.
    changes: Vec<Change>,
    /// A DIFFERENT ask under the same token, which stays the modelled conflict.
    different: Value,
}

/// A `TargetResource` for one (account, Region) pair, as the wire carries it.
fn target(account: &str, region: &str) -> Value {
    targets(&[(account, region)])[0].clone()
}

/// A local resource of a monitor: the VPC type and an identifier of the form the
/// member documents (`smithy_query(query="shape",shape="MonitorLocalResource")`).
fn local_vpc(id: &str) -> Value {
    json!({ "type": "AWS::EC2::VPC", "identifier": format!("vpc-{id}") })
}

/// A remote resource naming a Region — one of `MonitorRemoteResourceType`'s own
/// values (`smithy_query(query="shape",shape="MonitorRemoteResourceType")`).
fn remote_region(region: &str) -> Value {
    json!({ "type": "AWS::Region", "identifier": region })
}

/// A remote resource naming an Amazon Web Services service — the `AWS::AWSService`
/// type, whose identifier is one of the service strings the shape documents
/// (`smithy_query(query="shape",shape="MonitorRemoteResource")`).
fn remote_service(service: &str) -> Value {
    json!({ "type": "AWS::AWSService", "identifier": service })
}

/// A performance monitor's target: the one target type the model declares, with an
/// ARN identifier of the modelled length (20..128).
fn performance_target(id: &str) -> Value {
    json!({
        "type": "AWS::EC2::VPC",
        "identifier": format!("arn:aws:ec2:{REGION}:123456789012:vpc/vpc-{id}"),
    })
}

/// `body` with `clientToken` set to the token seeded by `seed`.
fn with_token(body: Value, seed: u32) -> Value {
    let mut body = body;
    body["clientToken"] = json!(client_token(seed));
    body
}

fn rows() -> Vec<Row> {
    let first_pair = target("123456789012", REGION);
    let second_pair = target("210987654321", REGION);

    vec![
        Row {
            case: "a scope tagged after its create",
            plane: Plane::Scope,
            create: with_token(json!({ "targets": [first_pair.clone()] }), 410),
            changes: vec![Change::Tag(json!({ "env": "prod" }))],
            different: with_token(json!({ "targets": [second_pair.clone()] }), 410),
        },
        Row {
            case: "a scope's create tag removed by UntagResource",
            plane: Plane::Scope,
            create: with_token(
                json!({
                    "targets": [first_pair.clone(), second_pair.clone()],
                    "tags": { "env": "prod", "team": "net" },
                }),
                411,
            ),
            changes: vec![Change::Untag(vec!["env"])],
            different: with_token(
                json!({
                    "targets": [first_pair.clone(), second_pair.clone()],
                    "tags": { "env": "dev", "team": "net" },
                }),
                411,
            ),
        },
        Row {
            case: "a scope grown by UpdateScope, retried under the create's one target",
            plane: Plane::Scope,
            create: with_token(json!({ "targets": [first_pair.clone()] }), 412),
            changes: vec![Change::Update(
                json!({ "resourcesToAdd": [second_pair.clone()] }),
            )],
            // The record NOW holds both pairs, so this body describes the live
            // scope — and is still not the ask the token minted.
            different: with_token(
                json!({ "targets": [first_pair.clone(), second_pair.clone()] }),
                412,
            ),
        },
        Row {
            case: "a scope shrunk by UpdateScope and then tagged",
            plane: Plane::Scope,
            create: with_token(
                json!({ "targets": [first_pair.clone(), second_pair.clone()] }),
                413,
            ),
            changes: vec![
                Change::Update(json!({ "resourcesToDelete": [second_pair.clone()] })),
                Change::Tag(json!({ "env": "prod", "tier": "edge" })),
            ],
            different: with_token(json!({ "targets": [second_pair.clone()] }), 413),
        },
        Row {
            case: "a monitor tagged after its create",
            plane: Plane::Monitor,
            create: with_token(
                json!({
                    "monitorName": "replay-tagged",
                    "localResources": [local_vpc("1")],
                }),
                420,
            ),
            changes: vec![Change::Tag(json!({ "env": "prod" }))],
            different: with_token(
                json!({
                    "monitorName": "replay-tagged",
                    "localResources": [local_vpc("2")],
                }),
                420,
            ),
        },
        Row {
            case: "a monitor's create tags removed by UntagResource",
            plane: Plane::Monitor,
            create: with_token(
                json!({
                    "monitorName": "replay-untagged",
                    "localResources": [local_vpc("1")],
                    "remoteResources": [remote_region("us-east-2")],
                    "tags": { "env": "prod", "team": "net" },
                }),
                421,
            ),
            changes: vec![Change::Untag(vec!["env", "team"])],
            different: with_token(
                json!({
                    "monitorName": "replay-untagged",
                    "localResources": [local_vpc("1")],
                    "remoteResources": [remote_region("us-east-2")],
                }),
                421,
            ),
        },
        Row {
            case: "a monitor grown by UpdateMonitor, retried under the create's lists",
            plane: Plane::Monitor,
            create: with_token(
                json!({
                    "monitorName": "replay-grown",
                    "localResources": [local_vpc("1")],
                }),
                422,
            ),
            changes: vec![Change::Update(
                json!({ "localResourcesToAdd": [local_vpc("2")] }),
            )],
            // Describes the monitor as it now stands, which is not what the token
            // minted.
            different: with_token(
                json!({
                    "monitorName": "replay-grown",
                    "localResources": [local_vpc("1"), local_vpc("2")],
                }),
                422,
            ),
        },
        Row {
            case: "a monitor's remote list grown and then tagged",
            plane: Plane::Monitor,
            create: with_token(
                json!({
                    "monitorName": "replay-remote",
                    "localResources": [local_vpc("1"), local_vpc("2")],
                    "remoteResources": [remote_region(REGION)],
                }),
                423,
            ),
            changes: vec![
                Change::Update(json!({ "remoteResourcesToAdd": [remote_service("S3")] })),
                Change::Tag(json!({ "env": "prod" })),
            ],
            different: with_token(
                json!({
                    "monitorName": "replay-remote",
                    "localResources": [local_vpc("1")],
                    "remoteResources": [remote_region(REGION)],
                }),
                423,
            ),
        },
        Row {
            case: "a monitor shrunk by UpdateMonitor",
            plane: Plane::Monitor,
            create: with_token(
                json!({
                    "monitorName": "replay-shrunk",
                    "localResources": [local_vpc("1"), local_vpc("2")],
                    "tags": { "env": "prod" },
                }),
                424,
            ),
            changes: vec![Change::Update(
                json!({ "localResourcesToRemove": [local_vpc("2")] }),
            )],
            different: with_token(
                json!({
                    "monitorName": "replay-shrunk",
                    "localResources": [local_vpc("1"), local_vpc("2")],
                    "tags": { "env": "dev" },
                }),
                424,
            ),
        },
        Row {
            case: "a performance monitor tagged after its create",
            plane: Plane::PerformanceMonitor,
            create: with_token(
                json!({
                    "monitorName": "replay-perf-tagged",
                    "targets": [performance_target("0000000000000001")],
                }),
                430,
            ),
            changes: vec![Change::Tag(json!({ "env": "prod" }))],
            different: with_token(
                json!({
                    "monitorName": "replay-perf-tagged",
                    "targets": [performance_target("0000000000000002")],
                }),
                430,
            ),
        },
        Row {
            case: "a performance monitor's create tag removed by UntagResource",
            plane: Plane::PerformanceMonitor,
            create: with_token(
                json!({
                    "monitorName": "replay-perf-untagged",
                    "targets": [performance_target("0000000000000001")],
                    "tags": { "env": "prod" },
                }),
                431,
            ),
            changes: vec![Change::Untag(vec!["env"])],
            different: with_token(
                json!({
                    "monitorName": "replay-perf-untagged",
                    "targets": [performance_target("0000000000000001")],
                }),
                431,
            ),
        },
        Row {
            case: "a performance monitor grown by its update, retried under the create's targets",
            plane: Plane::PerformanceMonitor,
            create: with_token(
                json!({
                    "monitorName": "replay-perf-grown",
                    "targets": [performance_target("0000000000000001")],
                }),
                432,
            ),
            changes: vec![Change::Update(json!({
                "targetsToAdd": [performance_target("0000000000000002")],
            }))],
            different: with_token(
                json!({
                    "monitorName": "replay-perf-grown",
                    "targets": [
                        performance_target("0000000000000001"),
                        performance_target("0000000000000002"),
                    ],
                }),
                432,
            ),
        },
        Row {
            case: "a performance monitor shrunk by its update and then tagged",
            plane: Plane::PerformanceMonitor,
            create: with_token(
                json!({
                    "monitorName": "replay-perf-shrunk",
                    "targets": [
                        performance_target("0000000000000001"),
                        performance_target("0000000000000002"),
                    ],
                }),
                433,
            ),
            changes: vec![
                Change::Update(json!({
                    "targetsToRemove": [performance_target("0000000000000002")],
                })),
                Change::Tag(json!({ "env": "prod" })),
            ],
            different: with_token(
                json!({
                    "monitorName": "replay-perf-shrunk",
                    "targets": [performance_target("0000000000000002")],
                }),
                433,
            ),
        },
    ]
}

/// The bodies of a row, with the parent scope a monitor's create names filled in:
/// `CreateMonitor.scopeArn` is `@required` and must resolve, so a monitor row's
/// create carries the scope THIS store holds.
async fn bodies(emulator: &Emulator, row: &Row) -> (Value, Value) {
    let (mut create, mut different) = (row.create.clone(), row.different.clone());
    if matches!(row.plane, Plane::Monitor) {
        let scope_arn = emulator.scope_for_monitors().await;
        create["scopeArn"] = json!(scope_arn);
        different["scopeArn"] = json!(scope_arn);
    }
    (create, different)
}

/// Apply everything that touches the record between the create and the retry.
async fn apply_changes(emulator: &Emulator, row: &Row, arn: &str, id: &str) {
    for change in &row.changes {
        let answered = match change {
            Change::Tag(tags) => {
                let answer = emulator.tag_resource(arn, tags).await;
                assert_eq!(
                    answer.status, NO_CONTENT,
                    "case {:?}: tagging the record must be accepted, got {} with body {}",
                    row.case, answer.status, answer.body
                );
                answer
            }
            Change::Untag(keys) => {
                let answer = emulator.untag_resource(arn, keys).await;
                assert_eq!(
                    answer.status, NO_CONTENT,
                    "case {:?}: untagging the record must be accepted, got {} with body {}",
                    row.case, answer.status, answer.body
                );
                answer
            }
            Change::Update(body) => {
                let answer = row.plane.update(emulator, id, body.clone()).await;
                assert_eq!(
                    answer.status, 200,
                    "case {:?}: updating the record must be accepted, got {} with body {}",
                    row.case, answer.status, answer.body
                );
                answer
            }
        };
        assert!(
            !answered.is_error("ConflictException"),
            "case {:?}: the intervening call must not be refused, got body {}",
            row.case,
            answered.body
        );
    }
}

/// The members `names` of an answer's body, as one value to compare.
fn projection(answer: &Answer, names: &[&str]) -> Value {
    Value::Object(
        names
            .iter()
            .map(|name| ((*name).to_string(), answer.member(name).clone()))
            .collect(),
    )
}

#[tokio::test]
async fn a_verbatim_create_retry_replays_after_the_record_has_changed() {
    for row in rows() {
        // One store per row: a scope is a per-account/Region singleton, so each
        // row's scope claims the slot of its own emulator.
        let emulator = Emulator::new();
        let (create, different) = bodies(&emulator, &row).await;

        let created = row.plane.create(&emulator, create.clone()).await;
        assert_eq!(
            created.status,
            row.plane.created_status(),
            "case {:?}: the minting create must be accepted, got {} with body {}",
            row.case,
            created.status,
            created.body
        );
        let arn = created.text(row.plane.arn_member());
        let id = row.plane.id_of(&created, &create);

        apply_changes(&emulator, &row, &arn, &id).await;

        // The record as the intervening calls left it: what the replay must answer
        // with, and must leave alone.
        let changed = row.plane.read(&emulator, &id).await;
        assert_eq!(
            changed.status, 200,
            "case {:?}: the changed record must read back, got {} with body {}",
            row.case, changed.status, changed.body
        );

        // The create, byte for byte, under the token that minted the record.
        let replay = row.plane.create(&emulator, create.clone()).await;
        assert_eq!(
            replay.status,
            row.plane.created_status(),
            "case {:?}: the verbatim retry must be the idempotent replay, got {} with body {}",
            row.case,
            replay.status,
            replay.body
        );
        assert_eq!(
            replay.text(row.plane.arn_member()),
            arn,
            "case {:?}: expected the record the token minted, got {:?}",
            row.case,
            replay.text(row.plane.arn_member())
        );
        assert_eq!(
            projection(&replay, row.plane.replayed_members()),
            projection(&changed, row.plane.replayed_members()),
            "case {:?}: the replay must answer with the record as it stands, got {:?} against \
             the stored {:?}",
            row.case,
            projection(&replay, row.plane.replayed_members()),
            projection(&changed, row.plane.replayed_members())
        );

        // And it minted nothing and reverted nothing.
        let after = row.plane.read(&emulator, &id).await;
        assert_eq!(
            projection(&after, row.plane.stored_members()),
            projection(&changed, row.plane.stored_members()),
            "case {:?}: the replay must leave the record exactly as it found it, got {:?} \
             instead of {:?}",
            row.case,
            projection(&after, row.plane.stored_members()),
            projection(&changed, row.plane.stored_members())
        );

        // The token still discriminates: a DIFFERENT ask under it is the modelled
        // conflict, even when what it asks for describes the record as it now
        // stands.
        let conflict = row.plane.create(&emulator, different).await;
        assert_eq!(
            conflict.status, 409,
            "case {:?}: a different ask under the same token must be refused 409, got {} with \
             body {}",
            row.case, conflict.status, conflict.body
        );
        assert_eq!(
            conflict.class(),
            "ConflictException",
            "case {:?}: expected ConflictException, got {:?} / body {}",
            row.case,
            conflict.class(),
            conflict.body
        );
        assert_eq!(
            conflict.sentence(),
            format!(
                "the clientToken of this request already created {} {id}, with different \
                 parameters",
                row.plane.resource_type()
            ),
            "case {:?}: expected the refusal to name what the token created, got {:?}",
            row.case,
            conflict.sentence()
        );

        // The refusal changed nothing either.
        let settled = row.plane.read(&emulator, &id).await;
        assert_eq!(
            projection(&settled, row.plane.stored_members()),
            projection(&changed, row.plane.stored_members()),
            "case {:?}: the refused create must leave the record as it was, got {:?} instead \
             of {:?}",
            row.case,
            projection(&settled, row.plane.stored_members()),
            projection(&changed, row.plane.stored_members())
        );
    }
}
