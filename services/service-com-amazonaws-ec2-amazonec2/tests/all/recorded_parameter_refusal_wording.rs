// SPDX-License-Identifier: CC0-1.0

//! How this service CODES and WORDS the refusal of a parameter value EC2 has its own answer
//! for, driven end to end over the wire the service speaks (`ec2Query`, through the crate's
//! shared [`super::ec2_query`] harness).
//!
//! The rule under test: a request refused for a value outside what a member publishes — the
//! value set of an enum, the length of a string, or the attribute an operation can act on —
//! carries the error CODE and the MESSAGE EC2 words for THAT PARAMETER, not the framework's
//! model-constraint code (`ValidationError`, which is no EC2 error code and which no client's
//! EC2 error handling matches) and not a sentence this service composed. Each refusal is read
//! from the one place both sides of dispatch read it, so the boundary's constraint walk and the
//! handler that resolves the same member answer one code and one wording.
//!
//! So the rows below span that class rather than one recorded request: each parameter is sent a
//! value that is another catalog's member, a published value in another case, a published value
//! with a letter added, a value past a published length, and — where the member arrives in two
//! forms — in both the structured and the flat form, over twelve operations. No row is the
//! specification.

use service_com_amazonaws_ec2_amazonec2 as ec2;

use ec2::ops::types::{
    EVENT_TYPE_VALUES, FLEET_EVENT_TYPE_VALUES, LOCK_MODE_VALUES, METRIC_TYPE_VALUES,
    MODIFY_AVAILABILITY_ZONE_OPT_IN_STATUS_VALUES, PERIOD_TYPE_VALUES, PERMISSION_GROUP_VALUES,
    STATISTIC_TYPE_VALUES,
};
use ec2::state::{
    INVALID_AMI_ATTRIBUTE_ITEM_VALUE, INVALID_OPT_IN_STATUS, INVALID_PARAMETER,
    INVALID_PARAMETER_COMBINATION, INVALID_PARAMETER_VALUE, INVALID_REQUEST,
    MAX_INSTANCE_TYPE_ENTRY_CHARS, MAX_WATERMARK_NAME_CHARS, MIN_WATERMARK_NAME_CHARS,
    NO_ATTRIBUTES_SPECIFIED, data_query_unpublished_value_message, event_type_refusal_message,
    instance_type_name_length_message, invalid_watermark_name_message, lock_mode_refusal_message,
    opt_in_status_refusal_message, permission_group_refusal_message,
};

use super::ec2_query::{call, error_code, error_message};

/// The Region every call of this suite is signed for. Every row is refused for the VALUE a
/// parameter carries, which no Region changes.
const REGION: &str = "us-east-1";

/// The code the dispatch boundary's model-constraint walk answers, which EC2 itself never
/// returns: no row of the first table may carry it.
const BOUNDARY_CONSTRAINT_CODE: &str = "ValidationError";

/// One `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One request's form parameters, as the ec2Query harness takes them.
type Params = Vec<(String, String)>;

/// One attribute-surface row: the case, the action, its form fields, the code and the sentence.
type AttributeRow = (String, &'static str, Params, &'static str, String);

/// One accepted-value row: the case, the action and its form fields.
type AcceptedRow = (String, &'static str, Params);

/// One refusal row: the case, the action, its form fields, the EC2 code and the sentence.
struct Refusal {
    case: String,
    action: &'static str,
    params: Params,
    code: &'static str,
    message: String,
}

/// A well-formed EC2 Fleet id, in the form this service mints one: nothing has to EXIST for a
/// value outside a member's own value set to be refused, and no row of this suite names a
/// resource whose resolution the service answers ahead of a parameter's value.
const FLEET_ID: &str = "fleet-0123456789abcdef0";

/// A well-formed Spot Fleet request id.
const SPOT_FLEET_REQUEST_ID: &str = "sfr-00000000-0000-0000-0000-000000000000";

/// A well-formed snapshot id.
const SNAPSHOT_ID: &str = "snap-0123456789abcdef0";

/// A well-formed AMI id.
const IMAGE_ID: &str = "ami-0123456789abcdef0";

/// A well-formed network interface id.
const NETWORK_INTERFACE_ID: &str = "eni-0123456789abcdef0";

/// A well-formed transit gateway id.
const TRANSIT_GATEWAY_ID: &str = "tgw-0123456789abcdef0";

/// A start time in the form the fleet history reads one
/// (`DescribeFleetHistoryRequest$StartTime`).
const START_TIME: &str = "2026-01-01T00:00:00Z";

/// The other end of the window a network performance read covers
/// (`GetAwsNetworkPerformanceDataRequest$EndTime`).
const END_TIME: &str = "2026-01-01T01:00:00Z";

/// The rows this suite asserts, built once so each table and its count live together.
fn refusals() -> Vec<Refusal> {
    let mut rows: Vec<Refusal> = Vec::new();

    // The TYPE of events a history is narrowed to, on both surfaces that take one: the two
    // publish different catalogs under the same member, and EC2 refuses a value outside either
    // by naming the member and the value alone.
    for event_type in ["fleet-changes", "FLEET-CHANGE", "instanceChange"] {
        rows.push(Refusal {
            case: format!("an EC2 Fleet history narrowed to {event_type:?}"),
            action: "DescribeFleetHistory",
            params: vec![
                p("FleetId", FLEET_ID),
                p("StartTime", START_TIME),
                p("EventType", event_type),
            ],
            code: INVALID_PARAMETER,
            message: event_type_refusal_message(event_type),
        });
    }
    for event_type in [FLEET_EVENT_TYPE_VALUES[0], "InstanceChange"] {
        rows.push(Refusal {
            case: format!("a Spot Fleet history narrowed to {event_type:?}"),
            action: "DescribeSpotFleetRequestHistory",
            params: vec![
                p("SpotFleetRequestId", SPOT_FLEET_REQUEST_ID),
                p("StartTime", START_TIME),
                p("EventType", event_type),
            ],
            code: INVALID_PARAMETER,
            message: event_type_refusal_message(event_type),
        });
    }

    // The MODE a snapshot is locked in: the one catalog refusal EC2 answers its generic
    // invalid-request code for, over AWS's own validation clause — whose value set it states in
    // AWS's own order rather than the order the generated catalog is sorted into.
    for lock_mode in ["complianc", LOCK_MODE_VALUES[1].to_uppercase().as_str()] {
        rows.push(Refusal {
            case: format!("a snapshot locked in mode {lock_mode:?}"),
            action: "LockSnapshot",
            params: vec![
                p("SnapshotId", SNAPSHOT_ID),
                p("LockMode", lock_mode),
                p("LockDuration", "30"),
            ],
            code: INVALID_REQUEST,
            message: lock_mode_refusal_message(lock_mode),
        });
    }

    // Whether a zone group is opted in to: a code of EC2's own over a sentence that offers the
    // statuses and echoes nothing of the request.
    for opt_in_status in [
        "opt-in",
        MODIFY_AVAILABILITY_ZONE_OPT_IN_STATUS_VALUES[1]
            .to_uppercase()
            .as_str(),
    ] {
        rows.push(Refusal {
            case: format!("a zone group asked to be {opt_in_status:?}"),
            action: "ModifyAvailabilityZoneGroup",
            params: vec![
                p("GroupName", "us-west-2-lax-1"),
                p("OptInStatus", opt_in_status),
            ],
            code: INVALID_OPT_IN_STATUS,
            message: opt_in_status_refusal_message(),
        });
    }

    // The GROUP a permission names, in the structured form the model holds to its catalog and
    // in the flat form it does not, on each attribute surface that takes one.
    for group in ["everyone", PERMISSION_GROUP_VALUES[0].to_uppercase().as_str()] {
        rows.push(Refusal {
            case: format!("a create volume permission added for the group {group:?}"),
            action: "ModifySnapshotAttribute",
            params: vec![
                p("SnapshotId", SNAPSHOT_ID),
                p("CreateVolumePermission.Add.1.Group", group),
            ],
            code: INVALID_AMI_ATTRIBUTE_ITEM_VALUE,
            message: permission_group_refusal_message(group),
        });
        rows.push(Refusal {
            case: format!("a create volume permission removed for the group {group:?}"),
            action: "ModifySnapshotAttribute",
            params: vec![
                p("SnapshotId", SNAPSHOT_ID),
                p("CreateVolumePermission.Remove.1.Group", group),
            ],
            code: INVALID_AMI_ATTRIBUTE_ITEM_VALUE,
            message: permission_group_refusal_message(group),
        });
        rows.push(Refusal {
            case: format!("a create volume permission named in the flat form for {group:?}"),
            action: "ModifySnapshotAttribute",
            params: vec![
                p("SnapshotId", SNAPSHOT_ID),
                p("Attribute", "createVolumePermission"),
                p("OperationType", "add"),
                p("UserGroup.1", group),
            ],
            code: INVALID_AMI_ATTRIBUTE_ITEM_VALUE,
            message: permission_group_refusal_message(group),
        });
        rows.push(Refusal {
            case: format!("a launch permission added for the group {group:?}"),
            action: "ModifyImageAttribute",
            params: vec![
                p("ImageId", IMAGE_ID),
                p("LaunchPermission.Add.1.Group", group),
            ],
            code: INVALID_AMI_ATTRIBUTE_ITEM_VALUE,
            message: permission_group_refusal_message(group),
        });
    }

    // One ENTRY of an AMI's instance type specification, outside the length an entry takes at
    // either end of the bound: the upper bound is the member's own, and both lists carry it.
    let too_long = "t".repeat(MAX_INSTANCE_TYPE_ENTRY_CHARS + 1);
    for list in ["SupportedInstanceType", "UnsupportedInstanceType"] {
        for entry in [too_long.clone(), String::new()] {
            rows.push(Refusal {
                case: format!(
                    "an instance type name of {} characters, in {list}",
                    entry.chars().count()
                ),
                action: "ReplaceImageInstanceTypeSpecification",
                params: vec![
                    p("ImageId", IMAGE_ID),
                    p(&format!("InstanceTypeSpecification.{list}.1"), entry),
                ],
                code: INVALID_PARAMETER,
                message: instance_type_name_length_message(MAX_INSTANCE_TYPE_ENTRY_CHARS),
            });
        }
    }

    // A watermark NAME outside the one rule its member publishes: its modelled length, either
    // end, and the characters it documents — one sentence for the whole rule.
    for watermark_name in [
        "a".repeat(MIN_WATERMARK_NAME_CHARS - 1),
        "a".repeat(MAX_WATERMARK_NAME_CHARS + 1),
        "approved,ami".to_string(),
    ] {
        rows.push(Refusal {
            case: format!(
                "a watermark named with {} characters",
                watermark_name.chars().count()
            ),
            action: "AttachImageWatermark",
            params: vec![
                p("ImageId", IMAGE_ID),
                p("WatermarkName", watermark_name.clone()),
            ],
            code: INVALID_PARAMETER,
            message: invalid_watermark_name_message(),
        });
    }

    // A value outside the value set a NETWORK PERFORMANCE data query's own members publish:
    // this READ words that refusal in its own sentence, where the subscription surface beside
    // it words another, so each is a fact of the surface the member sits on.
    for (member, value, published) in [
        ("Metric", "aggregate-throughput", METRIC_TYPE_VALUES),
        ("Metric", "Aggregate-Latency", METRIC_TYPE_VALUES),
        ("Statistic", METRIC_TYPE_VALUES[0], STATISTIC_TYPE_VALUES),
    ] {
        // One well-formed query with the member under test REPLACED, so the request states each
        // member once: a parameter list is read by key, and a key sent twice is one parameter.
        let query: Vec<(String, String)> = [
            ("Id", "one"),
            ("Source", "us-east-1"),
            ("Destination", "eu-west-1"),
            ("Metric", METRIC_TYPE_VALUES[0]),
            ("Statistic", STATISTIC_TYPE_VALUES[0]),
            ("Period", PERIOD_TYPE_VALUES[1]),
        ]
        .into_iter()
        .map(|(named, well_formed)| {
            let stated = if named == member { value } else { well_formed };
            p(&format!("DataQuery.1.{named}"), stated)
        })
        .collect();
        let mut params = vec![p("StartTime", START_TIME), p("EndTime", END_TIME)];
        params.extend(query);
        rows.push(Refusal {
            case: format!("a data query asking for the {member} {value:?}"),
            action: "GetAwsNetworkPerformanceData",
            params,
            code: INVALID_PARAMETER,
            message: data_query_unpublished_value_message(
                &member.to_lowercase(),
                value,
                published,
            ),
        });
    }

    // The ENCRYPTION SUPPORT a transit gateway's options name: the one refusal of this class
    // EC2 answers its own code for over AWS's own clause, so only the code is this service's.
    for encryption_support in ["enabled", "ENABLE"] {
        rows.push(Refusal {
            case: format!("a transit gateway asked for encryption support {encryption_support:?}"),
            action: "ModifyTransitGateway",
            params: vec![
                p("TransitGatewayId", TRANSIT_GATEWAY_ID),
                p("Options.EncryptionSupport", encryption_support),
            ],
            code: INVALID_PARAMETER_VALUE,
            message: String::new(),
        });
    }

    rows
}

/// Every parameter above is refused with EC2's own code and EC2's own sentence for it.
#[tokio::test]
async fn a_refused_parameter_carries_ec2s_own_code_and_sentence() {
    let (router, _engine) = super::ec2_query::emulator();
    let rows = refusals();
    assert!(
        rows.len() >= 25,
        "the table must span the class, got {} rows",
        rows.len()
    );

    for row in &rows {
        let (status, body) = call(&router, REGION, row.action, &row.params).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected HTTP 400 from {}, got {status} with body {body}",
            row.case, row.action
        );
        let code = error_code(&body);
        assert_eq!(
            code, row.code,
            "case {:?}: expected the code {:?} from {}, got {code:?} in {body}",
            row.case, row.code, row.action
        );
        // A refusal whose SENTENCE is AWS's own clause rather than EC2's words carries no
        // expected message here: what this service states for it is the code alone.
        if row.message.is_empty() {
            continue;
        }
        let message = error_message(&body);
        assert_eq!(
            message, row.message,
            "case {:?}: expected the sentence {:?} from {}, got {message:?}",
            row.case, row.message, row.action
        );
    }
}

/// None of those refusals carries the boundary's model-constraint code, which is no EC2 code —
/// the other half of the rule, asserted separately so a row that regained it fails here whatever
/// its own code happens to be.
#[tokio::test]
async fn no_refused_parameter_carries_the_model_constraint_code() {
    let (router, _engine) = super::ec2_query::emulator();

    for row in &refusals() {
        let (_status, body) = call(&router, REGION, row.action, &row.params).await;
        let code = error_code(&body);
        assert_ne!(
            code, BOUNDARY_CONSTRAINT_CODE,
            "case {:?}: the boundary's model-constraint code is no EC2 code, got body {body}",
            row.case
        );
    }
}

/// The two ATTRIBUTE surfaces this rule reaches through their own handlers: a snapshot
/// attribute read asked for an attribute it cannot report answers the generic invalid-request
/// refusal, which discloses no reason, and an interface attribute read that names no attribute
/// at all answers the parameter-combination refusal rather than a missing parameter — the
/// member being optional, the request named the resource without saying what to report.
#[tokio::test]
async fn an_attribute_surface_answers_the_refusal_its_own_surface_words() {
    let (router, _engine) = super::ec2_query::emulator();

    // (case, the action, its form fields, the code, the sentence)
    let rows: Vec<AttributeRow> = vec![
        (
            "a snapshot attribute read of an attribute of another resource".to_string(),
            "DescribeSnapshotAttribute",
            vec![p("SnapshotId", SNAPSHOT_ID), p("Attribute", "kernel")],
            INVALID_REQUEST,
            "The request received was invalid.".to_string(),
        ),
        (
            "a snapshot attribute read of a published attribute in another case".to_string(),
            "DescribeSnapshotAttribute",
            vec![
                p("SnapshotId", SNAPSHOT_ID),
                p("Attribute", "CreateVolumePermission"),
            ],
            INVALID_REQUEST,
            "The request received was invalid.".to_string(),
        ),
        (
            "a snapshot attribute read whose attribute arrives empty".to_string(),
            "DescribeSnapshotAttribute",
            vec![p("SnapshotId", SNAPSHOT_ID), p("Attribute", "")],
            INVALID_REQUEST,
            "The request received was invalid.".to_string(),
        ),
        (
            "an interface attribute read that names no attribute".to_string(),
            "DescribeNetworkInterfaceAttribute",
            vec![p("NetworkInterfaceId", NETWORK_INTERFACE_ID)],
            INVALID_PARAMETER_COMBINATION,
            NO_ATTRIBUTES_SPECIFIED.to_string(),
        ),
    ];

    for (case, action, params, expected_code, expected_message) in &rows {
        let (status, body) = call(&router, REGION, action, params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 from {action}, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, *expected_code,
            "case {case:?}: expected the code {expected_code:?}, got {code:?} in {body}"
        );
        let message = error_message(&body);
        assert_eq!(
            message, *expected_message,
            "case {case:?}: expected the sentence {expected_message:?}, got {message:?}"
        );
    }
}

/// The other half of every rule above: a value the member DOES publish is not refused for its
/// value at all, so the refusals are the value's doing rather than a parameter this service
/// never accepts.
///
/// Each row names no resource that exists, so what a published value earns is the resolution of
/// the resource the request names — never one of the parameter refusals above.
#[tokio::test]
async fn a_published_value_is_not_refused_for_its_value() {
    let (router, _engine) = super::ec2_query::emulator();

    // (case, the action, its form fields) — one per parameter the table above refuses, each
    // carrying a value read off the generated catalog or inside the published bound.
    let rows: Vec<AcceptedRow> = vec![
        (
            format!("the fleet history event type {:?}", FLEET_EVENT_TYPE_VALUES[0]),
            "DescribeFleetHistory",
            vec![
                p("FleetId", FLEET_ID),
                p("StartTime", START_TIME),
                p("EventType", FLEET_EVENT_TYPE_VALUES[0]),
            ],
        ),
        (
            format!("the Spot Fleet history event type {:?}", EVENT_TYPE_VALUES[0]),
            "DescribeSpotFleetRequestHistory",
            vec![
                p("SpotFleetRequestId", SPOT_FLEET_REQUEST_ID),
                p("StartTime", START_TIME),
                p("EventType", EVENT_TYPE_VALUES[0]),
            ],
        ),
        (
            format!("the lock mode {:?}", LOCK_MODE_VALUES[0]),
            "LockSnapshot",
            vec![
                p("SnapshotId", SNAPSHOT_ID),
                p("LockMode", LOCK_MODE_VALUES[0]),
                p("LockDuration", "30"),
            ],
        ),
        (
            format!("the permission group {:?}", PERMISSION_GROUP_VALUES[0]),
            "ModifySnapshotAttribute",
            vec![
                p("SnapshotId", SNAPSHOT_ID),
                p("CreateVolumePermission.Add.1.Group", PERMISSION_GROUP_VALUES[0]),
            ],
        ),
        (
            format!("a watermark named with {MIN_WATERMARK_NAME_CHARS} characters"),
            "AttachImageWatermark",
            vec![
                p("ImageId", IMAGE_ID),
                p("WatermarkName", "a".repeat(MIN_WATERMARK_NAME_CHARS)),
            ],
        ),
        (
            format!("an instance type name of {MAX_INSTANCE_TYPE_ENTRY_CHARS} characters"),
            "ReplaceImageInstanceTypeSpecification",
            vec![
                p("ImageId", IMAGE_ID),
                p(
                    "InstanceTypeSpecification.SupportedInstanceType.1",
                    "t".repeat(MAX_INSTANCE_TYPE_ENTRY_CHARS),
                ),
            ],
        ),
        (
            "the published snapshot attribute".to_string(),
            "DescribeSnapshotAttribute",
            vec![
                p("SnapshotId", SNAPSHOT_ID),
                p("Attribute", "createVolumePermission"),
            ],
        ),
        (
            "the published interface attribute".to_string(),
            "DescribeNetworkInterfaceAttribute",
            vec![
                p("NetworkInterfaceId", NETWORK_INTERFACE_ID),
                p("Attribute", "description"),
            ],
        ),
    ];

    // The codes the rows above are refused with, none of which a request carrying a published
    // value may earn: what it earns instead is its resource's own resolution.
    let parameter_codes = [
        INVALID_PARAMETER,
        INVALID_PARAMETER_VALUE,
        INVALID_PARAMETER_COMBINATION,
        INVALID_OPT_IN_STATUS,
        INVALID_AMI_ATTRIBUTE_ITEM_VALUE,
        INVALID_REQUEST,
        BOUNDARY_CONSTRAINT_CODE,
    ];

    for (case, action, params) in &rows {
        let (status, body) = call(&router, REGION, action, params).await;
        if status == 200 {
            continue;
        }
        let code = error_code(&body);
        assert!(
            !parameter_codes.contains(&code.as_str()),
            "case {case:?}: a value the member publishes must not be refused for its value, \
             got {code:?} from {action} in {body}"
        );
    }
}
