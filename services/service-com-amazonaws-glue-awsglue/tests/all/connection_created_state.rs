// SPDX-License-Identifier: CC0-1.0

//! The state a WRITTEN Glue connection carries, and what follows from it.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rules under test:
//!
//! * a connection definition is written synchronously, so `CreateConnection` reports the
//!   creation request `READY` ("the status of the connection creation request") the moment it
//!   is stored; a read reports a validation state (`Connection$Status` — "the status of the
//!   connection. Can be one of: `READY`, `IN_PROGRESS`, or `FAILED`") only for a connection the
//!   service VALIDATES, which is a unified connection, and none at all for a legacy kind
//!   nothing validates; nothing reached the data source either way, so no `StatusReason` and no
//!   `LastConnectionValidationTime` is reported beside it;
//! * `Connection$AuthenticationConfiguration` is the configuration the create stated, or —
//!   for a type the service reaches with the caller's own identity alone, which leaves a
//!   create nothing to state — the one the service supplies for that type;
//! * `Connection$CompatibleComputeEnvironments` ("a list of compute environments compatible
//!   with the connection") is the Glue runtimes the type's connector is published for, with
//!   the federated-catalog environment dropped where the type is published for another beside
//!   it — a catalog federation reaches the source through the federation registered for it
//!   rather than through the connection — and kept where it is the only environment published
//!   for the type at all;
//! * `Connection$ConnectionSchemaVersion` is 2 — "version 2 supports properties for specific
//!   compute environments" — for a definition the version 1 schema cannot express: one
//!   carrying per-compute-environment property maps, or one of a per-source connector kind,
//!   whose properties the service states per compute environment rather than as the
//!   `ConnectionParameters` `ConnectionInput$ConnectionType` documents for a legacy kind;
//! * `TestConnection` "validates the service credentials that you provide", so a connection
//!   that provides none — the service authorizes it with the caller's identity — has nothing
//!   to validate and is answered with the empty 200 its output shape models, while one
//!   carrying credentials earns the report that no data source was reached.
//!
//! The recorded case — a `DYNAMODB` connection created with no authentication configuration,
//! read back and then tested — is one row of the table below; the rows differ along the
//! connection type (an Amazon Web Services service, a SaaS source, a relational store, a
//! stream, a view-validation engine and a generic JDBC endpoint), which authentication the
//! create states, and whether the definition carries per-compute-environment properties.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{assert_echoed, call, emulator, error_code, ok};

/// The compute environment a federated catalog reaches a source from, as the modelled
/// `ComputeEnvironment` enum declares it.
const FEDERATED_CATALOG_ENVIRONMENT: &str = "ATHENA";

/// The Glue runtime every type below but one is published for, and the one environment a
/// connection of such a type is usable from — the federated catalog, where the type publishes
/// it too, is reached through the federation registered for the source rather than through the
/// connection.
const SPARK: &[&str] = &["SPARK"];

/// The list a connection of a type published for the federated catalog ALONE reports: that one
/// environment, since it is the only one such a source is reachable from at all.
const FEDERATED_CATALOG_ONLY: &[&str] = &[FEDERATED_CATALOG_ENVIRONMENT];

/// The `ConnectionStatus` a stored connection definition carries: one of `READY`,
/// `IN_PROGRESS` or `FAILED` (`smithy_query shape=ConnectionStatus`).
const READY: &str = "READY";

/// One connection row: the definition created, and the state the service must derive for it.
struct ConnectionRow {
    case: &'static str,
    name: &'static str,
    /// The `ConnectionInput` the create sends.
    input: Value,
    /// The `AuthenticationType` the stored definition must report, or `None` when the
    /// connection carries no authentication configuration at all.
    authentication_type: Option<&'static str>,
    /// The `ConnectionSchemaVersion` the stored definition must report.
    schema_version: i64,
    /// Whether the service VALIDATES a connection of this kind — a unified connection, whose
    /// creation it tracks and whose credentials `TestConnection` tests — which is what decides
    /// whether a read reports a validation state for it at all (`Connection$Status`).
    validated: bool,
    /// The `CompatibleComputeEnvironments` the stored definition must report, written out
    /// rather than read back from the catalog so a row pins the list rather than comparing
    /// the catalog against itself.
    compute_environments: &'static [&'static str],
    /// The HTTP status a `TestConnection` of the stored connection must answer.
    test_status: u16,
}

/// The rows. Each type's published authentication types are the catalog's, which the suite
/// reads back through `DescribeConnectionType` rather than restating here; what a row states
/// is the schema version, the authentication the connection ends up with, the compute
/// environments the connection is compatible with and what a test of it answers.
fn connection_rows() -> Vec<ConnectionRow> {
    vec![
        ConnectionRow {
            // The recorded case: an Amazon Web Services service, reached with the identity the
            // caller's credentials speak for, created with no authentication configuration.
            case: "an AWS service reached with the caller's own identity",
            name: "dynamo",
            input: json!({
                "Name": "dynamo",
                "ConnectionType": "DYNAMODB",
                "ConnectionProperties": {},
            }),
            authentication_type: Some("IAM"),
            schema_version: 2,
            validated: true,
            compute_environments: SPARK,
            test_status: 200,
        },
        ConnectionRow {
            // The same kind of type, one the issue did not cite.
            case: "another AWS service, with a description",
            name: "timestream",
            input: json!({
                "Name": "timestream",
                "ConnectionType": "TIMESTREAM",
                "ConnectionProperties": {},
                "Description": "the metrics store",
            }),
            authentication_type: Some("IAM"),
            schema_version: 2,
            validated: true,
            compute_environments: SPARK,
            test_status: 200,
        },
        ConnectionRow {
            // The authentication the service would supply, stated by the create instead.
            case: "an AWS service whose create states the identity itself",
            name: "dynamo-stated",
            input: json!({
                "Name": "dynamo-stated",
                "ConnectionType": "DYNAMODB",
                "ConnectionProperties": {},
                "AuthenticationConfiguration": { "AuthenticationType": "IAM" },
            }),
            authentication_type: Some("IAM"),
            schema_version: 2,
            validated: true,
            compute_environments: SPARK,
            test_status: 200,
        },
        ConnectionRow {
            // A legacy kind reached with the caller's identity: the authentication is derived
            // the same way, while the schema version is the legacy one and a test of it is
            // refused on the KIND before any credential is read.
            case: "a view-validation engine, a legacy kind reached with that identity",
            name: "athena-views",
            input: json!({
                "Name": "athena-views",
                "ConnectionType": "VIEW_VALIDATION_ATHENA",
                "ConnectionProperties": {},
            }),
            authentication_type: Some("IAM"),
            schema_version: 1,
            validated: false,
            // Published for the federated catalog ALONE, so that is the one environment a
            // connection of it is usable from and the one it reports.
            compute_environments: FEDERATED_CATALOG_ONLY,
            test_status: 400,
        },
        ConnectionRow {
            case: "a JDBC endpoint whose credentials are its properties",
            name: "warehouse",
            input: json!({
                "Name": "warehouse",
                "ConnectionType": "JDBC",
                "ConnectionProperties": {
                    "JDBC_CONNECTION_URL": "jdbc:postgresql://db.internal:5432/warehouse",
                    "USERNAME": "etl",
                    "PASSWORD": "a-secret",
                },
            }),
            authentication_type: None,
            schema_version: 1,
            validated: false,
            compute_environments: SPARK,
            test_status: 400,
        },
        ConnectionRow {
            case: "a stream carrying per-compute-environment properties",
            name: "events",
            input: json!({
                "Name": "events",
                "ConnectionType": "KAFKA",
                "ConnectionProperties": { "KAFKA_BOOTSTRAP_SERVERS": "broker.internal:9094" },
                "SparkProperties": { "KAFKA_BOOTSTRAP_SERVERS": "spark.internal:9094" },
            }),
            authentication_type: None,
            schema_version: 2,
            validated: false,
            compute_environments: SPARK,
            test_status: 400,
        },
        ConnectionRow {
            case: "a SaaS source whose create states its OAuth2 configuration",
            name: "salesforce",
            input: json!({
                "Name": "salesforce",
                "ConnectionType": "SALESFORCE",
                "ConnectionProperties": { "INSTANCE_URL": "https://example.my.salesforce.com" },
                "AuthenticationConfiguration": {
                    "AuthenticationType": "OAUTH2",
                    "SecretArn": "arn:aws:secretsmanager:us-east-1:000000000000:secret:sf",
                },
            }),
            authentication_type: Some("OAUTH2"),
            schema_version: 2,
            validated: true,
            compute_environments: SPARK,
            test_status: 400,
        },
        ConnectionRow {
            case: "a relational store of a per-source connector kind",
            name: "mysql",
            input: json!({
                "Name": "mysql",
                "ConnectionType": "MYSQL",
                "ConnectionProperties": { "HOST": "db.internal", "PORT": "3306" },
            }),
            authentication_type: None,
            schema_version: 2,
            validated: true,
            compute_environments: SPARK,
            test_status: 400,
        },
    ]
}

/// The connection `name` as `GetConnection` reports it.
async fn read_connection(router: &MultiServiceRouter, name: &str) -> Value {
    let answer = ok(router, "GetConnection", &json!({ "Name": name })).await;
    answer
        .get("Connection")
        .cloned()
        .unwrap_or_else(|| panic!("GetConnection must report a Connection, got {answer}"))
}

/// The compute environments `DescribeConnectionType` publishes for `connection_type`: the
/// service's own statement of where that type's connector is published, which a connection's
/// own list is checked AGAINST rather than derived from.
async fn published_compute_environments(
    router: &MultiServiceRouter,
    connection_type: &str,
) -> Vec<String> {
    let described = ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await;
    described
        .pointer("/Capabilities/SupportedComputeEnvironments")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!("DescribeConnectionType must publish the type's compute environments, got {described}")
        })
        .iter()
        .map(|value| {
            value
                .as_str()
                .unwrap_or_else(|| panic!("a compute environment is a string, got {value}"))
                .to_string()
        })
        .collect()
}

/// The authentication types `DescribeConnectionType` publishes for `connection_type`.
async fn published_authentication_types(
    router: &MultiServiceRouter,
    connection_type: &str,
) -> Vec<String> {
    let described = ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await;
    described
        .pointer("/Capabilities/SupportedAuthenticationTypes")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!("DescribeConnectionType must publish the type's authentication types, got {described}")
        })
        .iter()
        .map(|value| {
            value
                .as_str()
                .unwrap_or_else(|| panic!("an authentication type is a string, got {value}"))
                .to_string()
        })
        .collect()
}

#[tokio::test]
async fn a_created_connection_carries_the_state_its_definition_implies() {
    let router = emulator();

    for row in connection_rows() {
        let connection_type = row.input["ConnectionType"]
            .as_str()
            .expect("every row names a ConnectionType")
            .to_string();

        let (status, created) = call(
            &router,
            "CreateConnection",
            &json!({ "ConnectionInput": row.input }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: CreateConnection must answer 200, got {status} with {created}",
            row.case
        );
        assert_eq!(
            created.get("CreateConnectionStatus").and_then(Value::as_str),
            Some(READY),
            "case {:?}: a connection definition is written synchronously, so the create \
             reports it ready, got {created}",
            row.case
        );

        let connection = read_connection(&router, row.name).await;
        // A connection the service VALIDATES carries a validation state, and one of a legacy
        // kind — validated by nothing, since `TestConnection` refuses it on the kind — carries
        // none at all.
        assert_eq!(
            connection.get("Status").and_then(Value::as_str),
            row.validated.then_some(READY),
            "case {:?}: expected Status {:?}, got {connection}",
            row.case,
            row.validated.then_some(READY)
        );
        for member in ["StatusReason", "LastConnectionValidationTime"] {
            assert!(
                connection.get(member).is_none_or(Value::is_null),
                "case {:?}: nothing validated this connection, so {member} must be absent, \
                 got {connection}",
                row.case
            );
        }

        assert_eq!(
            connection
                .get("ConnectionSchemaVersion")
                .and_then(Value::as_i64),
            Some(row.schema_version),
            "case {:?}: expected ConnectionSchemaVersion {}, got {connection}",
            row.case,
            row.schema_version
        );

        // The authentication the connection ends up with: what the create stated, or what the
        // service supplies for a type it reaches with the caller's own identity.
        match row.authentication_type {
            Some(expected) => {
                assert_eq!(
                    connection
                        .pointer("/AuthenticationConfiguration/AuthenticationType")
                        .and_then(Value::as_str),
                    Some(expected),
                    "case {:?}: expected AuthenticationType {expected}, got {connection}",
                    row.case
                );
                // The Data Catalog tags the nested structures it returns with the
                // structure's own Smithy shape name, as it does the nested
                // `PrincipalPermissions` of a database.
                assert_eq!(
                    connection
                        .pointer("/AuthenticationConfiguration/__type")
                        .and_then(Value::as_str),
                    Some("AuthenticationConfiguration"),
                    "case {:?}: the reported configuration carries the catalog's type tag, \
                     got {connection}",
                    row.case
                );
                // A configuration the create stated round-trips whole, credentials excepted:
                // the response shape has no member for them.
                if let Some(stated) = row.input.get("AuthenticationConfiguration") {
                    assert_echoed(
                        row.case,
                        stated,
                        connection
                            .get("AuthenticationConfiguration")
                            .unwrap_or_else(|| {
                                panic!(
                                    "case {:?}: the stated configuration must be reported, got \
                                     {connection}",
                                    row.case
                                )
                            }),
                    );
                }
            }
            None => assert!(
                connection
                    .get("AuthenticationConfiguration")
                    .is_none_or(Value::is_null),
                "case {:?}: the credentials of this type are the client's to state, and the \
                 create stated none, so no AuthenticationConfiguration must be reported, got \
                 {connection}",
                row.case
            ),
        }

        // What the connection is USED FROM is the row's own list: the Glue runtimes its type's
        // connector is published for, with the federated-catalog environment dropped where the
        // type is published for another beside it — that catalog reaches the source through
        // the federation registered for it rather than through the connection — and kept where
        // it is the only environment the type is published for at all.
        let published = published_compute_environments(&router, &connection_type).await;
        let reported: Vec<String> = connection
            .get("CompatibleComputeEnvironments")
            .and_then(Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(|value| value.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let expected: Vec<String> = row
            .compute_environments
            .iter()
            .map(|environment| (*environment).to_string())
            .collect();
        assert_eq!(
            reported, expected,
            "case {:?}: expected {expected:?} for {connection_type}, got {connection}",
            row.case
        );
        assert!(
            !reported.is_empty(),
            "case {:?}: {connection_type} is published as usable from some compute \
             environment, so the connection must report it, got {connection}",
            row.case
        );
        // And every environment reported is one the TYPE is published for, so a connection
        // can never claim a runtime its connector was never published for.
        for environment in &reported {
            assert!(
                published.contains(environment),
                "case {:?}: {environment:?} is reported for the connection but not published \
                 for {connection_type} ({published:?})",
                row.case
            );
        }

        // What a test of the stored connection answers follows from the credentials it
        // carries: a connection the service authorizes with the caller's identity supplies
        // none, so there is nothing for the call to validate.
        let (status, tested) = call(
            &router,
            "TestConnection",
            &json!({ "ConnectionName": row.name }),
        )
        .await;
        assert_eq!(
            status, row.test_status,
            "case {:?}: expected TestConnection to answer {}, got {status} with {tested}",
            row.case, row.test_status
        );
        if row.test_status == 200 {
            // `TestConnectionResponse` models no member at all.
            assert_eq!(
                tested,
                json!({}),
                "case {:?}: a served test answers an empty body, got {tested}",
                row.case
            );
            // And the connection it supplies no credentials for is one whose type is
            // published as taking the caller's identity alone.
            assert_eq!(
                published_authentication_types(&router, &connection_type).await,
                vec!["IAM".to_string()],
                "case {:?}: a test is served only for a type that takes no credentials of \
                 its own",
                row.case
            );
        } else {
            assert_eq!(
                status, 400,
                "case {:?}: a refused test is a client error, got {status} with {tested}",
                row.case
            );
            assert!(
                !error_code(&tested).is_empty(),
                "case {:?}: a refused test names its error class, got {tested}",
                row.case
            );
        }
    }
}

/// A served `TestConnection` is REPORTING only: the stored definition is exactly as it was
/// afterwards, so what a later caller sees does not depend on whether a test was asked for.
#[tokio::test]
async fn a_served_test_leaves_the_stored_connection_as_it_was() {
    let router = emulator();
    ok(
        &router,
        "CreateConnection",
        &json!({
            "ConnectionInput": {
                "Name": "untouched",
                "ConnectionType": "CLOUDWATCH",
                "ConnectionProperties": {},
            },
        }),
    )
    .await;

    let before = read_connection(&router, "untouched").await;
    for attempt in 0..3 {
        let (status, tested) = call(
            &router,
            "TestConnection",
            &json!({ "ConnectionName": "untouched" }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case attempt {attempt}: expected 200, got {status} with {tested}"
        );
    }
    let after = read_connection(&router, "untouched").await;
    assert_eq!(
        after, before,
        "case repeated tests: the stored definition must be unchanged; expected {before}, got \
         {after}"
    );
}
