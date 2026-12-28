// SPDX-License-Identifier: CC0-1.0

//! The sentence a value outside a modelled enumerated type is refused with.
//!
//! RULE under test: a request member whose value is not one of the values its enumerated
//! type declares is refused with `400 ValidationException` whose clause states the
//! requirement on the MEMBER — that it hold a valid value of its type — with only the value
//! the request carried and the member's dotted path substituted, and nothing of the values
//! the type admits. Everything else about the refusal is the framework's: the
//! `N validation error(s) detected: ` envelope, the member path (a list element's 1-based
//! position and its collection step included), the quoted value, and every requirement of
//! every OTHER constraint class.
//!
//! The rows span what the rule generalises over rather than one recorded call: which
//! enumerated type the member targets (two to nine declared values), where the request
//! carries the member (a top-level body member, a member nested in a structure, a member of
//! a structure inside a list, at each position of that list), the form of the value sent (a
//! value the type never had, a declared value in the wrong case, the empty string), how many
//! members of one request are wrong, and whether another constraint class is broken beside
//! the enumerated one.

use serde_json::{json, Value};

use crate::harness::{Emulator, Reply};

// ---------------------------------------------------------------------------
// The modelled value sets, as the model declares them. Written out here rather than read
// off the crate, so this suite pins the refusal against the model and not against itself —
// and so the assertion that no clause publishes a declared value has the whole set to check.
// ---------------------------------------------------------------------------

/// `com.amazonaws.efs#TransitionToArchiveRules`, from
/// `smithy_query(query="shape",shape="TransitionToArchiveRules")`.
const TRANSITION_TO_ARCHIVE_VALUES: &[&str] = &[
    "AFTER_1_DAY",
    "AFTER_7_DAYS",
    "AFTER_14_DAYS",
    "AFTER_30_DAYS",
    "AFTER_60_DAYS",
    "AFTER_90_DAYS",
    "AFTER_180_DAYS",
    "AFTER_270_DAYS",
    "AFTER_365_DAYS",
];

/// `com.amazonaws.efs#TransitionToIARules`, from
/// `smithy_query(query="shape",shape="TransitionToIARules")`.
const TRANSITION_TO_IA_VALUES: &[&str] = &[
    "AFTER_7_DAYS",
    "AFTER_14_DAYS",
    "AFTER_30_DAYS",
    "AFTER_60_DAYS",
    "AFTER_90_DAYS",
    "AFTER_1_DAY",
    "AFTER_180_DAYS",
    "AFTER_270_DAYS",
    "AFTER_365_DAYS",
];

/// `com.amazonaws.efs#TransitionToPrimaryStorageClassRules`, from
/// `smithy_query(query="shape",shape="TransitionToPrimaryStorageClassRules")` — the
/// single-value end of the range this rule spans.
const TRANSITION_TO_PRIMARY_VALUES: &[&str] = &["AFTER_1_ACCESS"];

/// `com.amazonaws.efs#Status`, the type `BackupPolicy$Status` targets, from
/// `smithy_query(query="shape",shape="Status")`.
const BACKUP_POLICY_STATUS_VALUES: &[&str] = &["ENABLED", "ENABLING", "DISABLED", "DISABLING"];

/// `com.amazonaws.efs#PerformanceMode`, from
/// `smithy_query(query="shape",shape="PerformanceMode")`.
const PERFORMANCE_MODE_VALUES: &[&str] = &["generalPurpose", "maxIO"];

/// `com.amazonaws.efs#ThroughputMode`, from
/// `smithy_query(query="shape",shape="ThroughputMode")`.
const THROUGHPUT_MODE_VALUES: &[&str] = &["bursting", "provisioned", "elastic"];

/// `com.amazonaws.efs#ReplicationOverwriteProtection`, from
/// `smithy_query(query="shape",shape="ReplicationOverwriteProtection")`.
const REPLICATION_OVERWRITE_PROTECTION_VALUES: &[&str] = &["ENABLED", "DISABLED", "REPLICATING"];

/// `com.amazonaws.efs#ResourceIdType`, from
/// `smithy_query(query="shape",shape="ResourceIdType")`.
const RESOURCE_ID_TYPE_VALUES: &[&str] = &["LONG_ID", "SHORT_ID"];

// ---------------------------------------------------------------------------
// The sentence.
// ---------------------------------------------------------------------------

/// The requirement every clause about an enumerated type states, whatever member carries the
/// value and whatever values its type declares.
const ENUM_REQUIREMENT: &str = "Member must be a valid enum value";

/// The clause the emulator must never state: the one that publishes the model's value set.
const LISTING_MARKER: &str = "enum value set:";

/// One clause of the sentence: the value the caller submitted, the member path it sat at, and
/// the requirement it failed.
fn clause(member_path: &str, value: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{member_path}' failed to satisfy constraint: {requirement}")
}

/// The clause an enumerated type's violation earns.
fn enum_clause(member_path: &str, value: &str) -> String {
    clause(member_path, value, ENUM_REQUIREMENT)
}

/// The whole sentence over one or more clauses, inflected as the framework inflects it.
fn envelope(clauses: &[String]) -> String {
    match clauses {
        [only] => format!("1 validation error detected: {only}"),
        many => format!(
            "{} validation errors detected: {}",
            many.len(),
            many.join("; ")
        ),
    }
}

/// The sentence one refusal states, out of whichever of the two spellings of the message
/// member this service's error document carries it under.
fn stated_message(reply: &Reply) -> &str {
    reply
        .body
        .get("message")
        .or_else(|| reply.body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// A file-system id inside `FileSystemId`'s modelled expression and bounds, so a request
/// addressed by one earns no clause of its own: an enumerated type's value is measured before
/// the file system is looked up, so no row below has to create one.
const ADDRESSED_FILE_SYSTEM: &str = "fs-00000000000000000";

// ---------------------------------------------------------------------------
// The bindings this suite drives, beyond the harness's own.
// ---------------------------------------------------------------------------

/// `PUT /2015-02-01/file-systems/{FileSystemId}/lifecycle-configuration`.
async fn put_lifecycle_configuration(efs: &Emulator, policies: Value) -> Reply {
    efs.send(
        "PUT",
        &format!("/2015-02-01/file-systems/{ADDRESSED_FILE_SYSTEM}/lifecycle-configuration"),
        Some(json!({ "LifecyclePolicies": policies })),
    )
    .await
}

/// `PUT /2015-02-01/account-preferences`.
async fn put_account_preferences(efs: &Emulator, body: Value) -> Reply {
    efs.send("PUT", "/2015-02-01/account-preferences", Some(body))
        .await
}

/// `PUT /2015-02-01/file-systems/{FileSystemId}`.
async fn update_file_system(efs: &Emulator, body: Value) -> Reply {
    efs.send(
        "PUT",
        &format!("/2015-02-01/file-systems/{ADDRESSED_FILE_SYSTEM}"),
        Some(body),
    )
    .await
}

/// One row: the request, the clauses it must be refused with, and the value sets no clause of
/// it may publish.
struct Row {
    case: &'static str,
    reply: Reply,
    clauses: Vec<String>,
    declared: Vec<&'static [&'static str]>,
}

/// Assert `row` is refused with exactly the clauses it expects and publishes none of the
/// values its types declare.
fn assert_refused(row: &Row) {
    let Row {
        case,
        reply,
        clauses,
        declared,
    } = row;
    assert_eq!(
        (reply.status, reply.error_type.as_deref()),
        (400, Some("ValidationException")),
        "case {case:?}: expected a 400 ValidationException, got {} {:?}",
        reply.status,
        reply.body
    );
    let expected = envelope(clauses);
    let stated = stated_message(reply);
    assert_eq!(
        stated, expected,
        "case {case:?}: expected the refusal {expected:?}, got {stated:?}"
    );
    assert!(
        !stated.contains(LISTING_MARKER),
        "case {case:?}: the refusal must not state the model's value set, got {stated:?}"
    );
    for set in declared {
        for value in *set {
            assert!(
                !stated.contains(value),
                "case {case:?}: the refusal must not publish the admissible value {value:?}, \
                 got {stated:?}"
            );
        }
    }
}

/// RULE: a member outside its enumerated type is refused with the requirement on the member
/// and nothing of the type's values — wherever the request carries that member and whatever
/// form the value took.
#[tokio::test]
async fn a_value_outside_an_enumerated_type_states_the_requirement_and_not_the_set() {
    let efs = Emulator::new();
    let mut rows: Vec<Row> = Vec::new();

    // A member of a structure inside a LIST, at each position the list admits
    // (`LifecyclePolicies` is `@length` 0..3), and over each of the three transitions one
    // policy can name — so the member path's 1-based position and collection step are pinned
    // at the ends and the middle of the list rather than at the one position a call used.
    rows.push(Row {
        case: "a list element's nested member, at the first position",
        reply: put_lifecycle_configuration(
            &efs,
            json!([{ "TransitionToIA": "AFTER_2_DAYS" }]),
        )
        .await,
        clauses: vec![enum_clause(
            "lifecyclePolicies.1.member.transitionToIA",
            "AFTER_2_DAYS",
        )],
        declared: vec![TRANSITION_TO_IA_VALUES],
    });
    rows.push(Row {
        case: "a list element's nested member, at the second of three positions",
        reply: put_lifecycle_configuration(
            &efs,
            json!([
                { "TransitionToIA": "AFTER_7_DAYS" },
                { "TransitionToArchive": "AFTER_45_DAYS" },
                { "TransitionToPrimaryStorageClass": "AFTER_1_ACCESS" },
            ]),
        )
        .await,
        clauses: vec![enum_clause(
            "lifecyclePolicies.2.member.transitionToArchive",
            "AFTER_45_DAYS",
        )],
        declared: vec![TRANSITION_TO_ARCHIVE_VALUES],
    });
    rows.push(Row {
        case: "a list element's nested member of a single-value type, at the last position",
        reply: put_lifecycle_configuration(
            &efs,
            json!([
                { "TransitionToIA": "AFTER_7_DAYS" },
                { "TransitionToArchive": "AFTER_90_DAYS" },
                { "TransitionToPrimaryStorageClass": "AFTER_2_ACCESSES" },
            ]),
        )
        .await,
        clauses: vec![enum_clause(
            "lifecyclePolicies.3.member.transitionToPrimaryStorageClass",
            "AFTER_2_ACCESSES",
        )],
        declared: vec![TRANSITION_TO_PRIMARY_VALUES],
    });

    // A member nested in a STRUCTURE the body carries, over three forms of the value: one the
    // type never had, a declared value in the wrong case, and the empty string.
    for (case, status) in [
        ("a nested structure member, a value the type never had", "PAUSED"),
        ("a nested structure member, a declared value in the wrong case", "enabled"),
        ("a nested structure member, the empty string", ""),
    ] {
        rows.push(Row {
            case,
            reply: efs
                .put_backup_policy(
                    ADDRESSED_FILE_SYSTEM,
                    json!({ "BackupPolicy": { "Status": status } }),
                )
                .await,
            clauses: vec![enum_clause("backupPolicy.status", status)],
            declared: vec![BACKUP_POLICY_STATUS_VALUES],
        });
    }

    // A TOP-LEVEL member of the body, on three operations, so the rule is not one operation's.
    rows.push(Row {
        case: "a top-level body member, on a create",
        reply: efs
            .create_file_system(json!({
                "CreationToken": "enum-wording-performance-mode",
                "PerformanceMode": "turbo",
            }))
            .await,
        clauses: vec![enum_clause("performanceMode", "turbo")],
        declared: vec![PERFORMANCE_MODE_VALUES],
    });
    rows.push(Row {
        case: "a top-level body member, on an update addressed by a label",
        reply: update_file_system(&efs, json!({ "ThroughputMode": "unlimited" })).await,
        clauses: vec![enum_clause("throughputMode", "unlimited")],
        declared: vec![THROUGHPUT_MODE_VALUES],
    });
    rows.push(Row {
        case: "a top-level body member, on a protection update",
        reply: efs
            .update_file_system_protection(
                ADDRESSED_FILE_SYSTEM,
                json!({ "ReplicationOverwriteProtection": "PARTIAL" }),
            )
            .await,
        clauses: vec![enum_clause("replicationOverwriteProtection", "PARTIAL")],
        declared: vec![REPLICATION_OVERWRITE_PROTECTION_VALUES],
    });
    rows.push(Row {
        case: "a top-level body member of a two-value type, on a preference write",
        reply: put_account_preferences(&efs, json!({ "ResourceIdType": "MEDIUM_ID" })).await,
        clauses: vec![enum_clause("resourceIdType", "MEDIUM_ID")],
        declared: vec![RESOURCE_ID_TYPE_VALUES],
    });

    for row in &rows {
        assert_refused(row);
    }
}

/// RULE: the same requirement is stated once per wrong member, under the framework's own
/// count — a request whose every list element misses its type earns one clause each, in the
/// order the walk found them.
#[tokio::test]
async fn every_wrong_member_of_one_request_earns_the_same_requirement() {
    let efs = Emulator::new();
    let row = Row {
        case: "three list elements, each outside its own type",
        reply: put_lifecycle_configuration(
            &efs,
            json!([
                { "TransitionToIA": "AFTER_2_DAYS" },
                { "TransitionToArchive": "AFTER_45_DAYS" },
                { "TransitionToPrimaryStorageClass": "AFTER_2_ACCESSES" },
            ]),
        )
        .await,
        clauses: vec![
            enum_clause("lifecyclePolicies.1.member.transitionToIA", "AFTER_2_DAYS"),
            enum_clause(
                "lifecyclePolicies.2.member.transitionToArchive",
                "AFTER_45_DAYS",
            ),
            enum_clause(
                "lifecyclePolicies.3.member.transitionToPrimaryStorageClass",
                "AFTER_2_ACCESSES",
            ),
        ],
        declared: vec![
            TRANSITION_TO_IA_VALUES,
            TRANSITION_TO_ARCHIVE_VALUES,
            TRANSITION_TO_PRIMARY_VALUES,
        ],
    };
    assert_refused(&row);
}

/// RULE: only the enumerated class is worded this way — a request that also breaks another
/// member's constraint keeps the framework's own requirement for that one, in the same
/// sentence.
#[tokio::test]
async fn another_constraint_class_keeps_the_frameworks_own_requirement() {
    // `com.amazonaws.efs#TagKey`'s `@pattern`, from
    // `smithy_query(query="shape",shape="TagKey")`: the requirement the OTHER clause states.
    const TAG_KEY_PATTERN: &str = r"^([\p{L}\p{Z}\p{N}_.:/=+\-@]+)$";
    let starred_key = "bad*key";

    let efs = Emulator::new();
    let reply = efs
        .create_file_system(json!({
            "CreationToken": "enum-wording-two-classes",
            "ThroughputMode": "unlimited",
            "Tags": [{ "Key": starred_key, "Value": "v" }],
        }))
        .await;
    assert_eq!(
        (reply.status, reply.error_type.as_deref()),
        (400, Some("ValidationException")),
        "expected a 400 ValidationException, got {} {:?}",
        reply.status,
        reply.body
    );

    let stated = stated_message(&reply).to_string();
    assert!(
        stated.starts_with("2 validation errors detected: "),
        "expected one clause per broken constraint, got {stated:?}"
    );
    let expected_enum = enum_clause("throughputMode", "unlimited");
    let expected_pattern = clause(
        "tags.1.member.key",
        starred_key,
        &format!("Member must satisfy regular expression pattern: {TAG_KEY_PATTERN}"),
    );
    assert!(
        stated.contains(&expected_enum),
        "expected the enumerated clause {expected_enum:?}, got {stated:?}"
    );
    assert!(
        stated.contains(&expected_pattern),
        "expected the framework's pattern clause {expected_pattern:?}, got {stated:?}"
    );
    for value in THROUGHPUT_MODE_VALUES {
        assert!(
            !stated.contains(value),
            "the refusal must not publish the admissible value {value:?}, got {stated:?}"
        );
    }
}
