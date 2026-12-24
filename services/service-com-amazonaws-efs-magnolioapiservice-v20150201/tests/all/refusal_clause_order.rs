// SPDX-License-Identifier: CC0-1.0

//! The ORDER the clauses of one constraint refusal are stated in.
//!
//! RULE under test: a value that breaks SEVERAL of one member's modelled constraints is
//! refused with one `400 ValidationException` whose clauses about that member state its
//! EXPRESSION requirement first and the bounds on it after — what a caller is told first is
//! the FORM the value has to take, the bound being one part of that form — with the members
//! themselves left in the order the validating walk reported them, so the clauses about one
//! member stand together. Everything else about the refusal is the framework's: the
//! `N validation error(s) detected: ` envelope, the member path, the value the request
//! carried, and each requirement, with a `@pattern` quoted as the model writes it.
//!
//! The rows span what the rule generalises over: which bound the value broke (a length floor,
//! a length ceiling), where the request carries the member (an `@httpLabel`, a member of the
//! body, an element of a list the body carries), how many members are wrong, and how many of
//! one member's constraints one value misses.

use serde_json::{json, Value};

use crate::harness::{Emulator, Reply};
use crate::mutation_results::tag_resource;

/// `com.amazonaws.efs#MountTargetId`'s modelled constraints, from
/// `smithy_query(query="shape",shape="MountTargetId")`: `@length` 13..45 and this
/// `@pattern`. Written out here rather than read off the crate, so this suite pins the
/// requirement against the model and not against itself.
const MOUNT_TARGET_ID_PATTERN: &str = r"^fsmt-[0-9a-f]{8,40}$";
const MOUNT_TARGET_ID_LENGTH: (usize, usize) = (13, 45);

/// `com.amazonaws.efs#FileSystemId`'s modelled constraints, from
/// `smithy_query(query="shape",shape="FileSystemId")`: `@length` 0..128 and this `@pattern`.
const FILE_SYSTEM_ID_PATTERN: &str =
    r"^(arn:aws[-a-z]*:elasticfilesystem:[0-9a-z-:]+:file-system/fs-[0-9a-f]{8,40}|fs-[0-9a-f]{8,40})$";
const FILE_SYSTEM_ID_MAX_LENGTH: usize = 128;

/// `com.amazonaws.efs#TagKey`'s modelled constraints, from
/// `smithy_query(query="shape",shape="TagKey")`: `@length` 1..128 and this `@pattern`.
const TAG_KEY_PATTERN: &str = r"^([\p{L}\p{Z}\p{N}_.:/=+\-@]+)$";
const TAG_KEY_MAX_LENGTH: usize = 128;

/// One clause of the sentence: the value the caller submitted, the member path it sat at, and
/// the requirement it failed.
fn clause(member_path: &str, value: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{member_path}' failed to satisfy constraint: {requirement}")
}

/// The requirement a `@pattern` violation states.
fn pattern_requirement(pattern: &str) -> String {
    format!("Member must satisfy regular expression pattern: {pattern}")
}

/// The requirement a `@length` MINIMUM violation states.
fn min_length_requirement(min: usize) -> String {
    format!("Member must have length greater than or equal to {min}")
}

/// The requirement a `@length` MAXIMUM violation states.
fn max_length_requirement(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// The whole sentence over one or more clauses.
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

/// RULE: a label value that breaks both of its member's constraints is refused with both
/// clauses in one message, the expression first — whichever bound the value missed.
#[tokio::test]
async fn a_label_outside_two_constraints_states_its_expression_first() {
    let efs = Emulator::new();
    let (min, max) = MOUNT_TARGET_ID_LENGTH;

    // (case, the MountTargetId the request names)
    let too_short = "fsmt-0000000".to_string();
    assert!(
        too_short.len() < min,
        "the row's value must be shorter than the minimum, got {too_short:?}"
    );
    // One character past the maximum, and outside the expression for the same reason the
    // short one is: `z` is no hexadecimal digit.
    let too_long = format!("fsmt-{}", "z".repeat(max + 1 - "fsmt-".len()));
    assert!(
        too_long.len() > max,
        "the row's value must be longer than the maximum, got {too_long:?}"
    );

    let rows: Vec<(&str, String, String)> = vec![
        (
            "a label below the length minimum and outside the expression",
            too_short.clone(),
            min_length_requirement(min),
        ),
        (
            "a label above the length maximum and outside the expression",
            too_long.clone(),
            max_length_requirement(max),
        ),
    ];

    for (case, value, bound) in rows {
        let reply = efs.describe_mount_target_security_groups(&value).await;
        assert_eq!(
            (reply.status, reply.error_type.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: expected a 400 ValidationException, got {} {:?}",
            reply.status,
            reply.body
        );
        let expected = envelope(&[
            clause(
                "mountTargetId",
                &value,
                &pattern_requirement(MOUNT_TARGET_ID_PATTERN),
            ),
            clause("mountTargetId", &value, &bound),
        ]);
        assert_eq!(
            stated_message(&reply),
            expected,
            "case {case:?}: expected the refusal {expected:?}, got {:?}",
            reply.body
        );
    }
}

/// RULE: the same order holds wherever the request carries the member — a label, a member of
/// the body, an element of a list the body carries — and a value that misses ONE constraint
/// is still stated in the one clause it earns.
#[tokio::test]
async fn the_order_holds_wherever_the_request_carries_the_member() {
    let efs = Emulator::new();
    // One character past the file-system id's maximum, and outside its expression.
    let long_id = format!("fs-{}", "z".repeat(FILE_SYSTEM_ID_MAX_LENGTH + 1 - "fs-".len()));
    // One character past the tag key's maximum, carrying a character its class excludes.
    let long_key = format!("bad*{}", "k".repeat(TAG_KEY_MAX_LENGTH + 1 - "bad*".len()));
    // A tag key the class excludes but the bounds admit: one clause, not two.
    let starred_key = "bad*key".to_string();

    // The resource the tag writes below name: a tag write is refused for the KEY it carries
    // before the resource it names is looked up at all, so no file system has to exist for the
    // rows about a tag key.
    let resource = "fs-00000000000000000";

    // (case, the reply, the clauses expected, in order)
    let mut rows: Vec<(&str, Reply, Vec<String>)> = Vec::new();
    rows.push((
        "an httpLabel above its maximum and outside its expression",
        efs.create_mount_session(&long_id, json!({})).await,
        vec![
            clause(
                "fileSystemId",
                &long_id,
                &pattern_requirement(FILE_SYSTEM_ID_PATTERN),
            ),
            clause(
                "fileSystemId",
                &long_id,
                &max_length_requirement(FILE_SYSTEM_ID_MAX_LENGTH),
            ),
        ],
    ));
    rows.push((
        "an element of a list the body carries, above its maximum and outside its expression",
        tag_resource(&efs, resource, &[(long_key.clone(), "v".to_string())]).await,
        vec![
            clause(
                "tags.1.member.key",
                &long_key,
                &pattern_requirement(TAG_KEY_PATTERN),
            ),
            clause(
                "tags.1.member.key",
                &long_key,
                &max_length_requirement(TAG_KEY_MAX_LENGTH),
            ),
        ],
    ));
    rows.push((
        "a value outside its expression alone",
        tag_resource(&efs, resource, &[(starred_key.clone(), "v".to_string())]).await,
        vec![clause(
            "tags.1.member.key",
            &starred_key,
            &pattern_requirement(TAG_KEY_PATTERN),
        )],
    ));

    for (case, reply, clauses) in &rows {
        assert_eq!(
            (reply.status, reply.error_type.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: expected a 400 ValidationException, got {} {:?}",
            reply.status,
            reply.body
        );
        let expected = envelope(clauses);
        assert_eq!(
            stated_message(reply),
            expected,
            "case {case:?}: expected the refusal {expected:?}, got {:?}",
            reply.body
        );
    }
}

/// RULE: with SEVERAL members wrong, the clauses about one member stand together and run
/// expression-first, and the members themselves keep the order the validating walk reported
/// them in.
#[tokio::test]
async fn the_clauses_of_one_member_stand_together() {
    let efs = Emulator::new();
    let long_id = format!("fs-{}", "z".repeat(FILE_SYSTEM_ID_MAX_LENGTH + 1 - "fs-".len()));
    let long_key = format!("bad*{}", "k".repeat(TAG_KEY_MAX_LENGTH + 1 - "bad*".len()));
    let reply = efs
        .create_access_point(json!({
            "ClientToken": "clause-order-1",
            "FileSystemId": long_id,
            "Tags": [{ "Key": long_key, "Value": "v" }],
        }))
        .await;
    assert_eq!(
        (reply.status, reply.error_type.as_deref()),
        (400, Some("ValidationException")),
        "expected a 400 ValidationException, got {} {:?}",
        reply.status,
        reply.body
    );
    let message = stated_message(&reply).to_string();
    assert!(
        message.starts_with("4 validation errors detected: "),
        "expected one clause per broken constraint, got {message:?}"
    );
    let stated: Vec<&str> = message
        .split_once(" validation errors detected: ")
        .map(|(_, clauses)| clauses.split("; ").collect())
        .unwrap_or_default();

    // (the member, its expression clause, its bound clause)
    let members: Vec<(&str, String, String)> = vec![
        (
            "fileSystemId",
            clause(
                "fileSystemId",
                &long_id,
                &pattern_requirement(FILE_SYSTEM_ID_PATTERN),
            ),
            clause(
                "fileSystemId",
                &long_id,
                &max_length_requirement(FILE_SYSTEM_ID_MAX_LENGTH),
            ),
        ),
        (
            "tags.1.member.key",
            clause(
                "tags.1.member.key",
                &long_key,
                &pattern_requirement(TAG_KEY_PATTERN),
            ),
            clause(
                "tags.1.member.key",
                &long_key,
                &max_length_requirement(TAG_KEY_MAX_LENGTH),
            ),
        ),
    ];
    for (member, expression, bound) in &members {
        let at_expression = stated.iter().position(|stated| stated == expression);
        let at_bound = stated.iter().position(|stated| stated == bound);
        let (Some(at_expression), Some(at_bound)) = (at_expression, at_bound) else {
            panic!("member {member}: both clauses must be stated, got {stated:?}");
        };
        assert_eq!(
            at_bound,
            at_expression + 1,
            "member {member}: expected its expression clause immediately before its bound, got \
             {stated:?}"
        );
    }
}
