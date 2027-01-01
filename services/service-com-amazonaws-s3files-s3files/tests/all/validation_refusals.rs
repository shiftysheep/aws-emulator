// SPDX-License-Identifier: CC0-1.0

//! How S3 Files answers a request its own modelled constraints refuse before any handler
//! runs, end to end over HTTP.
//!
//! The suite reuses `file_system_lifecycle`'s harness, so every case goes through the same
//! `MultiServiceRouter` the emulator boots: routing, the restJson1 wire shapes and the
//! error envelopes are all exercised.
//!
//! The rules under test, each stated once and then exercised over a SET of inputs:
//!
//! 1. Every error this service answers names its own class in the `@required` `errorCode`
//!    member, whichever layer rendered it — a refusal the framework raised before any
//!    handler ran included.
//! 2. A `@pattern` requirement quotes the expression WITHOUT the whole-value anchors the
//!    model wraps it in.
//! 3. A value outside an enumerated type's set is refused with the requirement on the
//!    member alone — that it hold a valid value of its type — and nothing of the set the
//!    type admits.
//! 4. A constraint the ELEMENTS of a list broke is ONE validation error, stated at the list
//!    member, quoting the whole list and listing every requirement the element shape
//!    declares.
//! 5. A collection outside its own `@length` is stated with the collection the request
//!    carried, rendered element-wise — a collection of STRUCTURES as each element's shape
//!    name over the members it holds.

use serde_json::{json, Value};

use crate::file_system_lifecycle::{call, new_router, Answer, ROLE_ARN};

/// The error class this service answers a constraint refusal under: the one error its model
/// declares for the class (`smithy_query(query="shape", shape="ValidationException")` —
/// `errorKind` client, `httpError` 400).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// A well-formed file system id no create ever minted: `FileSystemId` admits
/// `fs-[0-9a-f]{17,40}`, so it passes the boundary validator and isolates the member each
/// case is about.
const WELL_FORMED_FS: &str = "fs-0123456789abcdef0";

/// A well-formed subnet id: `SubnetId` is `^subnet-[0-9a-f]{8,40}$`, length 15..47.
const WELL_FORMED_SUBNET: &str = "subnet-0123456789ab";

/// The `@pattern` the model declares for each member these cases drive, as the model writes
/// it — the expression the CHECK runs. Source:
/// `smithy_query(query="shape", shape="BucketArn,ResourceId,FileSystemId,MountTargetId,SubnetId")`.
/// A refusal quotes the same expression with the leading `^` and trailing `$` removed, which
/// is what [`unanchored`] states here.
const DECLARED_PATTERNS: &[(&str, &str)] = &[
    ("BucketArn", r"^(arn:aws[a-zA-Z0-9-]*:s3:::.+)$"),
    (
        "ResourceId",
        r"^(arn:aws[-a-z]*:s3files:[0-9a-z-:]+:file-system/fs-[0-9a-f]{17,40}(/access-point/fsap-[0-9a-f]{17,40})?|fs(ap)?-[0-9a-f]{17,40})$",
    ),
    (
        "FileSystemId",
        r"^(arn:aws[-a-z]*:s3files:[0-9a-z-:]+:file-system/fs-[0-9a-f]{17,40}|fs-[0-9a-f]{17,40})$",
    ),
    ("MountTargetId", r"^fsmt-[0-9a-f]{17,40}$"),
    ("SubnetId", r"^subnet-[0-9a-f]{8,40}$"),
];

/// The values `NetworkOrigin` admits (`smithy_query(query="shape", shape="NetworkOrigin")`),
/// read from the service's own constant so the assertion that none of them reaches the
/// message is tied to the model rather than to a copy of it.
const NETWORK_ORIGIN_VALUES: &[&str] =
    service_com_amazonaws_s3files_s3files::ops::types::NETWORK_ORIGIN_VALUES;

/// The expression a refusal quotes for the pattern `declared`: the model's own, with the
/// whole-value anchors removed.
fn unanchored(declared: &str) -> &str {
    declared
        .strip_prefix('^')
        .and_then(|open| open.strip_suffix('$'))
        .unwrap_or(declared)
}

/// The pattern the model declares for `shape`, from [`DECLARED_PATTERNS`].
fn declared_pattern(shape: &str) -> &'static str {
    DECLARED_PATTERNS
        .iter()
        .find_map(|(named, pattern)| (*named == shape).then_some(*pattern))
        .unwrap_or_else(|| panic!("no declared pattern recorded for {shape}"))
}

/// Assert `answer` is this service's constraint refusal: the modelled 400, the class named
/// on the wire AND in the body's `@required` `errorCode` member, over the counted envelope.
fn assert_refused(case: &str, answer: &Answer) -> String {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected the modelled 400, got {} / {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_type, VALIDATION_EXCEPTION,
        "case {case:?}: expected {VALIDATION_EXCEPTION} on the wire, got {:?} / {:?}",
        answer.error_type, answer.body
    );
    assert_eq!(
        answer.text("errorCode"),
        VALIDATION_EXCEPTION,
        "case {case:?}: errorCode is @required on ValidationException, got {:?}",
        answer.body
    );
    let message = answer.text("message");
    assert!(
        message.starts_with("1 validation error detected: ")
            || message.contains(" validation errors detected: "),
        "case {case:?}: expected the counted validation envelope, got {message:?}"
    );
    message
}

/// Rule 1: every pre-handler constraint refusal names its own class, over a SET of
/// operations and of constraint classes — a `@range` bound, a `@pattern`, a `@length`
/// minimum and maximum, an enumerated type's set, a list element's constraints and an
/// absent `@required` member.
#[tokio::test]
async fn every_constraint_refusal_names_its_own_class() {
    let router = new_router();

    // (case, method, path, body) — one row per constraint class the model declares, spread
    // over operations the issue did not cite as well as the ones it did.
    let rows: Vec<(&str, &str, String, Option<Value>)> = vec![
        (
            "a maxResults below the range ListFileSystems declares",
            "GET",
            "/file-systems?maxResults=0".to_string(),
            None,
        ),
        (
            "a maxResults above the range ListAccessPoints declares",
            "GET",
            format!("/access-points?fileSystemId={WELL_FORMED_FS}&maxResults=1001"),
            None,
        ),
        (
            "a maxResults above the range ListMountTargets declares",
            "GET",
            "/mount-targets?maxResults=101".to_string(),
            None,
        ),
        (
            "a bucket that is not an S3 ARN",
            "PUT",
            "/file-systems".to_string(),
            Some(json!({ "bucket": "not-an-arn", "roleArn": ROLE_ARN })),
        ),
        (
            "a resourceId outside the pattern ListTagsForResource declares",
            "GET",
            "/resource-tags/not-a-resource-id".to_string(),
            None,
        ),
        (
            "a mountTargetId outside the pattern UpdateMountTarget declares",
            "PUT",
            "/mount-targets/fsmt-not-hex".to_string(),
            Some(json!({ "securityGroups": ["sg-0123456789ab"] })),
        ),
        (
            "an ipv6Address shorter than the length CreateMountTarget declares",
            "PUT",
            "/mount-targets".to_string(),
            Some(json!({
                "fileSystemId": WELL_FORMED_FS,
                "subnetId": WELL_FORMED_SUBNET,
                "ipv6Address": "::",
            })),
        ),
        (
            "a networkOrigin outside the enumerated type",
            "POST",
            format!("/file-systems/{WELL_FORMED_FS}/mount-sessions"),
            Some(json!({ "networkOrigin": "PRIVATE_NETWORK" })),
        ),
        (
            "a securityGroup element outside its own constraints",
            "PUT",
            "/mount-targets".to_string(),
            Some(json!({
                "fileSystemId": WELL_FORMED_FS,
                "subnetId": WELL_FORMED_SUBNET,
                "securityGroups": ["sg-0a1b2c3"],
            })),
        ),
        (
            "more tagKeys than UntagResource admits",
            "DELETE",
            format!("/resource-tags/{WELL_FORMED_FS}?{}", tag_keys_query(51)),
            None,
        ),
        (
            "an absent @required member",
            "PUT",
            "/file-systems".to_string(),
            Some(json!({ "roleArn": ROLE_ARN })),
        ),
    ];

    for (case, method, path, body) in rows {
        let answer = call(&router, method, &path, body).await;
        assert_refused(case, &answer);
    }
}

/// `tagKeys=k01&tagKeys=k02&…` over `count` keys, as a `@httpQuery` list is carried.
fn tag_keys_query(count: usize) -> String {
    (1..=count)
        .map(|position| format!("tagKeys={}", tag_key(position)))
        .collect::<Vec<_>>()
        .join("&")
}

/// The `count`th key of that list: `k01`, `k02`, … — each inside `TagKey`'s own `@length`
/// 1..128 and its `@pattern`, so the only constraint the request breaks is the list's.
fn tag_key(position: usize) -> String {
    format!("k{position:02}")
}

/// Rule 2: a `@pattern` requirement quotes the expression without the whole-value anchors,
/// over every member these calls can reach it through.
#[tokio::test]
async fn a_pattern_requirement_is_quoted_without_the_whole_value_anchors() {
    let router = new_router();

    // (case, the shape whose pattern the value breaks, method, path, body)
    let rows: Vec<(&str, &str, &str, String, Option<Value>)> = vec![
        (
            "CreateFileSystem on a bucket that is not an S3 ARN",
            "BucketArn",
            "PUT",
            "/file-systems".to_string(),
            Some(json!({ "bucket": "s3files-probe-nobkt", "roleArn": ROLE_ARN })),
        ),
        (
            "ListFileSystems filtered by a bucket that is not an S3 ARN",
            "BucketArn",
            "GET",
            "/file-systems?bucket=s3files-probe-nobkt".to_string(),
            None,
        ),
        (
            "ListTagsForResource on an id that is neither form",
            "ResourceId",
            "GET",
            "/resource-tags/fs-short".to_string(),
            None,
        ),
        (
            "GetFileSystem on an id that is neither form",
            "FileSystemId",
            "GET",
            "/file-systems/fs-short".to_string(),
            None,
        ),
        (
            "UpdateMountTarget on an id outside its pattern",
            "MountTargetId",
            "PUT",
            "/mount-targets/fsmt-short".to_string(),
            Some(json!({ "securityGroups": ["sg-0123456789ab"] })),
        ),
        (
            "CreateMountTarget in a subnet id outside its pattern",
            "SubnetId",
            "PUT",
            "/mount-targets".to_string(),
            Some(json!({
                "fileSystemId": WELL_FORMED_FS,
                "subnetId": "subnet-not-hex-at-all",
            })),
        ),
    ];

    for (case, shape, method, path, body) in rows {
        let answer = call(&router, method, &path, body).await;
        let message = assert_refused(case, &answer);
        let declared = declared_pattern(shape);
        let expected = format!(
            "Member must satisfy regular expression pattern: {}",
            unanchored(declared)
        );
        assert!(
            message.ends_with(&expected),
            "case {case:?}: expected the requirement {expected:?}, got {message:?}"
        );
        assert!(
            !message.contains(declared),
            "case {case:?}: the anchors the model wraps the expression in are never \
             quoted, got {message:?}"
        );
    }
}

/// Rule 3: a value outside an enumerated type's set states the requirement on the member and
/// nothing of the set, over a SET of rejected values.
#[tokio::test]
async fn an_enum_value_outside_the_type_states_validity_alone() {
    let router = new_router();

    // The rows differ along what makes the value not a member of the type: another plausible
    // origin, the empty string, a lower-cased admitted value and a value with trailing text.
    for rejected in [
        "PRIVATE_NETWORK",
        "aws_network",
        "AWS_NETWORK_",
        "ON_PREMISES",
    ] {
        let answer = call(
            &router,
            "POST",
            &format!("/file-systems/{WELL_FORMED_FS}/mount-sessions"),
            Some(json!({ "networkOrigin": rejected })),
        )
        .await;
        let case = format!("networkOrigin={rejected:?}");
        let message = assert_refused(&case, &answer);
        let expected = format!(
            "1 validation error detected: Value '{rejected}' at 'networkOrigin' failed to \
             satisfy constraint: Member must be a valid enum value"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        // The requirement half alone: the value half quotes what the caller sent, which may
        // itself read like one of the admitted values.
        let requirement = message
            .rsplit_once("failed to satisfy constraint: ")
            .map(|(_, stated)| stated.to_string())
            .unwrap_or_else(|| panic!("case {case:?}: expected a constraint clause, got {message:?}"));
        for admitted in NETWORK_ORIGIN_VALUES {
            assert!(
                !requirement.contains(admitted),
                "case {case:?}: the requirement names none of the values the type admits, \
                 but it holds {admitted:?}: {requirement:?}"
            );
        }
    }
}

/// Rule 4: a constraint the elements of a list broke is ONE validation error at the list
/// member, quoting the whole list and listing the element shape's whole declared set — over
/// a SET of lists, differing in how many elements break it and in which constraints each
/// breaks.
#[tokio::test]
async fn a_constraint_the_elements_broke_is_one_error_at_the_list_member() {
    let router = new_router();

    // The element requirements `SecurityGroups`' member declares, in the order a clause
    // states them: the `@length` maximum, its minimum, then the `@pattern`
    // (`smithy_query(query="shape", shape="SecurityGroups")` — member `@length` 11..43,
    // `@pattern` ^(sg-[0-9a-f]{8,40})$).
    let element_set = format!(
        "[Member must have length less than or equal to 43, Member must have length greater \
         than or equal to 11, Member must satisfy regular expression pattern: {}]",
        r"(sg-[0-9a-f]{8,40})"
    );

    // (case, the list the request carries)
    let rows: Vec<(&str, Vec<&str>)> = vec![
        (
            "one element breaking both its length minimum and its pattern",
            vec!["sg-0a1b2c3"],
        ),
        (
            "one element of two breaking its pattern",
            vec!["sg-0123456789ab", "sg-not-hex-value"],
        ),
        (
            "two elements breaking it, which is still one offending member",
            vec!["sg-0a1b2c3", "sg-not-hex-value"],
        ),
        (
            "an element longer than the length maximum",
            vec!["sg-0123456789abcdef0123456789abcdef0123456789"],
        ),
    ];

    for (case, elements) in rows {
        let answer = call(
            &router,
            "PUT",
            "/mount-targets",
            Some(json!({
                "fileSystemId": WELL_FORMED_FS,
                "subnetId": WELL_FORMED_SUBNET,
                "securityGroups": elements,
            })),
        )
        .await;
        let message = assert_refused(case, &answer);
        let expected = format!(
            "1 validation error detected: Value '[{}]' at 'securityGroups' failed to satisfy \
             constraint: Member must satisfy constraint: {element_set}",
            elements.join(", ")
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// Rule 5: a collection outside its own `@length` is stated with the collection the request
/// carried, element-wise — over a SET of sizes past the bound, and on both ends of the
/// bound.
#[tokio::test]
async fn a_collection_outside_its_length_quotes_what_the_request_carried() {
    let router = new_router();

    // `TagKeys` is `@length` 1..50 (`smithy_query(query="shape", shape="TagKeys")`), bound as
    // `@httpQuery` on `UntagResource`, so the rows are key counts on either side of that
    // maximum.
    for count in [51usize, 55, 64] {
        let answer = call(
            &router,
            "DELETE",
            &format!(
                "/resource-tags/{WELL_FORMED_FS}?{}",
                tag_keys_query(count)
            ),
            None,
        )
        .await;
        let case = format!("{count} tag keys");
        let message = assert_refused(&case, &answer);
        let carried: Vec<String> = (1..=count).map(tag_key).collect();
        let expected = format!(
            "1 validation error detected: Value '[{}]' at 'tagKeys' failed to satisfy \
             constraint: Member must have length less than or equal to 50",
            carried.join(", ")
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected the keys the request carried, got {message:?}"
        );
    }

    // The largest list the bound admits is served rather than refused: the refusal above is
    // about the bound and not about the member.
    let admitted = call(
        &router,
        "DELETE",
        &format!("/resource-tags/{WELL_FORMED_FS}?{}", tag_keys_query(50)),
        None,
    )
    .await;
    assert_eq!(
        admitted.status, 404,
        "case \"50 tag keys\": the bound admits the list, so the call reaches the handler and \
         is answered for the file system it names, got {} / {:?}",
        admitted.status, admitted.body
    );
}

/// `PutSynchronizationConfigurationRequest$importDataRules` is `@length(min: 1, max: 10)` and
/// `$expirationDataRules` `@length(min: 1, max: 1)` (`smithy_query(query="operation",
/// operation="PutSynchronizationConfiguration")`).
const MAX_IMPORT_RULES: usize = 10;
const MAX_EXPIRATION_RULES: usize = 1;

/// One `ImportDataRule` as the request carries it, and as a clause quoting the list renders
/// it: the shape's name over the members it holds, in the order the shape declares them
/// (`smithy_query(query="shape", shape="ImportDataRule")` — `prefix`, `trigger`,
/// `sizeLessThan`, all `@required`).
fn import_rule(prefix: &str, trigger: &str, size_less_than: i64) -> (Value, String) {
    (
        json!({ "prefix": prefix, "trigger": trigger, "sizeLessThan": size_less_than }),
        format!("ImportDataRule(prefix={prefix}, trigger={trigger}, sizeLessThan={size_less_than})"),
    )
}

/// [`import_rule`] for `ExpirationDataRule`, whose one declared member is
/// `daysAfterLastAccess`.
fn expiration_rule(days_after_last_access: i32) -> (Value, String) {
    (
        json!({ "daysAfterLastAccess": days_after_last_access }),
        format!("ExpirationDataRule(daysAfterLastAccess={days_after_last_access})"),
    )
}

/// Rule 5 where the collection's elements are STRUCTURES: the clause quotes the list
/// element-wise all the same, each element rendered as its shape's name over its members —
/// over a SET of list lengths past each bound, and on both of this operation's bounded list
/// members.
#[tokio::test]
async fn a_collection_of_structures_outside_its_length_quotes_its_elements() {
    let router = new_router();
    let triggers: &[&str] = service_com_amazonaws_s3files_s3files::ops::types::IMPORT_TRIGGER_VALUES;

    // The rows differ along the member that broke its bound, how far past it the list is, and
    // the values the elements carry (the empty prefix the first import rule takes, deeper
    // prefixes, both triggers, sizes spread across the range).
    let mut rows: Vec<(String, usize, usize)> = Vec::new();
    for over in [1usize, 2, 5] {
        rows.push((
            format!("importDataRules {over} past its maximum"),
            MAX_IMPORT_RULES + over,
            0,
        ));
    }
    for over in [1usize, 3] {
        rows.push((
            format!("expirationDataRules {over} past its maximum"),
            0,
            MAX_EXPIRATION_RULES + over,
        ));
    }

    for (case, import_count, expiration_count) in rows {
        // The list that broke its bound, and a well-formed one for the other member, so each
        // refusal is about exactly one member.
        let imports: Vec<(Value, String)> = (0..import_count.max(1))
            .map(|index| {
                import_rule(
                    // The first rule scopes the whole bucket: `prefix` is `^(|.*/)$`, so the
                    // empty string is one of the values it admits.
                    &if index == 0 {
                        String::new()
                    } else {
                        format!("lane{index:02}/")
                    },
                    triggers[index % triggers.len()],
                    (index as i64 + 1) * 8_192,
                )
            })
            .collect();
        let expirations: Vec<(Value, String)> = (0..expiration_count.max(1))
            .map(|index| expiration_rule(index as i32 * 30 + 1))
            .collect();

        let answer = call(
            &router,
            "PUT",
            &format!("/file-systems/{WELL_FORMED_FS}/synchronization-configuration"),
            Some(json!({
                "importDataRules": imports.iter().map(|(sent, _)| sent.clone()).collect::<Vec<_>>(),
                "expirationDataRules": expirations
                    .iter()
                    .map(|(sent, _)| sent.clone())
                    .collect::<Vec<_>>(),
            })),
        )
        .await;
        let message = assert_refused(&case, &answer);

        let (member, limit, rendered) = if import_count > MAX_IMPORT_RULES {
            ("importDataRules", MAX_IMPORT_RULES, &imports)
        } else {
            ("expirationDataRules", MAX_EXPIRATION_RULES, &expirations)
        };
        let elements: Vec<&str> = rendered
            .iter()
            .map(|(_, rendering)| rendering.as_str())
            .collect();
        let expected = format!(
            "1 validation error detected: Value '[{}]' at '{member}' failed to satisfy \
             constraint: Member must have length less than or equal to {limit}",
            elements.join(", ")
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected the rules the request carried, rendered element-wise, got \
             {message:?}"
        );
    }

    // The largest lists the bounds admit are served rather than refused: the refusals above
    // are about the bounds and not about the members.
    let admitted = call(
        &router,
        "PUT",
        &format!("/file-systems/{WELL_FORMED_FS}/synchronization-configuration"),
        Some(json!({
            "importDataRules": (0..MAX_IMPORT_RULES)
                .map(|index| import_rule(&format!("tier{index}/"), triggers[0], 1_024).0)
                .collect::<Vec<_>>(),
            "expirationDataRules": [expiration_rule(7).0],
        })),
    )
    .await;
    assert_eq!(
        admitted.status, 404,
        "case \"the maximum each list admits\": the bounds admit the lists, so the call reaches \
         the handler and is answered for the file system it names, got {} / {:?}",
        admitted.status, admitted.body
    );
}
