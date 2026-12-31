// SPDX-License-Identifier: CC0-1.0

//! The EFFECTIVE engine settings an endpoint runs with, as every operation that answers with
//! an `Endpoint` reports them: `CreateEndpoint`, `DescribeEndpoints` and `DeleteEndpoint`.
//!
//! Three rules are asserted here, each over a SET of endpoints:
//!
//! 1. A request names some of the settings its engine publishes and leaves the rest unnamed;
//!    the endpoint still runs with the value DMS applies for every setting it states a default
//!    for ("the default value of the endpoint setting if no value is specified using
//!    CreateEndpoint or ModifyEndpoint", `EndpointSetting$DefaultValue`), so a read reports the
//!    supplied value where the request named one and the default where it did not.
//! 2. The same effective settings are published as the endpoint's `ExtraConnectionAttributes`
//!    — "each attribute is specified as a name-value pair associated by an equal sign (=).
//!    Multiple attributes are separated by a semicolon (;) with no additional white space"
//!    (`CreateEndpoint$ExtraConnectionAttributes`) — for an endpoint whose bag the request did
//!    not write itself; a bag the request DID write is reported as written.
//! 3. An endpoint has ONE service access role, so its own `ServiceAccessRoleArn` reports the
//!    role the request named wherever it named it: on the endpoint or inside the engine
//!    settings structure that carries a copy of the member.
//!
//! Every case drives the real wire path through the router, so what is asserted is what a
//! client sees.

use serde_json::{json, Value};

use crate::migration_task_slice::{text, Emulator};

/// Stands, in a row's expectation, for the endpoint's own `KmsKeyId`: an endpoint that named
/// no key is given the Region's default DMS key, which is minted per run, so a row names the
/// key by this placeholder and the case substitutes the one the endpoint reported.
const ENDPOINT_KMS_KEY: &str = "<the endpoint's own KmsKeyId>";

/// One endpoint the effective settings are asserted over.
struct Case {
    /// What this row varies.
    name: &'static str,
    /// The `EngineName` the request carries.
    engine_name: &'static str,
    /// The `EndpointType` the request carries, in the lowercase request form.
    endpoint_type: &'static str,
    /// The `Endpoint` member the engine's settings are reported under, or `None` for a row
    /// that asserts no settings structure.
    settings_member: Option<&'static str>,
    /// Request members beyond `EndpointIdentifier`/`EndpointType`/`EngineName`.
    extra: Value,
    /// The settings structure every read must report, member for member: a member this does
    /// not name must not be invented either.
    expected_settings: Value,
    /// The `ExtraConnectionAttributes` every read must report, or `None` for an endpoint whose
    /// engine publishes no rendering.
    expected_attributes: Option<&'static str>,
}

/// The rows differ along what the rules generalise over: which settings the request names and
/// which it leaves to the defaults, the shape of each defaulted value (an enum token, a
/// delimiter string, a flag, an encryption key), whether a setting's default is conditioned on
/// another setting, whether the request writes its own attribute bag, and the engine family the
/// settings belong to.
///
/// The defaults each row expects are the ones the settings' own model documentation states
/// (`smithy_query(query="shape", shape="S3Settings,MongoDbSettings")`): "NONE (the default)"
/// (`CompressionType`), "The default is a comma" (`CsvDelimiter`), "The default is a carriage
/// return (\n)" (`CsvRowDelimiter`), "This parameter defaults to true" (`EnableStatistics`),
/// "The default value is false" (`DatePartitionEnabled`), "The default value is YYYYMMDD"
/// (`DatePartitionSequence`), "The default value is SLASH" (`DatePartitionDelimiter`),
/// "Default value is "false"" (`ExtractDocId`) and "then DMS uses your default encryption key"
/// (`MongoDbSettings$KmsKeyId`).
fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "an S3 target that names only its bucket",
            engine_name: "s3",
            endpoint_type: "target",
            settings_member: Some("S3Settings"),
            extra: json!({
                "S3Settings": { "BucketName": "landing", "BucketFolder": "cdc" },
            }),
            expected_settings: json!({
                "BucketName": "landing",
                "BucketFolder": "cdc",
                "CompressionType": "NONE",
                "CsvDelimiter": ",",
                "CsvRowDelimiter": "\\n",
                "EnableStatistics": true,
                "DatePartitionEnabled": false,
            }),
            expected_attributes: Some(
                "bucketFolder=cdc;bucketName=landing;compressionType=NONE;csvDelimiter=,;\
                 csvRowDelimiter=\\n;datePartitionEnabled=false;",
            ),
        },
        Case {
            // `DatePartitionDelimiterValue` models SLASH | UNDERSCORE | DASH | NONE and
            // `DatePartitionSequenceValue` models YYYYMMDD | YYYYMMDDHH | YYYYMM | MMYYYYDD |
            // DDMMYYYY; DMS holds the token it admits in its own case and publishes it in the
            // bag upper-cased.
            name: "an S3 target that partitions, naming the delimiter and the sequence",
            engine_name: "s3",
            endpoint_type: "target",
            settings_member: Some("S3Settings"),
            extra: json!({
                "S3Settings": {
                    "BucketName": "partitioned",
                    "DatePartitionEnabled": true,
                    "DatePartitionDelimiter": "DASH",
                    "DatePartitionSequence": "DDMMYYYY",
                },
            }),
            expected_settings: json!({
                "BucketName": "partitioned",
                "CompressionType": "NONE",
                "CsvDelimiter": ",",
                "CsvRowDelimiter": "\\n",
                "EnableStatistics": true,
                "DatePartitionEnabled": true,
                "DatePartitionDelimiter": "dash",
                "DatePartitionSequence": "ddmmyyyy",
            }),
            expected_attributes: Some(
                "bucketName=partitioned;compressionType=NONE;csvDelimiter=,;\
                 csvRowDelimiter=\\n;datePartitionDelimiter=DASH;datePartitionEnabled=true;\
                 datePartitionSequence=DDMMYYYY;",
            ),
        },
        Case {
            // "Use this parameter when DatePartitionedEnabled is set to true"
            // (`DatePartitionSequence`, `DatePartitionDelimiter`): an endpoint that partitions
            // and names neither runs with the defaults those two state.
            name: "an S3 target that partitions and names neither delimiter nor sequence",
            engine_name: "s3",
            endpoint_type: "target",
            settings_member: Some("S3Settings"),
            extra: json!({
                "S3Settings": { "BucketName": "defaulted", "DatePartitionEnabled": true },
            }),
            expected_settings: json!({
                "BucketName": "defaulted",
                "CompressionType": "NONE",
                "CsvDelimiter": ",",
                "CsvRowDelimiter": "\\n",
                "EnableStatistics": true,
                "DatePartitionEnabled": true,
                "DatePartitionDelimiter": "slash",
                "DatePartitionSequence": "yyyymmdd",
            }),
            expected_attributes: Some(
                "bucketName=defaulted;compressionType=NONE;csvDelimiter=,;\
                 csvRowDelimiter=\\n;datePartitionDelimiter=SLASH;datePartitionEnabled=true;\
                 datePartitionSequence=YYYYMMDD;",
            ),
        },
        Case {
            // Every setting the defaults above would have filled, named by the request
            // instead: what the request carries is what the endpoint runs with.
            // `CompressionTypeValue` models none | gzip.
            name: "an S3 target that names every defaulted setting itself",
            engine_name: "s3",
            endpoint_type: "target",
            settings_member: Some("S3Settings"),
            extra: json!({
                "S3Settings": {
                    "BucketName": "named",
                    "CompressionType": "gzip",
                    "CsvDelimiter": "|",
                    "CsvRowDelimiter": "\\r\\n",
                    "EnableStatistics": false,
                    "DatePartitionEnabled": false,
                },
            }),
            expected_settings: json!({
                "BucketName": "named",
                "CompressionType": "gzip",
                "CsvDelimiter": "|",
                "CsvRowDelimiter": "\\r\\n",
                "EnableStatistics": false,
                "DatePartitionEnabled": false,
            }),
            expected_attributes: Some(
                "bucketName=named;compressionType=GZIP;csvDelimiter=|;csvRowDelimiter=\\r\\n;\
                 datePartitionEnabled=false;",
            ),
        },
        Case {
            name: "a MongoDB source that names none of its settings",
            engine_name: "mongodb",
            endpoint_type: "source",
            settings_member: Some("MongoDbSettings"),
            extra: json!({ "ServerName": "mongo.example.internal", "Port": 27017 }),
            expected_settings: json!({
                "ServerName": "mongo.example.internal",
                "Port": 27017,
                "AuthType": "password",
                "AuthMechanism": "default",
                "ExtractDocId": "false",
                "KmsKeyId": ENDPOINT_KMS_KEY,
            }),
            expected_attributes: Some("authMechanism=DEFAULT;authType=PASSWORD;extractDocId=false;"),
        },
        Case {
            // `AuthMechanismValue` models default | mongodb_cr | scram_sha_1 and
            // `AuthTypeValue` models no | password.
            name: "a MongoDB source that names its authentication itself",
            engine_name: "mongodb",
            endpoint_type: "source",
            settings_member: Some("MongoDbSettings"),
            extra: json!({
                "MongoDbSettings": {
                    "AuthType": "no",
                    "AuthMechanism": "scram_sha_1",
                    "ExtractDocId": "true",
                    "KmsKeyId": "alias/aws/dms",
                },
            }),
            expected_settings: json!({
                "AuthType": "no",
                "AuthMechanism": "scram_sha_1",
                "ExtractDocId": "true",
                "KmsKeyId": "alias/aws/dms",
            }),
            expected_attributes: Some(
                "authMechanism=SCRAM_SHA_1;authType=NO;extractDocId=true;",
            ),
        },
        Case {
            // "Additional attributes associated with the connection"
            // (`CreateEndpoint$ExtraConnectionAttributes`): a bag the caller wrote is the
            // caller's, and is reported back as written rather than replaced by a rendering.
            name: "an S3 target that writes its own attribute bag",
            engine_name: "s3",
            endpoint_type: "target",
            settings_member: Some("S3Settings"),
            extra: json!({
                "S3Settings": { "BucketName": "written" },
                "ExtraConnectionAttributes": "bucketFolder=own;csvDelimiter=|;",
            }),
            expected_settings: json!({
                "BucketName": "written",
                "CompressionType": "NONE",
                "CsvDelimiter": ",",
                "CsvRowDelimiter": "\\n",
                "EnableStatistics": true,
                "DatePartitionEnabled": false,
            }),
            expected_attributes: Some("bucketFolder=own;csvDelimiter=|;"),
        },
        Case {
            // An engine DMS publishes no rendering for carries no bag at all: an attribute
            // string invented for it would name attributes DMS publishes nowhere.
            name: "a MySQL source, whose engine publishes no rendering",
            engine_name: "mysql",
            endpoint_type: "source",
            settings_member: Some("MySQLSettings"),
            extra: json!({ "ServerName": "mysql.example.internal", "Port": 3306 }),
            expected_settings: json!({
                "ServerName": "mysql.example.internal",
                "Port": 3306,
                "AuthenticationMethod": "password",
            }),
            expected_attributes: None,
        },
    ]
}

/// `expected` with every [`ENDPOINT_KMS_KEY`] placeholder replaced by `kms_key_id`.
fn with_endpoint_key(expected: &Value, kms_key_id: &str) -> Value {
    match expected {
        Value::String(text) if text == ENDPOINT_KMS_KEY => Value::String(kms_key_id.to_string()),
        Value::Object(members) => Value::Object(
            members
                .iter()
                .map(|(name, value)| (name.clone(), with_endpoint_key(value, kms_key_id)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Assert `endpoint` reports the settings structure and the attribute bag `case` expects.
fn assert_effective(case: &Case, read: &str, endpoint: &Value) {
    let kms_key_id = text(endpoint, "/KmsKeyId");
    if let Some(member) = case.settings_member {
        let actual = endpoint.get(member).unwrap_or(&Value::Null);
        let expected = with_endpoint_key(&case.expected_settings, &kms_key_id);
        assert_eq!(
            actual, &expected,
            "case {:?} read through {read}: expected {member} to report exactly {expected}, got \
             {actual}",
            case.name
        );
    }
    let attributes = endpoint
        .get("ExtraConnectionAttributes")
        .and_then(Value::as_str);
    assert_eq!(
        attributes,
        case.expected_attributes,
        "case {:?} read through {read}: expected ExtraConnectionAttributes {:?}, got \
         {attributes:?}",
        case.name,
        case.expected_attributes
    );
}

#[tokio::test]
async fn every_read_reports_the_settings_the_endpoint_runs_with() {
    let emulator = Emulator::new();

    for (index, case) in cases().into_iter().enumerate() {
        let identifier = format!("eff-ep-{index}");
        let mut request = json!({
            "EndpointIdentifier": identifier,
            "EndpointType": case.endpoint_type,
            "EngineName": case.engine_name,
        });
        for (name, value) in case
            .extra
            .as_object()
            .expect("the table's request members are objects")
        {
            request[name] = value.clone();
        }

        let created = emulator.ok(case.name, "CreateEndpoint", &request).await;
        let endpoint = created.get("Endpoint").cloned().unwrap_or(Value::Null);
        assert_effective(&case, "CreateEndpoint", &endpoint);
        let arn = text(&endpoint, "/EndpointArn");

        // The create and the describe answer from the same projection, member for member.
        let described = emulator
            .ok(
                case.name,
                "DescribeEndpoints",
                &json!({ "Filters": [{ "Name": "endpoint-arn", "Values": [arn] }] }),
            )
            .await;
        let listed = described
            .pointer("/Endpoints/0")
            .cloned()
            .unwrap_or(Value::Null);
        assert_effective(&case, "DescribeEndpoints", &listed);
        assert_eq!(
            listed, endpoint,
            "case {:?}: expected DescribeEndpoints to report the endpoint CreateEndpoint \
             returned, got {described}",
            case.name
        );

        // "The endpoint that was deleted" carries the same settings on its way out.
        let deleted = emulator
            .ok(case.name, "DeleteEndpoint", &json!({ "EndpointArn": arn }))
            .await;
        let echoed = deleted.get("Endpoint").cloned().unwrap_or(Value::Null);
        assert_effective(&case, "DeleteEndpoint", &echoed);
    }
}

/// One place a request can name the service access role, and the settings member that carries
/// the copy.
struct RoleCase {
    /// What this row varies.
    name: &'static str,
    /// The `EngineName` the endpoint runs.
    engine_name: &'static str,
    /// Request members beyond `EndpointIdentifier`/`EndpointType`/`EngineName`.
    extra: Value,
    /// The role every read must report on the endpoint's own `ServiceAccessRoleArn`.
    expected_role: Option<&'static str>,
}

/// The role ARN a row names on the endpoint itself.
const ENDPOINT_ROLE: &str = "arn:aws:iam::000000000000:role/dms-endpoint";

/// The role ARN a row names inside an engine settings structure.
const SETTINGS_ROLE: &str = "arn:aws:iam::000000000000:role/dms-settings";

/// The members this service's model declares a `ServiceAccessRoleArn` on, each documented the
/// same way — "The role must allow the iam:PassRole action" — so each row is one place the one
/// role of an endpoint can be named.
fn role_cases() -> Vec<RoleCase> {
    vec![
        RoleCase {
            name: "the endpoint's own ServiceAccessRoleArn",
            engine_name: "kinesis",
            extra: json!({ "ServiceAccessRoleArn": ENDPOINT_ROLE }),
            expected_role: Some(ENDPOINT_ROLE),
        },
        RoleCase {
            name: "KinesisSettings.ServiceAccessRoleArn",
            engine_name: "kinesis",
            extra: json!({
                "KinesisSettings": {
                    "StreamArn": "arn:aws:kinesis:us-east-1:000000000000:stream/changes",
                    "ServiceAccessRoleArn": SETTINGS_ROLE,
                },
            }),
            expected_role: Some(SETTINGS_ROLE),
        },
        RoleCase {
            name: "S3Settings.ServiceAccessRoleArn",
            engine_name: "s3",
            extra: json!({
                "S3Settings": { "BucketName": "roled", "ServiceAccessRoleArn": SETTINGS_ROLE },
            }),
            expected_role: Some(SETTINGS_ROLE),
        },
        RoleCase {
            name: "DynamoDbSettings.ServiceAccessRoleArn",
            engine_name: "dynamodb",
            extra: json!({ "DynamoDbSettings": { "ServiceAccessRoleArn": SETTINGS_ROLE } }),
            expected_role: Some(SETTINGS_ROLE),
        },
        RoleCase {
            // The endpoint's own member is the one the request carried first, so it is the one
            // the endpoint reports.
            name: "both the endpoint's member and the settings copy",
            engine_name: "kinesis",
            extra: json!({
                "ServiceAccessRoleArn": ENDPOINT_ROLE,
                "KinesisSettings": { "ServiceAccessRoleArn": SETTINGS_ROLE },
            }),
            expected_role: Some(ENDPOINT_ROLE),
        },
        RoleCase {
            name: "an endpoint that names no role at all",
            engine_name: "kinesis",
            extra: json!({
                "KinesisSettings": {
                    "StreamArn": "arn:aws:kinesis:us-east-1:000000000000:stream/unroled",
                },
            }),
            expected_role: None,
        },
    ]
}

#[tokio::test]
async fn an_endpoint_reports_the_role_wherever_the_request_named_it() {
    let emulator = Emulator::new();

    for (index, case) in role_cases().into_iter().enumerate() {
        let identifier = format!("role-ep-{index}");
        let mut request = json!({
            "EndpointIdentifier": identifier,
            "EndpointType": "target",
            "EngineName": case.engine_name,
        });
        for (name, value) in case
            .extra
            .as_object()
            .expect("the table's request members are objects")
        {
            request[name] = value.clone();
        }

        let created = emulator.ok(case.name, "CreateEndpoint", &request).await;
        let arn = text(&created, "/Endpoint/EndpointArn");
        let described = emulator
            .ok(
                case.name,
                "DescribeEndpoints",
                &json!({ "Filters": [{ "Name": "endpoint-arn", "Values": [arn] }] }),
            )
            .await;
        let deleted = emulator
            .ok(case.name, "DeleteEndpoint", &json!({ "EndpointArn": arn }))
            .await;

        for (read, reported) in [
            ("CreateEndpoint", created.pointer("/Endpoint/ServiceAccessRoleArn")),
            (
                "DescribeEndpoints",
                described.pointer("/Endpoints/0/ServiceAccessRoleArn"),
            ),
            ("DeleteEndpoint", deleted.pointer("/Endpoint/ServiceAccessRoleArn")),
        ] {
            let reported = reported.and_then(Value::as_str);
            assert_eq!(
                reported, case.expected_role,
                "case {:?} read through {read}: expected ServiceAccessRoleArn {:?}, got \
                 {reported:?}",
                case.name, case.expected_role
            );
        }
    }
}
