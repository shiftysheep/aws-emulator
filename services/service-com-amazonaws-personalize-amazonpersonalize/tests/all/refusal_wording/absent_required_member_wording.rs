// SPDX-License-Identifier: CC0-1.0

//! What Personalize SAYS about a member its request did not carry at all.
//!
//! The refusal is the constraint envelope every AWS service states such a request in —
//! `N validation error(s) detected: ` over one clause per broken constraint — and the clause
//! about an ABSENT member names the member path and the requirement ALONE:
//! `Value at '<member path>' failed to satisfy constraint: Member must not be null`. Nothing
//! sits between `Value` and `at`, because there is no submitted value to state: a member that
//! never arrived has none, so the sentence states none — not the literal `null` the framework
//! writes in that position.
//!
//! That is a property of the CLASS and not of one member or one operation, so the rows below
//! span what the rule generalises over: the operation and whether it writes or reads, the
//! member and its depth in the request, the TYPE of the absent member (a name, an ARN, a long
//! string, a structure, a list, a member of a list's element), and whether another member's
//! value is wrong too. The recorded case — `CreateDatasetImportJob` without `datasetArn`, and
//! without `jobName` — is two rows among them.
//!
//! Each member a row names is `@required` in the model
//! (`smithy_query(query="operation", operation="<Operation>")`), written out here rather than
//! read from the handler, so a test asserting the emulator's own constant cannot pass itself.
//!
//! The last suites cover the members of this family the MODEL leaves optional while the
//! service requires them — the IAM service role a dataset import job reads its data under,
//! and each half of the dataset group's documented `roleArn`/`kmsKeyArn` pair — whose
//! absence is refused by that service's own sentence for the missing half, before anything
//! the request names is resolved.

use serde_json::{json, Value};

use crate::dataset_group_lifecycle::{
    error_code, error_message, list_all, Emulator, ACCOUNT, REGION,
};

/// The status AWS answers an input-constraint refusal with.
const REFUSED_STATUS: u16 = 400;

/// The error code it carries (`__type` on this service's awsJson1_1 envelope).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The token the framework writes where AWS writes nothing: no clause of this service may
/// carry it.
const ABSENT_VALUE_TOKEN: &str = "Value null at";

/// A well-formed ARN of this service, for the members of a row that are not the one under
/// test, so each row leaves exactly one required member absent.
fn personalize_arn(kind: &str, name: &str) -> String {
    format!("arn:aws:personalize:{REGION}:{ACCOUNT}:{kind}/{name}")
}

/// A well-formed IAM role ARN, which `com.amazonaws.personalize#RoleArn` admits.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{name}")
}

/// The sentence AWS states for `count` constraint violations.
fn envelope(count: usize, clauses: &[String]) -> String {
    let word = if count == 1 { "error" } else { "errors" };
    format!("{count} validation {word} detected: {}", clauses.join("; "))
}

/// The clause for one absent required member: the member path and the requirement, and no
/// value at all.
fn absent_clause(member: &str) -> String {
    format!("Value at '{member}' failed to satisfy constraint: Member must not be null")
}

/// One row: a request leaving exactly one `@required` member out.
struct AbsentRow {
    case: &'static str,
    operation: &'static str,
    body: Value,
    /// The member path the clause names, as the validating walk spells it.
    member: &'static str,
}

fn rows() -> Vec<AbsentRow> {
    let dataset_arn = personalize_arn("dataset", "absent-member-dataset");
    let group_arn = personalize_arn("dataset-group", "absent-member-group");
    let source = json!({"dataLocation": "s3://absent-member-bucket/interactions.csv"});
    vec![
        // The recorded case: an import job without the dataset it imports into.
        AbsentRow {
            case: "an import job without datasetArn",
            operation: "CreateDatasetImportJob",
            body: json!({"jobName": "absent-member-import", "dataSource": source.clone()}),
            member: "datasetArn",
        },
        // The same operation, missing the member that names the job instead.
        AbsentRow {
            case: "an import job without jobName",
            operation: "CreateDatasetImportJob",
            body: json!({"datasetArn": dataset_arn, "dataSource": source}),
            member: "jobName",
        },
        // A STRUCTURE member, which has no scalar rendering a clause could quote even when
        // it is present.
        AbsentRow {
            case: "an import job without dataSource",
            operation: "CreateDatasetImportJob",
            body: json!({
                "jobName": "absent-member-source",
                "datasetArn": personalize_arn("dataset", "absent-member-source"),
            }),
            member: "dataSource",
        },
        // A long string member on another create.
        AbsentRow {
            case: "a schema without its Avro document",
            operation: "CreateSchema",
            body: json!({"name": "absent-member-schema"}),
            member: "schema",
        },
        // A READ, whose only member is the ARN it resolves: the clause is the same sentence
        // before any lookup happens.
        AbsentRow {
            case: "a dataset-group read without its ARN",
            operation: "DescribeDatasetGroup",
            body: json!({}),
            member: "datasetGroupArn",
        },
        // A LIST member, likewise with no scalar rendering.
        AbsentRow {
            case: "a metric attribution without its metrics",
            operation: "CreateMetricAttribution",
            body: json!({
                "name": "absent-member-metrics",
                "datasetGroupArn": group_arn.clone(),
                "metricsOutputConfig": {"roleArn": role_arn("absent-member-metrics")},
            }),
            member: "metrics",
        },
        // A member one level DOWN, inside a structure the request did carry.
        AbsentRow {
            case: "a metric attribution whose output configuration carries no role",
            operation: "CreateMetricAttribution",
            body: json!({
                "name": "absent-member-role",
                "datasetGroupArn": group_arn.clone(),
                "metrics": [{
                    "eventType": "watch",
                    "metricName": "absentMemberWatches",
                    "expression": "SAMPLECOUNT()",
                }],
                "metricsOutputConfig": {
                    "s3DataDestination": {"path": "s3://absent-member-bucket/metrics/"},
                },
            }),
            member: "metricsOutputConfig.roleArn",
        },
        // A member of a LIST's element, the deepest position this model reaches.
        AbsentRow {
            case: "a metric attribution whose first metric carries no event type",
            operation: "CreateMetricAttribution",
            body: json!({
                "name": "absent-member-event-type",
                "datasetGroupArn": group_arn,
                "metrics": [{
                    "metricName": "absentMemberWatches",
                    "expression": "SAMPLECOUNT()",
                }],
                "metricsOutputConfig": {"roleArn": role_arn("absent-member-event-type")},
            }),
            member: "metrics.1.member.eventType",
        },
        // A tag write, whose two required members are an ARN and a list: the list is absent.
        AbsentRow {
            case: "a tag write without the tags to write",
            operation: "TagResource",
            body: json!({"resourceArn": personalize_arn("dataset-group", "absent-member-tagged")}),
            member: "tags",
        },
    ]
}

#[tokio::test]
async fn an_absent_required_member_is_stated_with_no_value_at_all() {
    let emulator = Emulator::new();

    for row in rows() {
        let AbsentRow {
            case,
            operation,
            body,
            member,
        } = row;
        let (status, answered) = emulator.call(operation, body).await;
        assert_eq!(
            status, REFUSED_STATUS,
            "case {case:?}: expected {operation} to answer HTTP {REFUSED_STATUS}, got {status} \
             {answered:?}"
        );
        assert!(
            error_code(&answered).contains(VALIDATION_EXCEPTION),
            "case {case:?}: expected {operation} to answer {VALIDATION_EXCEPTION}, got {answered:?}"
        );
        let message = error_message(&answered);
        let expected = envelope(1, &[absent_clause(member)]);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        assert!(
            !message.contains(ABSENT_VALUE_TOKEN),
            "case {case:?}: expected no {ABSENT_VALUE_TOKEN:?} token, got {message:?}"
        );
    }
}

#[tokio::test]
async fn an_absent_member_is_stated_before_a_value_another_member_broke() {
    let emulator = Emulator::new();

    // An absent member is found as the request is READ, before any value is checked against
    // its constraints, so a request that both omits one required member and carries a value
    // outside another's expression is stated as the absence alone — with no value token in
    // front of the member path, and nothing of the value the other member did carry.
    let case = "an import job with no dataset and a job name outside its expression";
    let (status, answered) = emulator
        .call(
            "CreateDatasetImportJob",
            json!({
                "jobName": "-absent-member-pair",
                "dataSource": {"dataLocation": "s3://absent-member-bucket/pair.csv"},
            }),
        )
        .await;
    assert_eq!(
        status, REFUSED_STATUS,
        "case {case:?}: expected HTTP {REFUSED_STATUS}, got {status} {answered:?}"
    );
    let message = error_message(&answered);
    let expected = envelope(1, &[absent_clause("datasetArn")]);
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
    assert!(
        !message.contains("-absent-member-pair"),
        "case {case:?}: expected the sentence to echo nothing of the job name, got {message:?}"
    );
}

#[tokio::test]
async fn a_member_that_arrived_still_echoes_the_value_its_constraint_refused() {
    let emulator = Emulator::new();

    // The rule above is the ABSENCE class's alone: a member the request DID carry is still
    // stated with the value the caller sent, so a name past its `@length` maximum (1..63 on
    // `com.amazonaws.personalize#Name`) echoes the 64 characters that broke it.
    let case = "a schema named with one character more than the maximum";
    let name = "a".repeat(64);
    let (status, answered) = emulator
        .call(
            "CreateSchema",
            json!({"name": name, "schema": "{\"type\":\"record\"}"}),
        )
        .await;
    assert_eq!(
        status, REFUSED_STATUS,
        "case {case:?}: expected HTTP {REFUSED_STATUS}, got {status} {answered:?}"
    );
    let message = error_message(&answered);
    let expected = envelope(
        1,
        &[format!(
            "Value '{name}' at 'name' failed to satisfy constraint: Member must have length \
             less than or equal to 63"
        )],
    );
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
}

#[tokio::test]
async fn an_import_job_naming_no_service_role_is_refused_before_the_dataset_is_resolved() {
    let emulator = Emulator::new();

    // `roleArn` is the one member of this operation the model leaves optional while the
    // service requires it ("you must specify an IAM service role that has permission to read
    // from the data source" — `smithy_query(query="doc", shape="CreateDatasetImportJob")`),
    // so its absence is refused by the service's own sentence rather than the boundary's
    // constraint envelope — and before the dataset the request names is resolved, which is
    // what a request pointing at a dataset nothing holds shows.
    let case = "an import job naming no service role";
    let (status, answered) = emulator
        .call(
            "CreateDatasetImportJob",
            json!({
                "jobName": "absent-member-role-arn",
                "datasetArn": personalize_arn("dataset", "absent-member-role-arn/INTERACTIONS"),
                "dataSource": {"dataLocation": "s3://absent-member-bucket/role.csv"},
            }),
        )
        .await;
    assert_eq!(
        status, REFUSED_STATUS,
        "case {case:?}: expected HTTP {REFUSED_STATUS}, got {status} {answered:?}"
    );
    assert!(
        error_code(&answered).contains("InvalidInputException"),
        "case {case:?}: expected InvalidInputException, got {answered:?}"
    );
    let message = error_message(&answered);
    assert_eq!(
        message, MISSING_ROLE_MESSAGE,
        "case {case:?}: expected the role sentence, got {message:?}"
    );
}

#[tokio::test]
async fn an_import_job_that_names_a_service_role_is_judged_against_the_store() {
    let emulator = Emulator::new();

    // The same request WITH a role gets past that requirement and is answered by the lookup
    // it asks for: the check is about the member the request carried, not about the
    // operation. (This service answers every client error with the awsJson protocol's one
    // client status, which `client_error_status.rs` pins, so the status alone does not tell
    // the two refusals apart — the code and the sentence do.)
    let case = "an import job naming a service role and a dataset nothing holds";
    let arn = personalize_arn("dataset", "absent-member-missing-dataset/INTERACTIONS");
    let (status, answered) = emulator
        .call(
            "CreateDatasetImportJob",
            json!({
                "jobName": "absent-member-with-role",
                "datasetArn": arn.clone(),
                "dataSource": {"dataLocation": "s3://absent-member-bucket/role.csv"},
                "roleArn": role_arn("absent-member-with-role"),
            }),
        )
        .await;
    assert_eq!(
        status, REFUSED_STATUS,
        "case {case:?}: expected HTTP {REFUSED_STATUS}, got {status} {answered:?}"
    );
    assert!(
        error_code(&answered).contains("ResourceNotFoundException"),
        "case {case:?}: expected ResourceNotFoundException, got {answered:?}"
    );
    let message = error_message(&answered);
    assert_eq!(
        message,
        format!("The given dataset does not exist: {arn}"),
        "case {case:?}: expected the dataset lookup's sentence, got {message:?}"
    );
}

/// What this service answers a request that needs an IAM role and names none — the same
/// sentence whether the role is the one a job reads its data under or the one a KMS key has
/// to arrive with.
///
/// Written out here rather than read from `crate::state` for this file's reason: a test
/// asserting the emulator's own constant would pass whatever that constant said.
const MISSING_ROLE_MESSAGE: &str = "Please provide a valid Role ARN";

/// The other direction of the dataset group's documented pair: a role named without the KMS
/// key it is only valid alongside. Written out here for the same reason.
const MISSING_KMS_KEY_MESSAGE: &str =
    "Provide a non-empty value for kms key arn for the provided role.";

/// A well-formed KMS key ARN, which `com.amazonaws.personalize#KmsKeyArn` admits: its
/// expression (`^arn:aws.*:kms:.*:[0-9]{12}:key/`, from
/// `smithy_query(query="shape", shape="KmsKeyArn")`) fixes neither the partition suffix nor
/// the region, so a row may vary both.
fn kms_key_arn(partition: &str, region: &str, key_id: &str) -> String {
    format!("arn:{partition}:kms:{region}:{ACCOUNT}:key/{key_id}")
}

/// A role ARN in a named partition, which `com.amazonaws.personalize#RoleArn`'s expression
/// (`^arn:([a-z\d-]+):iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$`) admits alongside a path
/// and the punctuation its last character class lists.
fn partition_role_arn(partition: &str, path_and_name: &str) -> String {
    format!("arn:{partition}:iam::{ACCOUNT}:role/{path_and_name}")
}

/// One row: a dataset-group create carrying exactly ONE half of the pair, never the other.
struct PairingRow {
    case: &'static str,
    body: Value,
    /// The ARN the request DID carry: the sentence may echo no part of it.
    supplied: String,
    expected: &'static str,
}

fn pairing_rows() -> Vec<PairingRow> {
    let recorded_key = kms_key_arn("aws", REGION, "11111111-2222-3333-4444-555555555555");
    let gov_key = kms_key_arn("aws-us-gov", "us-gov-west-1", "mrk-9f0e1d2c3b4a5968");
    let cn_key = kms_key_arn("aws-cn", "cn-north-1", "0a1b2c3d-4e5f-6071-8293-a4b5c6d7e8f9");
    let plain_role = role_arn("PairingKeyAccess");
    let path_role = partition_role_arn("aws", "service-role/PairingPathAccess");
    let punctuated_role = partition_role_arn("aws-us-gov", "Pairing.Access+Role@example.com");
    vec![
        // The recorded case: a key with no role at all.
        PairingRow {
            case: "a key without a role",
            body: json!({"name": "pairing-key-only", "kmsKeyArn": recorded_key.clone()}),
            supplied: recorded_key,
            expected: MISSING_ROLE_MESSAGE,
        },
        // The other recorded direction: a role with no key.
        PairingRow {
            case: "a role without a key",
            body: json!({"name": "pairing-role-only", "roleArn": plain_role.clone()}),
            supplied: plain_role,
            expected: MISSING_KMS_KEY_MESSAGE,
        },
        // A key in another partition and region, on a DOMAIN group: neither the shape of
        // the value nor the rest of the request changes the sentence.
        PairingRow {
            case: "a multi-Region key of another partition without a role, on a domain group",
            body: json!({
                "name": "pairing-gov-key-only",
                "domain": "ECOMMERCE",
                "kmsKeyArn": gov_key.clone(),
            }),
            supplied: gov_key,
            expected: MISSING_ROLE_MESSAGE,
        },
        // A key in a third partition, on a create that also carries tags.
        PairingRow {
            case: "a key of a third partition without a role, on a tagged create",
            body: json!({
                "name": "pairing-cn-key-only",
                "kmsKeyArn": cn_key.clone(),
                "tags": [{"tagKey": "team", "tagValue": "pairing"}],
            }),
            supplied: cn_key,
            expected: MISSING_ROLE_MESSAGE,
        },
        // A role carrying a PATH, on a domain group with tags.
        PairingRow {
            case: "a service role with a path, without a key",
            body: json!({
                "name": "pairing-path-role-only",
                "domain": "VIDEO_ON_DEMAND",
                "roleArn": path_role.clone(),
                "tags": [{"tagKey": "team", "tagValue": "pairing"}],
            }),
            supplied: path_role,
            expected: MISSING_KMS_KEY_MESSAGE,
        },
        // A role of another partition, named with the punctuation its expression admits.
        PairingRow {
            case: "a punctuated role of another partition, without a key",
            body: json!({
                "name": "pairing-punctuated-role-only",
                "roleArn": punctuated_role.clone(),
            }),
            supplied: punctuated_role,
            expected: MISSING_KMS_KEY_MESSAGE,
        },
    ]
}

#[tokio::test]
async fn a_dataset_group_naming_one_half_of_the_key_pair_reads_the_missing_half_s_sentence() {
    let emulator = Emulator::new();

    // `kmsKeyArn` and `roleArn` are documented as a pair in both directions ("If you
    // specify a KMS key, you must also include an Identity and Access Management (IAM) role
    // that has permission to access the key" — `smithy_query(query="doc",
    // shape="CreateDatasetGroup")`; "Supplying an IAM role is only valid when also
    // specifying a KMS key" — the same model's `CreateDatasetGroupRequest$roleArn`), and the
    // model leaves BOTH optional, so each mis-pairing is refused by this service's own fixed
    // sentence for the half the request left out rather than by the boundary's envelope.
    for row in pairing_rows() {
        let PairingRow {
            case,
            body,
            supplied,
            expected,
        } = row;
        let (status, answered) = emulator.call("CreateDatasetGroup", body).await;
        assert_eq!(
            status, REFUSED_STATUS,
            "case {case:?}: expected HTTP {REFUSED_STATUS}, got {status} {answered:?}"
        );
        assert!(
            error_code(&answered).contains("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {answered:?}"
        );
        let message = error_message(&answered);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        assert!(
            !message.contains(&supplied),
            "case {case:?}: expected the sentence to echo nothing of {supplied:?}, got \
             {message:?}"
        );
    }

    // None of those refusals stored a group: the pairing is judged before anything is
    // written.
    let listed = list_all(&emulator, "ListDatasetGroups", "datasetGroups", None, None).await;
    assert!(
        listed.is_empty(),
        "case \"after the refused pairings\": expected no dataset groups, got {listed:?}"
    );
}

#[tokio::test]
async fn a_dataset_group_naming_both_halves_of_the_key_pair_is_created_with_them() {
    let emulator = Emulator::new();

    // The check is about the PAIR, not about either member: a create naming both is served,
    // and both reach the group a later read reports.
    let case = "a key and the role that accesses it";
    let key = kms_key_arn("aws", REGION, "66666666-7777-8888-9999-aaaaaaaaaaaa");
    let role = role_arn("PairingBothHalves");
    let (status, created) = emulator
        .call(
            "CreateDatasetGroup",
            json!({"name": "pairing-both-halves", "roleArn": role, "kmsKeyArn": key}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateDatasetGroup to answer 200, got {status} {created:?}"
    );
    let arn = created["datasetGroupArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a datasetGroupArn, got {created:?}"))
        .to_string();

    let (status, described) = emulator
        .call("DescribeDatasetGroup", json!({"datasetGroupArn": arn}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeDatasetGroup to answer 200, got {status} {described:?}"
    );
    let group = &described["datasetGroup"];
    assert_eq!(
        group["roleArn"].as_str(),
        Some(role.as_str()),
        "case {case:?}: expected the created roleArn, got {group:?}"
    );
    assert_eq!(
        group["kmsKeyArn"].as_str(),
        Some(key.as_str()),
        "case {case:?}: expected the created kmsKeyArn, got {group:?}"
    );
}

#[tokio::test]
async fn a_request_carrying_every_required_member_is_not_refused_by_this_rule() {
    let emulator = Emulator::new();

    // The rendering above changes how a refusal READS; the check itself still runs the
    // model's `@required` members as written, so a request that carries them all is served.
    let case = "a schema carrying both of its required members";
    let (status, answered) = emulator
        .call(
            "CreateSchema",
            json!({
                "name": "absent-member-complete",
                "schema": crate::dataset_group_lifecycle::avro_schema("Interactions"),
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateSchema to answer 200, got {status} {answered:?}"
    );
    assert!(
        !error_message(&answered).contains("Member must not be null"),
        "case {case:?}: expected no constraint clause, got {answered:?}"
    );
}
