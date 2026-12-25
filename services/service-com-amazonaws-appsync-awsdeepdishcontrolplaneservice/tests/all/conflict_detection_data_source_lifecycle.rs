// SPDX-License-Identifier: CC0-1.0

//! A DynamoDB data source stays addressable under its API for the whole of its lifecycle,
//! end to end over HTTP — whatever conflict-detection settings it was created with — and a
//! resolver that configures conflict resolution over one is judged by the item versions
//! that data source keeps.
//!
//! The rule asserted here is about WHERE a created record lives, not about one request:
//! every data source a create stores is keyed by the API that holds it and its own name, so
//! every later operation that resolves one by name under that API — reading it, listing it,
//! referring to it from a resolver, deleting it — finds exactly the record the create left
//! behind, and an operation reports a data source absent only where the API really holds
//! none under that name.
//!
//! One consequence is asserted beside the lookups, because it is what a client enabling
//! conflict detection sees: since the reference resolves, a resolver that specifies
//! `syncConfig` is judged on the data source's own settings. `syncConfig` is "The
//! `SyncConfig` for a resolver attached to a versioned data source"
//! (`CreateResolverRequest$syncConfig`) and those versions are kept by the DynamoDB setting
//! "Set to TRUE to use Conflict Detection and Resolution with this data source"
//! (`DynamodbDataSourceConfig$versioned`), so a resolver over a data source of that type
//! that keeps no versions is refused 400 `BadRequestException` naming that precondition —
//! never with the 404 reserved for a data source the API does not hold, which would tell the
//! caller to create a data source that is already there.
//!
//! The rows span the shapes a DynamoDB configuration can take along what the rule
//! generalises over — whether versioning is asked for, left out or turned off, whether a
//! delta sync log is configured beside it, and whether the caller's own credentials are
//! named — and each row is walked through the whole lifecycle: create, read back, list,
//! refer to from a resolver, hold the delete off while that resolver lives, and delete.
//!
//! Source for the member set: `smithy_query(query="shape",
//! shape="DynamodbDataSourceConfig,DeltaSyncConfig")` — `tableName` and `awsRegion` are
//! required, `versioned` and `useCallerCredentials` default to `false`, and
//! `deltaSyncConfig` holds `baseTableTTL`, `deltaSyncTableName` and `deltaSyncTableTTL`.
//!
//! The harness is the sibling suites' own, reused rather than copied: `call`, `create_api`,
//! `router` and `Answer` from the error-contract suite, the data-source read, the paging
//! listing and the role ARN from the service-role suite, the resolver calls from the
//! resolver suite, and the region and account the suites sign and build ARNs for from the
//! function suite.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::data_source_service_role::{get_data_source, list_names, ROLE_ARN};
use crate::error_contract::{call, create_api, router, Answer};
use crate::functions::{ACCOUNT, REGION};
use crate::resolvers::{create_resolver_body, get_resolver, TYPE};

/// AppSync's sentence for a resolver that configures conflict resolution against a data
/// source OF the type that keeps item versions whose versioning is off.
///
/// Written out here rather than read off the service's own constant, so a change of wording
/// is caught rather than followed. The same holds for the three below.
const UNVERSIONED_DATA_SOURCE: &str =
    "Data source must be configured for versioned items when specifying SyncConfig on the \
     resolver.";

/// AppSync's fixed text for a field that carries no resolver.
const NO_RESOLVER: &str = "No resolver found.";

/// AppSync's text for a data source the request ADDRESSES and the API does not hold, whose
/// one variable part is the name that was asked for.
fn data_source_not_found(name: &str) -> String {
    format!("Data source {name} not found")
}

/// AppSync's text for a data source a resolver of the API still resolves against, whose
/// variable parts are the type and the field that address that resolver.
fn data_source_in_use(type_name: &str, field: &str) -> String {
    format!("Resolver for type {type_name} and field {field} associated with data source")
}

/// The table the rows' data sources are created over, and the mapping template their
/// resolvers carry, so no row's verdict can come from a member it left out.
const TABLE_NAME: &str = "conflict_detection_items";
const REQUEST_TEMPLATE: &str = "{\"version\": \"2018-05-29\"}";

/// One row of the configuration table: what it exercises, the `dynamodbConfig` the create
/// carries, and whether the data source it describes keeps item versions.
#[derive(Debug)]
struct Row {
    /// What the row exercises, named in every assertion of it.
    label: &'static str,
    /// The `dynamodbConfig` member of the create body, built per row so a row can leave any
    /// member out.
    config: fn() -> Value,
    /// Whether this configuration keeps the versions conflict detection works on, which is
    /// what decides the resolver's verdict.
    versioned: bool,
}

/// A delta sync log configuration, the one a versioned data source may carry beside its
/// table (`DynamodbDataSourceConfig$deltaSyncConfig`).
fn delta_sync() -> Value {
    json!({
        "baseTableTTL": 1_440,
        "deltaSyncTableName": "conflict_detection_delta",
        "deltaSyncTableTTL": 60,
    })
}

/// The configuration table: the DynamoDB settings a conflict-detection data source can be
/// created with, versioning asked for and not.
fn rows() -> Vec<Row> {
    vec![
        Row {
            label: "a table carrying no versioning member at all",
            config: || json!({"tableName": TABLE_NAME, "awsRegion": REGION}),
            versioned: false,
        },
        Row {
            label: "versioning explicitly turned off",
            config: || json!({"tableName": TABLE_NAME, "awsRegion": REGION, "versioned": false}),
            versioned: false,
        },
        Row {
            label: "a delta sync log without versioning",
            config: || {
                json!({
                    "tableName": TABLE_NAME,
                    "awsRegion": REGION,
                    "versioned": false,
                    "deltaSyncConfig": delta_sync(),
                })
            },
            versioned: false,
        },
        Row {
            label: "versioning turned on",
            config: || json!({"tableName": TABLE_NAME, "awsRegion": REGION, "versioned": true}),
            versioned: true,
        },
        Row {
            label: "versioning turned on with a delta sync log",
            config: || {
                json!({
                    "tableName": TABLE_NAME,
                    "awsRegion": REGION,
                    "versioned": true,
                    "deltaSyncConfig": delta_sync(),
                })
            },
            versioned: true,
        },
        Row {
            label: "versioning turned on beside the service's own credentials",
            config: || {
                json!({
                    "tableName": TABLE_NAME,
                    "awsRegion": REGION,
                    "useCallerCredentials": false,
                    "versioned": true,
                })
            },
            versioned: true,
        },
    ]
}

/// Send one `CreateDataSource` of the versioned-items type carrying `config`.
async fn create_data_source(
    router: &MultiServiceRouter,
    api_id: &str,
    name: &str,
    config: Value,
) -> Answer {
    call(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/datasources"),
        Some(json!({
            "name": name,
            "type": "AMAZON_DYNAMODB",
            "serviceRoleArn": ROLE_ARN,
            "dynamodbConfig": config,
        })),
    )
    .await
}

/// Send one `DeleteDataSource`.
async fn delete_data_source(router: &MultiServiceRouter, api_id: &str, name: &str) -> Answer {
    call(
        router,
        "DELETE",
        &format!("/v1/apis/{api_id}/datasources/{name}"),
        None,
    )
    .await
}

/// Send one `DeleteResolver` for the resolver on `field`.
async fn delete_resolver(router: &MultiServiceRouter, api_id: &str, field: &str) -> Answer {
    call(
        router,
        "DELETE",
        &format!("/v1/apis/{api_id}/types/{TYPE}/resolvers/{field}"),
        None,
    )
    .await
}

/// The sync configuration every row's resolver asks for: conflict detection on the item
/// versions, resolved by optimistic concurrency.
fn sync_config() -> Value {
    json!({"conflictDetection": "VERSION", "conflictHandler": "OPTIMISTIC_CONCURRENCY"})
}

/// Assert `answer` is a 400 `BadRequestException` carrying `message`.
fn assert_bad_request(case: &str, answer: &Answer, message: &str) {
    assert_eq!(
        (
            answer.status,
            answer.error_type.as_str(),
            answer.message.as_str()
        ),
        (400, "BadRequestException", message),
        "case {case}: expected 400 BadRequestException {message:?}, got {answer:?}"
    );
}

/// Assert `answer` is a 404 `NotFoundException` carrying `message`.
fn assert_not_found(case: &str, answer: &Answer, message: &str) {
    assert_eq!(
        (
            answer.status,
            answer.error_type.as_str(),
            answer.message.as_str()
        ),
        (404, "NotFoundException", message),
        "case {case}: expected 404 NotFoundException {message:?}, got {answer:?}"
    );
}

/// RULE: a data source a create stored under an API is found by every later operation that
/// resolves one by name under that API, whatever conflict-detection settings it carries —
/// so a resolver specifying `syncConfig` is judged on the versions the data source keeps,
/// and the data source's own delete answers an empty 200.
#[tokio::test]
async fn a_created_data_source_is_resolvable_by_every_later_operation_of_its_api() {
    let router = router();
    let api_id = create_api(&router, "Api_conflict_detection_lifecycle").await;

    for (index, row) in rows().iter().enumerate() {
        let name = format!("cd_table_{index}");
        let field = format!("cd_field_{index}");
        let label = row.label;

        let created = create_data_source(&router, &api_id, &name, (row.config)()).await;
        assert_eq!(
            created.status, 200,
            "case create {label}: expected 200, got {created:?}"
        );

        // The record is held under THIS API and under its own name, which its ARN states.
        let expected_arn =
            format!("arn:aws:appsync:{REGION}:{ACCOUNT}:apis/{api_id}/datasources/{name}");
        assert_eq!(
            created.body["dataSource"]["dataSourceArn"].as_str(),
            Some(expected_arn.as_str()),
            "case create {label}: expected the ARN under this API and name, got {created:?}"
        );

        // An independent read resolves the same name to the record the create stored, and
        // the listing of the API reports it.
        let read = get_data_source(&router, &api_id, &name).await;
        assert_eq!(
            read.status, 200,
            "case read back {label}: expected 200, got {read:?}"
        );
        assert_eq!(
            read.body["dataSource"], created.body["dataSource"],
            "case read back {label}: expected the stored record {:?}, got {:?}",
            created.body["dataSource"], read.body["dataSource"]
        );
        // `versioned` defaults to `false`, so a configuration that names it none reports
        // the default rather than an unset member.
        let reported_versioned = read.body["dataSource"]["dynamodbConfig"]["versioned"]
            .as_bool()
            .unwrap_or(false);
        assert_eq!(
            reported_versioned, row.versioned,
            "case read back {label}: expected versioned {}, got {:?}",
            row.versioned, read.body["dataSource"]["dynamodbConfig"]
        );
        let listed = list_names(&router, &api_id).await;
        assert!(
            listed.contains(&name),
            "case list {label}: expected the listing to hold {name:?}, got {listed:?}"
        );

        // A resolver REFERRING to that name resolves it too, so the request is judged by
        // the versions the data source keeps rather than reported as a missing resource.
        let body = json!({
            "fieldName": field,
            "dataSourceName": name,
            "requestMappingTemplate": REQUEST_TEMPLATE,
            "syncConfig": sync_config(),
        });
        let attached = create_resolver_body(&router, &api_id, TYPE, body).await;

        if row.versioned {
            assert_eq!(
                attached.status, 200,
                "case attach a resolver over {label}: expected 200, got {attached:?}"
            );
            assert_eq!(
                attached.body["resolver"]["dataSourceName"].as_str(),
                Some(name.as_str()),
                "case attach a resolver over {label}: expected the data source it names, \
                 got {attached:?}"
            );

            // While that resolver lives, the data source it resolves against cannot be
            // deleted — the refusal NAMES the resolver, read from state, which is itself
            // proof the delete resolved the data source.
            let held = delete_data_source(&router, &api_id, &name).await;
            assert_bad_request(
                &format!("delete {label} while a resolver names it"),
                &held,
                &data_source_in_use(TYPE, &field),
            );
            let survived = get_data_source(&router, &api_id, &name).await;
            assert_eq!(
                survived.status, 200,
                "case the refused delete of {label}: expected the data source to survive, \
                 got {survived:?}"
            );

            let detached = delete_resolver(&router, &api_id, &field).await;
            assert_eq!(
                detached.status, 200,
                "case detach the resolver over {label}: expected 200, got {detached:?}"
            );
        } else {
            assert_bad_request(
                &format!("attach a resolver over {label}"),
                &attached,
                UNVERSIONED_DATA_SOURCE,
            );

            // The refusal wrote nothing, so the field it named carries no resolver.
            let empty = get_resolver(&router, &api_id, TYPE, &field).await;
            assert_not_found(
                &format!("the field a refused create over {label} named"),
                &empty,
                NO_RESOLVER,
            );
        }

        // Nothing refers to the data source any more, so its own delete answers the empty
        // 200 the modelled output serializes to, and afterwards the API holds none under
        // that name.
        let deleted = delete_data_source(&router, &api_id, &name).await;
        assert_eq!(
            deleted.status, 200,
            "case delete {label}: expected 200, got {deleted:?}"
        );
        assert!(
            deleted
                .body
                .as_object()
                .is_none_or(serde_json::Map::is_empty),
            "case delete {label}: expected an empty body, got {deleted:?}"
        );

        let gone = get_data_source(&router, &api_id, &name).await;
        assert_not_found(
            &format!("read {label} after its delete"),
            &gone,
            &data_source_not_found(&name),
        );
        let listed = list_names(&router, &api_id).await;
        assert!(
            !listed.contains(&name),
            "case list {label} after its delete: expected the listing not to hold {name:?}, \
             got {listed:?}"
        );
    }
}

/// RULE, read from the other side: the 404 is for a data source the API really holds none
/// of. The same resolver request the rows above are refused 400 for takes the not-found
/// wording only where the name was never created under that API — including a name held
/// only by ANOTHER API, and one an earlier delete removed.
#[tokio::test]
async fn only_a_name_the_api_holds_none_of_is_reported_absent() {
    let router = router();
    let api_id = create_api(&router, "Api_conflict_detection_absent").await;
    let other_api = create_api(&router, "Api_conflict_detection_other").await;

    // The name exists — under the OTHER API only.
    let elsewhere = "cd_table_elsewhere";
    let created = create_data_source(
        &router,
        &other_api,
        elsewhere,
        json!({"tableName": TABLE_NAME, "awsRegion": REGION, "versioned": true}),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case seed the other API's data source: expected 200, got {created:?}"
    );

    // The name existed under this API and an earlier delete removed it.
    let removed = "cd_table_removed";
    let created = create_data_source(
        &router,
        &api_id,
        removed,
        json!({"tableName": TABLE_NAME, "awsRegion": REGION, "versioned": true}),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case seed the deleted data source: expected 200, got {created:?}"
    );
    let deleted = delete_data_source(&router, &api_id, removed).await;
    assert_eq!(
        deleted.status, 200,
        "case delete the seeded data source: expected 200, got {deleted:?}"
    );

    for (index, (case, name)) in [
        ("a name never created under this API", "cd_table_never"),
        ("a name only another API holds", elsewhere),
        ("a name an earlier delete removed", removed),
    ]
    .iter()
    .enumerate()
    {
        let field = format!("cd_absent_{index}");
        let attached = create_resolver_body(
            &router,
            &api_id,
            TYPE,
            json!({
                "fieldName": field,
                "dataSourceName": name,
                "requestMappingTemplate": REQUEST_TEMPLATE,
                "syncConfig": sync_config(),
            }),
        )
        .await;
        assert_not_found(
            &format!("attach a resolver over {case}"),
            &attached,
            &format!("No data source found named {name}"),
        );

        // Deleting what this API holds none of reports the absence the same way, and
        // nothing of the other API's record is touched by it.
        let deleted = delete_data_source(&router, &api_id, name).await;
        assert_not_found(
            &format!("delete {case}"),
            &deleted,
            &data_source_not_found(name),
        );
    }

    let read = get_data_source(&router, &other_api, elsewhere).await;
    assert_eq!(
        read.status, 200,
        "case the other API's data source: expected the refusals to leave it alone, \
         got {read:?}"
    );
}
