// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the REGION rules of a monitor's resource lists, driven
//! over the service's own `restJson1` wire protocol through the shared harness
//! (`tests/all/harness.rs`).
//!
//! The RULE under test: a monitor measures network flows from hosts in the Region
//! it lives in, so the lists a request would leave it holding are held to the
//! constraints its members document
//! (`smithy_query(query="doc",shape="CreateMonitorInput",member="localResources"`
//! and `member="remoteResources")`) — every local resource in the monitor's own
//! Region, every remote resource in ONE Region, nothing outside the monitor's
//! Region beside a named Amazon Web Services service, and anything in another
//! Region named by the `AWS::Region` type alone. Which Region an entry belongs to
//! is read off its own `identifier` in the form the model fixes for its `type` (a
//! Region name, an Availability Zone name, the Region segment of an ARN); an
//! identifier that states no Region places the entry nowhere and is refused
//! nothing.
//!
//! Both write paths are driven here: the create on the lists it would store, and
//! the update on the lists it would leave behind, so a monitor cannot be grown
//! into a pair of lists the create could not have minted.

use serde_json::{json, Value};

use crate::harness::{await_condition, extra_region, Answer, Emulator, ACCOUNT_ID, REGION};

/// The sentence a local list naming a resource outside the monitor's Region is
/// refused with: the rule the member's own documentation states ("Be aware that
/// all local resources must belong to the current Region"), inside the envelope
/// this service words an unacceptable entry list in.
const LOCAL_ELSEWHERE: &str = "invalid input -> (invalid localResources -> (All local resources \
                               must belong to the current Region -> (for the specified local \
                               resource)))";

/// The sentence a remote list spanning two Regions is refused with ("All remote
/// resources that you specify must all belong to a single Region").
const REMOTE_TWO_REGIONS: &str = "invalid input -> (invalid remoteResources -> (All remote \
                                  resources that you specify must all belong to a single Region \
                                  -> (for the specified remote resource)))";

/// The sentence a remote list naming a service beside another Region's resource is
/// refused with ("If you specify Amazon Web Services services as remote resources,
/// any other remote resources that you specify must be in the current Region").
const REMOTE_SERVICE_ELSEWHERE: &str =
    "invalid input -> (invalid remoteResources -> (If you specify Amazon Web Services services \
     as remote resources, any other remote resources that you specify must be in the current \
     Region -> (for the specified remote resource)))";

/// The sentence a remote resource of another Region named by anything but its
/// Region is refused with ("When you specify a remote resource for another Region,
/// you can only specify the Region resource type").
const REMOTE_ELSEWHERE_NOT_REGION_TYPED: &str =
    "invalid input -> (invalid remoteResources -> (When you specify a remote resource for \
     another Region, you can only specify the Region resource type -> (for the specified \
     remote resource)))";

/// A resource list as the wire carries it: one `{type, identifier}` entry per
/// pair. The types are the ones the model declares for `MonitorLocalResourceType`
/// / `MonitorRemoteResourceType`.
fn resources(entries: &[(&str, String)]) -> Value {
    Value::Array(
        entries
            .iter()
            .map(|(resource_type, identifier)| {
                json!({ "type": resource_type, "identifier": identifier })
            })
            .collect(),
    )
}

/// A VPC ARN of `region`, the identifier form the model fixes for a VPC entry
/// ("this identifier is the VPC Amazon Resource Name (ARN)").
fn vpc_arn(region: &str) -> String {
    format!("arn:aws:ec2:{region}:{ACCOUNT_ID}:vpc/vpc-0a1b2c3d")
}

/// A subnet ARN of `region`, likewise.
fn subnet_arn(region: &str) -> String {
    format!("arn:aws:ec2:{region}:{ACCOUNT_ID}:subnet/subnet-0a1b2c3d")
}

/// An EKS cluster ARN of `region`, likewise.
fn cluster_arn(region: &str) -> String {
    format!("arn:aws:eks:{region}:{ACCOUNT_ID}:cluster/prod")
}

/// An Availability Zone name of `region` ("this identifier is the AZ name, for
/// example, us-west-2b").
fn zone(region: &str) -> String {
    format!("{region}a")
}

/// An identifier that states no Region at all: a bare resource id, the form a
/// caller naming a VPC by its id rather than by its ARN supplies.
fn bare(id: &str) -> String {
    id.to_string()
}

/// What a request of the tables below must answer with: accepted, or refused 400
/// with the sentence the broken rule is worded by.
enum Outcome {
    Accepted,
    Refused(&'static str),
}

/// One row of the create table: the lists the create names and what it answers.
struct CreateRow {
    case: &'static str,
    local: Vec<(&'static str, String)>,
    remote: Vec<(&'static str, String)>,
    outcome: Outcome,
}

/// The create table. The rows differ along WHICH list is at fault, WHICH of the
/// four documented rules it breaks, which Region-bearing identifier form states
/// the Region (a Region name, an Availability Zone name, an ARN), and whether the
/// entries state a Region at all.
fn create_rows() -> Vec<CreateRow> {
    let elsewhere = extra_region(0);
    let further = extra_region(16);
    vec![
        CreateRow {
            case: "a local list naming the Region the monitor lives in",
            local: vec![("AWS::Region", REGION.to_string())],
            remote: vec![],
            outcome: Outcome::Accepted,
        },
        CreateRow {
            case: "local resources named by an in-Region ARN and an in-Region zone",
            local: vec![
                ("AWS::EC2::Subnet", subnet_arn(REGION)),
                ("AWS::AvailabilityZone", zone(REGION)),
                ("AWS::EKS::Cluster", cluster_arn(REGION)),
            ],
            remote: vec![],
            outcome: Outcome::Accepted,
        },
        CreateRow {
            case: "identifiers that state no Region at all",
            local: vec![("AWS::EC2::VPC", bare("vpc-1"))],
            remote: vec![
                ("AWS::AWSService", bare("S3")),
                ("AWS::EC2::VPC", bare("vpc-remote")),
            ],
            outcome: Outcome::Accepted,
        },
        CreateRow {
            case: "one other Region as a remote resource, named by the Region type",
            local: vec![("AWS::EC2::VPC", bare("vpc-1"))],
            remote: vec![("AWS::Region", elsewhere.to_string())],
            outcome: Outcome::Accepted,
        },
        CreateRow {
            case: "a service beside a remote resource of the monitor's own Region",
            local: vec![("AWS::EC2::VPC", bare("vpc-1"))],
            remote: vec![
                ("AWS::AWSService", bare("DynamoDB")),
                ("AWS::Region", REGION.to_string()),
                ("AWS::AvailabilityZone", zone(REGION)),
            ],
            outcome: Outcome::Accepted,
        },
        CreateRow {
            case: "a local resource naming another Region",
            local: vec![("AWS::Region", elsewhere.to_string())],
            remote: vec![],
            outcome: Outcome::Refused(LOCAL_ELSEWHERE),
        },
        CreateRow {
            case: "a local VPC whose ARN names another Region",
            local: vec![
                ("AWS::EC2::VPC", vpc_arn(REGION)),
                ("AWS::EC2::VPC", vpc_arn(elsewhere)),
            ],
            remote: vec![],
            outcome: Outcome::Refused(LOCAL_ELSEWHERE),
        },
        CreateRow {
            case: "a local Availability Zone of another Region",
            local: vec![("AWS::AvailabilityZone", zone(elsewhere))],
            remote: vec![],
            outcome: Outcome::Refused(LOCAL_ELSEWHERE),
        },
        CreateRow {
            case: "two Regions in the remote list",
            local: vec![("AWS::EC2::VPC", bare("vpc-1"))],
            remote: vec![
                ("AWS::Region", elsewhere.to_string()),
                ("AWS::Region", further.to_string()),
            ],
            outcome: Outcome::Refused(REMOTE_TWO_REGIONS),
        },
        CreateRow {
            case: "the monitor's own Region beside another one in the remote list",
            local: vec![("AWS::EC2::VPC", bare("vpc-1"))],
            remote: vec![
                ("AWS::AvailabilityZone", zone(REGION)),
                ("AWS::Region", elsewhere.to_string()),
            ],
            outcome: Outcome::Refused(REMOTE_TWO_REGIONS),
        },
        CreateRow {
            case: "a service beside another Region in the remote list",
            local: vec![("AWS::EC2::VPC", bare("vpc-1"))],
            remote: vec![
                ("AWS::AWSService", bare("S3")),
                ("AWS::Region", elsewhere.to_string()),
            ],
            outcome: Outcome::Refused(REMOTE_SERVICE_ELSEWHERE),
        },
        CreateRow {
            case: "a remote subnet of another Region",
            local: vec![("AWS::EC2::VPC", bare("vpc-1"))],
            remote: vec![("AWS::EC2::Subnet", subnet_arn(elsewhere))],
            outcome: Outcome::Refused(REMOTE_ELSEWHERE_NOT_REGION_TYPED),
        },
        CreateRow {
            case: "a remote Availability Zone of another Region",
            local: vec![("AWS::EC2::VPC", bare("vpc-1"))],
            remote: vec![("AWS::AvailabilityZone", zone(elsewhere))],
            outcome: Outcome::Refused(REMOTE_ELSEWHERE_NOT_REGION_TYPED),
        },
        CreateRow {
            case: "another Region named both by its Region and by a VPC in it",
            local: vec![("AWS::EC2::VPC", bare("vpc-1"))],
            remote: vec![
                ("AWS::Region", elsewhere.to_string()),
                ("AWS::EC2::VPC", vpc_arn(elsewhere)),
            ],
            outcome: Outcome::Refused(REMOTE_ELSEWHERE_NOT_REGION_TYPED),
        },
    ]
}

/// Assert the modelled refusal: 400, `ValidationException`, and the sentence the
/// broken rule is worded by.
fn assert_refused(case: &str, answer: &Answer, sentence: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected 400, got {} with body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.class(),
        "ValidationException",
        "case {case:?}: expected ValidationException, got {:?} with body {}",
        answer.class(),
        answer.body
    );
    assert_eq!(
        answer.sentence(),
        sentence,
        "case {case:?}: expected {sentence:?}, got {:?}",
        answer.sentence()
    );
}

#[tokio::test]
async fn a_create_is_held_to_the_region_rules_its_resource_lists_document() {
    let emulator = Emulator::new();
    let scope_arn = emulator.scope_for_monitors().await;

    for (index, row) in create_rows().into_iter().enumerate() {
        let case = row.case;
        let name = format!("region-create-{index}");
        let local = resources(&row.local);
        let remote = resources(&row.remote);
        let created = emulator
            .create_monitor(json!({
                "monitorName": name,
                "scopeArn": scope_arn,
                "localResources": local,
                "remoteResources": remote,
            }))
            .await;

        match row.outcome {
            Outcome::Accepted => {
                assert_eq!(
                    created.status, 200,
                    "case {case:?}: expected 200, got {} with body {}",
                    created.status, created.body
                );
                // The stored record is what the create answered, read back
                // through `GetMonitor`.
                let read = emulator.get_monitor(&name).await;
                assert_eq!(
                    read.status, 200,
                    "case {case:?}: the created monitor must read back, got {} with body {}",
                    read.status, read.body
                );
                for member in ["localResources", "remoteResources"] {
                    assert_eq!(
                        read.member(member),
                        created.member(member),
                        "case {case:?}: GetMonitor reports what the create stored for \
                         {member}, got {:?} after {:?}",
                        read.member(member),
                        created.member(member)
                    );
                }
            }
            Outcome::Refused(sentence) => {
                assert_refused(case, &created, sentence);
                // A refused create stores no monitor.
                let absent = emulator.get_monitor(&name).await;
                assert_eq!(
                    absent.status, 404,
                    "case {case:?}: a refused create stores nothing, got {} with body {}",
                    absent.status, absent.body
                );
            }
        }
    }
}

/// One row of the update table: the monitor the row starts from, the update it
/// applies and what that update answers.
struct UpdateRow {
    case: &'static str,
    local: Vec<(&'static str, String)>,
    remote: Vec<(&'static str, String)>,
    update: Value,
    outcome: Outcome,
}

fn update_rows() -> Vec<UpdateRow> {
    let elsewhere = extra_region(1);
    let further = extra_region(17);
    vec![
        UpdateRow {
            case: "a local resource of another Region added",
            local: vec![("AWS::EC2::VPC", bare("vpc-1"))],
            remote: vec![],
            update: json!({
                "localResourcesToAdd": resources(&[("AWS::Region", elsewhere.to_string())])
            }),
            outcome: Outcome::Refused(LOCAL_ELSEWHERE),
        },
        UpdateRow {
            case: "a local subnet of another Region added by its ARN",
            local: vec![("AWS::EC2::VPC", bare("vpc-1"))],
            remote: vec![],
            update: json!({
                "localResourcesToAdd": resources(&[("AWS::EC2::Subnet", subnet_arn(elsewhere))])
            }),
            outcome: Outcome::Refused(LOCAL_ELSEWHERE),
        },
        UpdateRow {
            case: "a second Region added to a remote list that already names one",
            local: vec![("AWS::EC2::VPC", bare("vpc-1"))],
            remote: vec![("AWS::Region", elsewhere.to_string())],
            update: json!({
                "remoteResourcesToAdd": resources(&[("AWS::Region", further.to_string())])
            }),
            outcome: Outcome::Refused(REMOTE_TWO_REGIONS),
        },
        UpdateRow {
            case: "another Region added beside a remote service",
            local: vec![("AWS::EC2::VPC", bare("vpc-1"))],
            remote: vec![("AWS::AWSService", bare("S3"))],
            update: json!({
                "remoteResourcesToAdd": resources(&[("AWS::Region", elsewhere.to_string())])
            }),
            outcome: Outcome::Refused(REMOTE_SERVICE_ELSEWHERE),
        },
        UpdateRow {
            case: "a remote VPC of another Region added",
            local: vec![("AWS::EC2::VPC", bare("vpc-1"))],
            remote: vec![],
            update: json!({
                "remoteResourcesToAdd": resources(&[("AWS::EC2::VPC", vpc_arn(elsewhere))])
            }),
            outcome: Outcome::Refused(REMOTE_ELSEWHERE_NOT_REGION_TYPED),
        },
        UpdateRow {
            case: "one other Region added to an empty remote list",
            local: vec![("AWS::EC2::VPC", bare("vpc-1"))],
            remote: vec![],
            update: json!({
                "remoteResourcesToAdd": resources(&[("AWS::Region", elsewhere.to_string())])
            }),
            outcome: Outcome::Accepted,
        },
        UpdateRow {
            case: "an in-Region local resource added and the Region's zone removed",
            local: vec![
                ("AWS::EC2::VPC", bare("vpc-1")),
                ("AWS::AvailabilityZone", zone(REGION)),
            ],
            remote: vec![],
            update: json!({
                "localResourcesToAdd": resources(&[("AWS::EC2::Subnet", subnet_arn(REGION))]),
                "localResourcesToRemove":
                    resources(&[("AWS::AvailabilityZone", zone(REGION))]),
            }),
            outcome: Outcome::Accepted,
        },
        UpdateRow {
            case: "the Region of a one-Region remote list swapped for another",
            local: vec![("AWS::EC2::VPC", bare("vpc-1"))],
            remote: vec![("AWS::Region", elsewhere.to_string())],
            update: json!({
                "remoteResourcesToRemove": resources(&[("AWS::Region", elsewhere.to_string())]),
                "remoteResourcesToAdd": resources(&[("AWS::Region", further.to_string())]),
            }),
            outcome: Outcome::Accepted,
        },
    ]
}

#[tokio::test]
async fn an_update_cannot_grow_a_monitor_into_lists_a_create_could_not_mint() {
    let emulator = Emulator::new();
    let scope_arn = emulator.scope_for_monitors().await;

    for (index, row) in update_rows().into_iter().enumerate() {
        let case = row.case;
        let name = format!("region-update-{index}");
        let created = emulator
            .create_monitor(json!({
                "monitorName": name,
                "scopeArn": scope_arn,
                "localResources": resources(&row.local),
                "remoteResources": resources(&row.remote),
            }))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the monitor under test must be created, got {} with body {}",
            created.status, created.body
        );
        // Settled first, so the record the row compares against is not moving
        // under it.
        await_condition(
            || emulator.get_monitor(&name),
            |read| read.text("monitorStatus") == "ACTIVE",
            case,
        )
        .await;
        let before = emulator.get_monitor(&name).await.body;

        let updated = emulator.update_monitor(&name, row.update).await;
        match row.outcome {
            Outcome::Accepted => {
                assert_eq!(
                    updated.status, 200,
                    "case {case:?}: expected 200, got {} with body {}",
                    updated.status, updated.body
                );
                let read = emulator.get_monitor(&name).await;
                for member in ["localResources", "remoteResources"] {
                    assert_eq!(
                        read.member(member),
                        updated.member(member),
                        "case {case:?}: GetMonitor reports what the update stored for \
                         {member}, got {:?} after {:?}",
                        read.member(member),
                        updated.member(member)
                    );
                }
            }
            Outcome::Refused(sentence) => {
                assert_refused(case, &updated, sentence);
                // A refused update leaves the record exactly as it was.
                let after = emulator.get_monitor(&name).await.body;
                assert_eq!(
                    after, before,
                    "case {case:?}: a refused update changes nothing, got {after} instead of \
                     {before}"
                );
            }
        }
    }
}

/// The Region a monitor's lists are held against is the monitor's OWN — the Region
/// its create was made in, whose segment its ARN carries — and not the Region the
/// editing request happens to be signed for.
#[tokio::test]
async fn the_lists_are_held_against_the_monitors_own_region() {
    let emulator = Emulator::new();
    let scope_arn = emulator.scope_for_monitors().await;
    let home = extra_region(2);
    let name = "monitor-of-another-region";

    // The create is made in `home`, so the monitor lives there and its local list
    // names that Region rather than the one every other call here is signed for.
    let created = emulator
        .create_monitor_in(
            home,
            json!({
                "monitorName": name,
                "scopeArn": scope_arn,
                "localResources": resources(&[("AWS::Region", home.to_string())]),
            }),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "a monitor whose local resources name its own Region must be created, got {} with \
         body {}",
        created.status, created.body
    );

    // The same list, named in a create signed for the DEFAULT Region, is refused:
    // there the monitor would live in that Region instead.
    let refused = emulator
        .create_monitor(json!({
            "monitorName": "monitor-of-this-region",
            "scopeArn": scope_arn,
            "localResources": resources(&[("AWS::Region", home.to_string())]),
        }))
        .await;
    assert_refused(
        "the same local list in a create of another Region",
        &refused,
        LOCAL_ELSEWHERE,
    );

    // An update signed for the default Region adds a resource of the MONITOR's
    // Region: accepted, because that is the Region the monitor measures flows in.
    let grown = emulator
        .update_monitor(
            name,
            json!({
                "localResourcesToAdd": resources(&[("AWS::AvailabilityZone", zone(home))])
            }),
        )
        .await;
    assert_eq!(
        grown.status, 200,
        "an addition naming the monitor's own Region must be accepted, got {} with body {}",
        grown.status, grown.body
    );

    // And one naming the Region the REQUEST is signed for is refused.
    let rejected = emulator
        .update_monitor(
            name,
            json!({
                "localResourcesToAdd": resources(&[("AWS::Region", REGION.to_string())])
            }),
        )
        .await;
    assert_refused(
        "an addition naming the editing request's Region",
        &rejected,
        LOCAL_ELSEWHERE,
    );
}
