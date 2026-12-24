// SPDX-License-Identifier: CC0-1.0

//! What a data source imports THROUGH: `CreateDataSource` requires the request to name an
//! environment or a connection, and refuses one that names neither.
//!
//! The RULE under test: a data source publishes into its project through the environment or
//! the connection the create names, so a request carrying neither of the two describes no
//! import at all and is refused as bad input — HTTP 400 `ValidationException` with the
//! sentence the service states for it — rather than persisted. The model marks both members
//! optional on their own (smithy_query operation="CreateDataSource"), so this is a
//! cross-member requirement no modelled constraint states and the handler is where it is
//! checked.
//!
//! The rows span what the rule generalises over: WHICH of the two the request names (the
//! environment, the connection, both, neither), the other members the body carries beside
//! them (a configuration, a description, a schedule, metadata forms, an idempotency token),
//! and the data source's type. The refusal rows also prove the second half of the rule:
//! nothing is persisted, so the project's listing still reports no data source — a refused
//! create leaves the store exactly as it was.

use crate::data_sources::{create, list, listed_ids, DEFAULT_ENVIRONMENT};
use crate::harness::Emulator;
use serde_json::{json, Map, Value};

/// A connection identifier a request can carry: an opaque identifier of the shape
/// `^[a-zA-Z0-9_-]{1,36}$` (smithy_query operation="CreateDataSource"
/// member="connectionIdentifier").
const A_CONNECTION: &str = "conn-for-the-import";

/// One create body, and whether the service admits it.
struct SourceCase {
    label: &'static str,
    /// The members the body carries beside the name, the project and the type.
    extras: Value,
    /// Whether the request names a source to import through, and so is admitted.
    admitted: bool,
}

/// The create bodies this rule is asserted over.
fn source_cases() -> Vec<SourceCase> {
    vec![
        SourceCase {
            label: "neither an environment nor a connection",
            extras: json!({}),
            admitted: false,
        },
        SourceCase {
            label: "neither, on a body carrying every other member the create takes",
            extras: json!({
                "description": "imports nothing at all",
                "enableSetting": "ENABLED",
                "publishOnImport": true,
                "schedule": { "timezone": "UTC", "schedule": "cron(0 1 * * ? *)" },
                "assetFormsInput": [{ "formName": "ownership", "content": "{\"owner\":\"analytics\"}" }],
                "clientToken": "a-token-for-a-refused-create",
                "configuration": {
                    "glueRunConfiguration": {
                        "relationalFilterConfigurations": [{ "databaseName": "sales" }],
                    },
                },
            }),
            admitted: false,
        },
        SourceCase {
            label: "an environment alone",
            extras: json!({ "environmentIdentifier": DEFAULT_ENVIRONMENT }),
            admitted: true,
        },
        SourceCase {
            label: "a connection alone",
            extras: json!({ "connectionIdentifier": A_CONNECTION }),
            admitted: true,
        },
        SourceCase {
            label: "both an environment and a connection",
            extras: json!({
                "environmentIdentifier": DEFAULT_ENVIRONMENT,
                "connectionIdentifier": A_CONNECTION,
            }),
            admitted: true,
        },
        SourceCase {
            label: "a connection beside a configuration of another kind",
            extras: json!({
                "connectionIdentifier": A_CONNECTION,
                "configuration": {
                    "redshiftRunConfiguration": {
                        "relationalFilterConfigurations": [{ "databaseName": "dev" }],
                        "redshiftStorage": {
                            "redshiftClusterSource": { "clusterName": "analytics" },
                        },
                    },
                },
            }),
            admitted: true,
        },
    ]
}

/// The create body for `case`: the members every create needs plus the ones the case is
/// about.
fn body(case: &SourceCase, name: &str, project: &str, source_type: &str) -> Value {
    let mut members = Map::new();
    members.insert("name".to_string(), json!(name));
    members.insert("projectIdentifier".to_string(), json!(project));
    members.insert("type".to_string(), json!(source_type));
    for (member, value) in case
        .extras
        .as_object()
        .expect("a case's extra members are an object")
    {
        members.insert(member.clone(), value.clone());
    }
    Value::Object(members)
}

/// The sentence AWS states for a create that names no source to import through: fixed
/// text with no variable part, so every such request is refused with exactly it. Spelled
/// out here rather than read off the service, so the suite pins the WORDING and not merely
/// the service's agreement with itself.
const SOURCE_REQUIRED_MESSAGE: &str =
    "Both ConnectionIdentifier and EnvironmentIdentifier cannot be empty, either one has to be present";

#[tokio::test]
async fn a_create_naming_no_environment_and_no_connection_is_refused() {
    let dz = Emulator::new();
    let domain = dz.available_domain("data-source-source-requirement").await;
    let project = dz.project(&domain, "data source source requirement").await;

    // The types the rows are sent for, so the rule is not read off one of them: the
    // `DataSourceType` is a free string of 1..256 characters (smithy_query
    // shape="DataSourceType").
    for source_type in ["GLUE", "REDSHIFT"] {
        for (index, case) in source_cases().iter().enumerate() {
            let name = format!("source-{source_type}-{index}");
            let answer = create(&dz, &domain, body(case, &name, &project, source_type)).await;
            if case.admitted {
                assert_eq!(
                    answer.status, 201,
                    "case {:?} ({source_type}): a create naming a source to import through \
                     expected 201, got {} {:?}",
                    case.label, answer.status, answer.body
                );
                continue;
            }
            assert_eq!(
                (answer.status, answer.error_code.as_str()),
                (400, "ValidationException"),
                "case {:?} ({source_type}): expected a 400 ValidationException, got {} {:?} {:?}",
                case.label,
                answer.status,
                answer.error_code,
                answer.body
            );
            assert_eq!(
                answer.s("message"),
                SOURCE_REQUIRED_MESSAGE,
                "case {:?} ({source_type}): expected the service's own sentence, got {:?}",
                case.label,
                answer.body
            );
        }
    }

    // The second half of the rule: only the admitted creates are in the store, so a refused
    // one left nothing behind for any later reader.
    let listed = list(&dz, &domain, &project, "").await;
    assert_eq!(
        listed.status, 200,
        "the listing expected 200, got {} {:?}",
        listed.status, listed.body
    );
    let admitted = source_cases().iter().filter(|case| case.admitted).count() * 2;
    assert_eq!(
        listed_ids(&listed.body).len(),
        admitted,
        "the project expected exactly the admitted creates' data sources, got {:?}",
        listed.body
    );
}

#[tokio::test]
async fn the_source_requirement_is_checked_before_anything_is_looked_up() {
    let dz = Emulator::new();
    let domain = dz.available_domain("data-source-source-requirement-order").await;

    // A request that is wrong about the REQUEST and also names a project this domain has no
    // record of: the input is refused as input, so the caller is told what is wrong with the
    // request rather than about a resource the service never looked for.
    let answer = create(
        &dz,
        &domain,
        json!({
            "name": "source-without-anything",
            "projectIdentifier": "nosuchproject",
            "type": "GLUE",
        }),
    )
    .await;
    assert_eq!(
        (answer.status, answer.error_code.as_str()),
        (400, "ValidationException"),
        "a create naming no source and an unknown project expected a 400 ValidationException, \
         got {} {:?}",
        answer.status,
        answer.body
    );
    assert_eq!(
        answer.s("message"),
        SOURCE_REQUIRED_MESSAGE,
        "the refusal expected the service's own sentence, got {:?}",
        answer.body
    );
}
