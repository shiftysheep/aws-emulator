// SPDX-License-Identifier: CC0-1.0

//! What this service answers a request whose `tags` break the bounds the model declares for
//! them, and how it states a value outside an enumerated type's value set — both over the
//! wire.
//!
//! RULE: a tag entry outside the bounds the modelled `RequestTagMap` declares — its key a
//! `TagKey` (`@length 1..128`), its value a `TagValue` (`@length 0..256`),
//! `smithy_query(query="shape", shape="RequestTagMap,TagKey,TagValue")` — is a fact about
//! the REQUEST, so it is refused under the parameter-value class with one fixed sentence
//! (`Invalid Tag Key` for the key half, `Invalid Tag Value` for the value half, neither
//! naming the offending tag, the member or the bound), and it is refused BEFORE the request's
//! resource is resolved, so a request naming a resource that does not exist is still told
//! about its tags.
//!
//! RULE: a value outside an enumerated type's value set is stated by NAMING the member —
//! `Member <member> must satisfy enum value set: [<values>]`, with no constraint marker and
//! no quoted path — over the type's values in the order the layer in front of this service
//! walks the table it holds them in, rather than in the order the model declares them.
//!
//! The rows span what the rules generalise over: which HALF of a tag entry broke its bound
//! and at which published bound, whether the resource the request names exists, which
//! OPERATION the tag map arrived at (every one of this service's that takes a
//! `RequestTagMap`: four creates, a restore and the tagging call), and — for the enum rule —
//! which member and which enumerated type the out-of-set value was sent for.

use serde_json::{json, Value};

use crate::db_instance_lifecycle::{call, ok, router, NOT_FOUND_STATUS};

/// The class a parameter value this service will not accept is refused under, as the body
/// reports it.
const INVALID_PARAMETER_VALUE_CODE: &str = "com.amazon.coral.service#InvalidParameterValueException";

/// The two sentences such a refusal states, one per half of a tag entry.
const INVALID_TAG_KEY_MESSAGE: &str = "Invalid Tag Key";
const INVALID_TAG_VALUE_MESSAGE: &str = "Invalid Tag Value";

/// The published bounds of the two halves (`TagKey` `@length 1..128`, `TagValue`
/// `@length 0..256`).
const TAG_KEY_MAX: usize = 128;
const TAG_VALUE_MAX: usize = 256;

/// One tag map under test and the sentence it earns, or `None` for a map this service
/// admits.
struct TagRow {
    case: &'static str,
    tags: Value,
    refused_with: Option<&'static str>,
}

/// Rows spanning both halves of a tag entry at both of their published bounds, one past
/// each, and a map whose entries are all admitted.
fn tag_rows() -> Vec<TagRow> {
    vec![
        TagRow {
            case: "a key one past the modelled maximum",
            tags: json!({ "k".repeat(TAG_KEY_MAX + 1): "v" }),
            refused_with: Some(INVALID_TAG_KEY_MESSAGE),
        },
        TagRow {
            case: "a key at the modelled maximum",
            tags: json!({ "k".repeat(TAG_KEY_MAX): "v" }),
            refused_with: None,
        },
        TagRow {
            case: "an empty key, under the modelled minimum",
            tags: json!({ "": "v" }),
            refused_with: Some(INVALID_TAG_KEY_MESSAGE),
        },
        TagRow {
            case: "a value one past the modelled maximum",
            tags: json!({ "env": "v".repeat(TAG_VALUE_MAX + 1) }),
            refused_with: Some(INVALID_TAG_VALUE_MESSAGE),
        },
        TagRow {
            case: "a value at the modelled maximum",
            tags: json!({ "env": "v".repeat(TAG_VALUE_MAX) }),
            refused_with: None,
        },
        TagRow {
            case: "an empty value, which the modelled minimum admits",
            tags: json!({ "env": "" }),
            refused_with: None,
        },
        TagRow {
            case: "one admitted entry beside one whose value is too long",
            tags: json!({ "env": "prod", "note": "v".repeat(TAG_VALUE_MAX + 1) }),
            refused_with: Some(INVALID_TAG_VALUE_MESSAGE),
        },
        TagRow {
            case: "a map breaking both bounds, which is refused for the value",
            tags: json!({
                "k".repeat(TAG_KEY_MAX + 1): "v",
                "note": "v".repeat(TAG_VALUE_MAX + 1),
            }),
            refused_with: Some(INVALID_TAG_VALUE_MESSAGE),
        },
    ]
}

/// Assert `answer` is the refusal a malformed tag earns: the parameter-value class, the
/// fixed sentence, and nothing of the request echoed back.
fn assert_tag_refusal(case: &str, expected: &str, answer: (u16, Value)) {
    let (status, body) = answer;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with {body}"
    );
    assert_eq!(
        body["__type"].as_str(),
        Some(INVALID_PARAMETER_VALUE_CODE),
        "case {case:?}: expected the parameter-value class, got {body}"
    );
    assert_eq!(
        body["message"].as_str(),
        Some(expected),
        "case {case:?}: expected {expected:?}, got {body}"
    );
}

#[tokio::test]
async fn a_malformed_tag_is_refused_before_the_resource_is_resolved() {
    let router = router();
    // The resource the backup would be taken from does not exist, so the ONLY way the
    // refusal can be about the tags is for the tags to be read first.
    for row in tag_rows() {
        let case = format!("CreateDbBackup on a resource that does not exist, {}", row.case);
        let answer = call(
            &router,
            "CreateDbBackup",
            json!({
                "name": "tagged-backup",
                "dbResourceId": "doesnotexist",
                "tags": row.tags,
            }),
        )
        .await;
        match row.refused_with {
            Some(expected) => assert_tag_refusal(&case, expected, answer),
            None => {
                // A map this service admits leaves the request to be answered for what it
                // names, which here is a resource that is not there.
                let (status, body) = answer;
                assert_eq!(
                    status, NOT_FOUND_STATUS,
                    "case {case:?}: expected the request to reach resolution, got {status} \
                     with {body}"
                );
                assert_eq!(
                    body["__type"].as_str(),
                    Some("ResourceNotFoundException"),
                    "case {case:?}: expected the resource refusal, got {body}"
                );
            }
        }
    }
}

/// The rest of the body each operation that takes a `RequestTagMap` needs, beside `tags`.
fn tagging_calls() -> Vec<(&'static str, Value)> {
    vec![
        (
            "CreateDbInstance",
            json!({
                "name": "tagged-instance",
                "password": "supersecret1",
                "dbInstanceType": "db.influx.medium",
                "allocatedStorage": 20,
                "vpcSubnetIds": ["subnet-aaa"],
                "vpcSecurityGroupIds": ["sg-aaa"],
            }),
        ),
        (
            "CreateDbCluster",
            json!({
                "name": "tagged-cluster",
                "password": "supersecret1",
                "dbInstanceType": "db.influx.medium",
                "allocatedStorage": 20,
                "vpcSubnetIds": ["subnet-aaa"],
                "vpcSecurityGroupIds": ["sg-aaa"],
                "deploymentType": "MULTI_NODE_READ_REPLICAS",
            }),
        ),
        (
            "CreateDbParameterGroup",
            json!({ "name": "tagged-group" }),
        ),
        (
            "CreateDbBackup",
            json!({ "name": "tagged-backup", "dbResourceId": "doesnotexist" }),
        ),
        (
            "RestoreFromDbBackup",
            json!({ "name": "tagged-restore", "dbBackupId": "doesnotexist" }),
        ),
        (
            "TagResource",
            json!({
                "resourceArn": format!(
                    "arn:aws:timestream-influxdb:us-west-2:{}:db-instance/doesnotexist",
                    crate::db_instance_lifecycle::ACCOUNT
                ),
            }),
        ),
    ]
}

#[tokio::test]
async fn every_operation_that_takes_tags_refuses_a_malformed_one_the_same_way() {
    let router = router();
    // One row per half of a tag entry: the rule is about the half that broke, and the
    // operation the map arrived at changes neither the class nor the sentence.
    let halves: Vec<(&str, Value, &str)> = vec![
        (
            "a key one past the modelled maximum",
            json!({ "k".repeat(TAG_KEY_MAX + 1): "v" }),
            INVALID_TAG_KEY_MESSAGE,
        ),
        (
            "a value one past the modelled maximum",
            json!({ "env": "v".repeat(TAG_VALUE_MAX + 1) }),
            INVALID_TAG_VALUE_MESSAGE,
        ),
    ];

    for (operation, body) in tagging_calls() {
        for (label, tags, expected) in &halves {
            let mut body = body.clone();
            body["tags"] = tags.clone();
            let case = format!("{operation} with {label}");
            assert_tag_refusal(&case, expected, call(&router, operation, body).await);
        }
    }
}

#[tokio::test]
async fn a_tag_map_the_model_admits_is_still_stored_and_read_back() {
    // The refusal above is about the bounds, so a map inside them is attached and reported:
    // the create's own tags come back through the implemented read.
    let router = router();
    let long_key = "k".repeat(TAG_KEY_MAX);
    let long_value = "v".repeat(TAG_VALUE_MAX);
    let created = ok(
        "an instance tagged at both published maxima",
        call(
            &router,
            "CreateDbInstance",
            json!({
                "name": "tags-at-the-bounds",
                "password": "supersecret1",
                "dbInstanceType": "db.influx.medium",
                "allocatedStorage": 20,
                "vpcSubnetIds": ["subnet-aaa"],
                "vpcSecurityGroupIds": ["sg-aaa"],
                "tags": { &long_key: "v", "env": &long_value, "empty": "" },
            }),
        )
        .await,
    );
    let arn = created["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("expected the stored ARN on the create, got {created}"))
        .to_string();
    let read = ok(
        "the stored tag set",
        call(&router, "ListTagsForResource", json!({ "resourceArn": &arn })).await,
    );
    for (case, key, expected) in [
        ("a key at the modelled maximum", long_key.as_str(), "v"),
        ("a value at the modelled maximum", "env", long_value.as_str()),
        ("an empty value", "empty", ""),
    ] {
        assert_eq!(
            read["tags"][key].as_str(),
            Some(expected),
            "case {case:?}: expected the stored tag, got {read}"
        );
    }
}

#[tokio::test]
async fn an_out_of_set_enum_value_names_the_member_and_lists_the_set() {
    let router = router();
    // Every row sends a value no member of the target enum carries; the clause must name
    // the member and list the admissible values, in the order this service lists them.
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "RestoreFromDbBackup.deploymentType (ResourceDeploymentType)",
            "RestoreFromDbBackup",
            json!({
                "name": "enum-restore",
                "dbBackupId": "doesnotexist",
                "deploymentType": "NOT_A_DEPLOYMENT_TYPE",
            }),
            "1 validation error(s) detected: Member deploymentType must satisfy enum value \
             set: [SINGLE_AZ, MULTI_NODE_READ_REPLICAS, WITH_MULTIAZ_STANDBY]",
        ),
        (
            "RestoreFromDbBackup.networkType (NetworkType)",
            "RestoreFromDbBackup",
            json!({
                "name": "enum-restore",
                "dbBackupId": "doesnotexist",
                "networkType": "NOT_A_NETWORK_TYPE",
            }),
            "1 validation error(s) detected: Member networkType must satisfy enum value set: \
             [IPV4, DUAL]",
        ),
        (
            "CreateDbInstance.dbStorageType (DbStorageType)",
            "CreateDbInstance",
            json!({
                "name": "enum-instance",
                "password": "supersecret1",
                "dbInstanceType": "db.influx.medium",
                "allocatedStorage": 20,
                "vpcSubnetIds": ["subnet-aaa"],
                "vpcSecurityGroupIds": ["sg-aaa"],
                "dbStorageType": "NOT_A_STORAGE_TYPE",
            }),
            "1 validation error(s) detected: Member dbStorageType must satisfy enum value \
             set: [InfluxIOIncludedT3, InfluxIOIncludedT2, InfluxIOIncludedT1]",
        ),
    ];

    for (case, operation, body, expected) in rows {
        let (status, answer) = call(&router, operation, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {answer}"
        );
        assert_eq!(
            answer["__type"].as_str().map(shape_name),
            Some("ValidationException"),
            "case {case:?}: expected the modelled validation class, got {answer}"
        );
        assert_eq!(
            answer["message"].as_str(),
            Some(expected),
            "case {case:?}: expected {expected:?}, got {answer}"
        );
    }
}

/// The local name of a wire error class, so a class the body reports fully qualified and
/// one it reports bare are compared the same way.
fn shape_name(wire_type: &str) -> &str {
    wire_type.rsplit('#').next().unwrap_or(wire_type)
}
