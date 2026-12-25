// SPDX-License-Identifier: CC0-1.0

//! WHICH data sources an API holds, and which endpoint AppSync could reach one at.
//!
//! Two rules are asserted here, each over the class it generalises over:
//!
//! 1. an Event API reaches a data source only from a channel namespace's handlers, which run to
//!    invoke the backend behind it, and `NONE` "There is no data source. Use this type when you
//!    wish to invoke a GraphQL operation without connecting to a data source"
//!    (`DataSource$type`, `smithy_query(query="shape",shape="DataSourceType")`) has none — so a
//!    write naming that type under an `Api` is refused with the modelled 400
//!    `BadRequestException` naming the type and that family of API, nothing is stored, and
//!    `GetDataSource` then answers AppSync's absent-data-source 404. Every other type names a
//!    backend a handler can invoke and is held under either family, which the rows assert by
//!    driving every `DataSourceType` the model declares under both;
//! 2. an `HTTP` data source is reached at `httpConfig.endpoint`, "The HTTP URL endpoint"
//!    (`HttpDataSourceConfig$endpoint`) — so an endpoint whose scheme is not one the Hypertext
//!    Transfer Protocol is spoken over names a resource AppSync could never call, and the write
//!    is refused with the modelled 400 and AppSync's fixed sentence for an unusable endpoint
//!    configuration, storing nothing. The rows span the schemes a client reaches for (`ftp`,
//!    `file`, `ws`, `wss`, a mailto with no host and a bare host with no scheme) beside the two
//!    that ARE served.
//!
//! Both rules hold of every operation that writes a data source (`CreateDataSource`,
//! `UpdateDataSource`), so the second rule is driven through the update as well: a refused
//! update leaves the stored data source exactly as it was.
//!
//! The harness (`call`, `router`, `create_api`, `Answer`) is the error-contract suite's and the
//! Event API helper is the channel-namespace suite's, reused rather than copied.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::channel_namespaces::create_event_api;
use crate::error_contract::{call, create_api, router, Answer};
use crate::functions::{ACCOUNT, REGION};

/// The error shape and status every operation that writes a data source models for a request it
/// will not serve, and the ones a read of an absent data source answers. Source:
/// `smithy_query(query="operation",operation="CreateDataSource,UpdateDataSource,GetDataSource")`.
const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";
const BAD_REQUEST_STATUS: u16 = 400;
const NOT_FOUND_STATUS: u16 = 404;

/// AppSync's sentence for an endpoint configuration it could not reach: fixed text naming
/// nothing of the request.
const INVALID_ENDPOINT_MESSAGE: &str = "Invalid endpoint configuration.";

/// Every `DataSourceType` the model declares. Source:
/// `smithy_query(query="shape",shape="DataSourceType")`.
const DATA_SOURCE_TYPES: &[&str] = &[
    "AMAZON_BEDROCK_RUNTIME",
    "AMAZON_DYNAMODB",
    "AMAZON_ELASTICSEARCH",
    "AMAZON_EVENTBRIDGE",
    "AMAZON_OPENSEARCH_SERVICE",
    "AWS_LAMBDA",
    "HTTP",
    "NONE",
    "RELATIONAL_DATABASE",
];

/// The one type an Event API holds no data source of, and AppSync's sentence for it.
const UNSUPPORTED_EVENT_API_TYPE: &str = "NONE";
const UNSUPPORTED_EVENT_API_MESSAGE: &str =
    "NONE data sources are not supported for Event APIs.";

/// A `CreateDataSource` body of `type` named `name`, carrying the configuration and the service
/// role that type needs — so a row is answered for the TYPE rather than for a configuration it
/// left out.
fn body_of_type(name: &str, r#type: &str) -> Value {
    let role = json!(format!("arn:aws:iam::{ACCOUNT}:role/appsync-{name}"));
    let mut body = json!({"name": name, "type": r#type, "serviceRoleArn": role});
    let object = body.as_object_mut().expect("the body is an object");
    match r#type {
        "AMAZON_DYNAMODB" => {
            object.insert(
                "dynamodbConfig".to_string(),
                json!({"tableName": name, "awsRegion": REGION}),
            );
        }
        "AWS_LAMBDA" => {
            object.insert(
                "lambdaConfig".to_string(),
                json!({
                    "lambdaFunctionArn":
                        format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:{name}"),
                }),
            );
        }
        "AMAZON_ELASTICSEARCH" => {
            object.insert(
                "elasticsearchConfig".to_string(),
                json!({"endpoint": "https://search.example.com", "awsRegion": REGION}),
            );
        }
        "AMAZON_OPENSEARCH_SERVICE" => {
            object.insert(
                "openSearchServiceConfig".to_string(),
                json!({"endpoint": "https://search.example.com", "awsRegion": REGION}),
            );
        }
        "AMAZON_EVENTBRIDGE" => {
            object.insert(
                "eventBridgeConfig".to_string(),
                json!({"eventBusArn": format!("arn:aws:events:{REGION}:{ACCOUNT}:event-bus/{name}")}),
            );
        }
        "HTTP" => {
            object.insert(
                "httpConfig".to_string(),
                json!({"endpoint": "https://orders.example.com"}),
            );
            // An HTTP endpoint AppSync reaches without IAM needs no role at all.
            object.remove("serviceRoleArn");
        }
        "RELATIONAL_DATABASE" => {
            object.insert(
                "relationalDatabaseConfig".to_string(),
                json!({
                    "relationalDatabaseSourceType": "RDS_HTTP_ENDPOINT",
                    "rdsHttpEndpointConfig": {
                        "awsRegion": REGION,
                        "dbClusterIdentifier": format!("arn:aws:rds:{REGION}:{ACCOUNT}:cluster:{name}"),
                    },
                }),
            );
        }
        "NONE" => {
            // A type configured through no member at all, which needs no role either.
            object.remove("serviceRoleArn");
        }
        "AMAZON_BEDROCK_RUNTIME" => {}
        other => panic!("case {other:?}: not a DataSourceType the model declares"),
    }
    body
}

/// `CreateDataSource` under `api_id`.
async fn create_data_source(
    router: &MultiServiceRouter,
    api_id: &str,
    body: Value,
) -> Answer {
    call(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/datasources"),
        Some(body),
    )
    .await
}

/// `UpdateDataSource` for `name` under `api_id`.
async fn update_data_source(
    router: &MultiServiceRouter,
    api_id: &str,
    name: &str,
    body: Value,
) -> Answer {
    call(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/datasources/{name}"),
        Some(body),
    )
    .await
}

/// `GetDataSource` for `name` under `api_id`.
async fn get_data_source(router: &MultiServiceRouter, api_id: &str, name: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("/v1/apis/{api_id}/datasources/{name}"),
        None,
    )
    .await
}

/// RULE 1: every `DataSourceType` the model declares is held under a GraphQL API, and every
/// one but `NONE` under an Event API — which refuses that type, stores nothing and answers the
/// absent data source afterwards.
#[tokio::test]
async fn an_event_api_holds_a_data_source_of_every_type_its_handlers_can_invoke() {
    let router = router();
    let graphql_id = create_api(&router, "data-source-types-graphql").await;
    let event_id = create_event_api(&router, "Events_data_source_types", &["API_KEY"]).await;

    for r#type in DATA_SOURCE_TYPES {
        let name = format!("ds_{}", r#type.to_lowercase());
        for (family, api_id) in [("GraphqlApi", &graphql_id), ("Api", &event_id)] {
            let case = format!("a {type} data source under a {family}");
            let answer = create_data_source(&router, api_id, body_of_type(&name, r#type)).await;
            let refused = family == "Api" && *r#type == UNSUPPORTED_EVENT_API_TYPE;
            if refused {
                assert_eq!(
                    (
                        answer.status,
                        answer.error_type.as_str(),
                        answer.message.as_str()
                    ),
                    (
                        BAD_REQUEST_STATUS,
                        BAD_REQUEST_EXCEPTION,
                        UNSUPPORTED_EVENT_API_MESSAGE
                    ),
                    "case {case}: expected the modelled refusal \
                     {UNSUPPORTED_EVENT_API_MESSAGE:?}, got {answer:?}"
                );
                // The refused create stored nothing: the API holds no data source of that
                // name.
                let read = get_data_source(&router, api_id, &name).await;
                assert_eq!(
                    read.status, NOT_FOUND_STATUS,
                    "case {case}: expected the refused create to store nothing, got {read:?}"
                );
                continue;
            }
            assert_eq!(
                (answer.status, answer.body["dataSource"]["type"].as_str()),
                (200, Some(*r#type)),
                "case {case}: expected the create to be served with the type it named, got \
                 {answer:?}"
            );
            let read = get_data_source(&router, api_id, &name).await;
            assert_eq!(
                (read.status, read.body["dataSource"].clone()),
                (200, answer.body["dataSource"].clone()),
                "case {case}: expected the stored data source to be read back, got {read:?}"
            );
        }
    }
}

/// RULE 1, the other half: an UPDATE cannot move an Event API's data source to the type that
/// API holds none of, and the refused update leaves the stored data source as it was.
#[tokio::test]
async fn an_update_cannot_move_an_event_api_data_source_to_an_unsupported_type() {
    let router = router();
    let event_id = create_event_api(&router, "Events_data_source_update", &["API_KEY"]).await;
    let name = "orders";
    let created = create_data_source(&router, &event_id, body_of_type(name, "AWS_LAMBDA")).await;
    assert_eq!(
        created.status, 200,
        "case seed the Lambda data source: expected 200, got {created:?}"
    );
    let stored = created.body["dataSource"].clone();

    let answer = update_data_source(
        &router,
        &event_id,
        name,
        body_of_type(name, UNSUPPORTED_EVENT_API_TYPE),
    )
    .await;
    assert_eq!(
        (
            answer.status,
            answer.error_type.as_str(),
            answer.message.as_str()
        ),
        (
            BAD_REQUEST_STATUS,
            BAD_REQUEST_EXCEPTION,
            UNSUPPORTED_EVENT_API_MESSAGE
        ),
        "case an update to the unsupported type: expected the modelled refusal, got {answer:?}"
    );
    let read = get_data_source(&router, &event_id, name).await;
    assert_eq!(
        (read.status, read.body["dataSource"].clone()),
        (200, stored),
        "case an update to the unsupported type: expected the stored data source to survive, \
         got {read:?}"
    );
}

/// One endpoint row: the value `httpConfig.endpoint` carries and whether AppSync could reach
/// it.
struct EndpointRow {
    label: &'static str,
    endpoint: &'static str,
    reachable: bool,
}

/// The endpoint table: the two schemes the protocol is spoken over, beside the ones a client
/// reaches for that AppSync could never call.
fn endpoint_rows() -> Vec<EndpointRow> {
    vec![
        EndpointRow {
            label: "an https endpoint",
            endpoint: "https://orders.example.com",
            reachable: true,
        },
        EndpointRow {
            label: "a plain http endpoint carrying a port and a path",
            endpoint: "http://orders.example.com:8080/v1",
            reachable: true,
        },
        EndpointRow {
            label: "an ftp endpoint",
            endpoint: "ftp://orders.example.com:21",
            reachable: false,
        },
        EndpointRow {
            label: "a file endpoint",
            endpoint: "file:///etc/orders",
            reachable: false,
        },
        EndpointRow {
            label: "a websocket endpoint",
            endpoint: "ws://orders.example.com",
            reachable: false,
        },
        EndpointRow {
            label: "a secure websocket endpoint",
            endpoint: "wss://orders.example.com",
            reachable: false,
        },
        EndpointRow {
            label: "a mailto URL, which carries no host at all",
            endpoint: "mailto:orders@example.com",
            reachable: false,
        },
        EndpointRow {
            label: "a bare host with no scheme",
            endpoint: "orders.example.com",
            reachable: false,
        },
    ]
}

/// The `CreateDataSource`/`UpdateDataSource` body of an HTTP data source named `name` reached
/// at `endpoint`.
fn http_body(name: &str, endpoint: &str) -> Value {
    json!({"name": name, "type": "HTTP", "httpConfig": {"endpoint": endpoint}})
}

/// RULE 2: an HTTP data source is created only with an endpoint AppSync could send a request
/// to, and a refused write stores nothing — on the create and on the update alike.
#[tokio::test]
async fn an_http_data_source_takes_only_an_endpoint_appsync_could_call() {
    let router = router();
    let api_id = create_api(&router, "http-endpoint-schemes").await;

    // The data source the updates address, reached at an endpoint AppSync can call: what a
    // refused update must leave behind.
    let held = "orders";
    let created = create_data_source(
        &router,
        &api_id,
        http_body(held, "https://orders.example.com"),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case seed the HTTP data source: expected 200, got {created:?}"
    );
    let stored = created.body["dataSource"].clone();

    for (index, row) in endpoint_rows().into_iter().enumerate() {
        let case = row.label;
        let name = format!("http_{index}");

        let answer = create_data_source(&router, &api_id, http_body(&name, row.endpoint)).await;
        if row.reachable {
            assert_eq!(
                (
                    answer.status,
                    answer.body["dataSource"]["httpConfig"]["endpoint"].as_str()
                ),
                (200, Some(row.endpoint)),
                "case {case}: expected the create to be served with the endpoint it named, got \
                 {answer:?}"
            );
        } else {
            assert_eq!(
                (
                    answer.status,
                    answer.error_type.as_str(),
                    answer.message.as_str()
                ),
                (
                    BAD_REQUEST_STATUS,
                    BAD_REQUEST_EXCEPTION,
                    INVALID_ENDPOINT_MESSAGE
                ),
                "case {case}: expected the modelled refusal {INVALID_ENDPOINT_MESSAGE:?}, got \
                 {answer:?}"
            );
            let read = get_data_source(&router, &api_id, &name).await;
            assert_eq!(
                read.status, NOT_FOUND_STATUS,
                "case {case}: expected the refused create to store nothing, got {read:?}"
            );
        }

        // The same reading on the update, which cannot move a stored data source to an
        // endpoint AppSync could not call.
        let updated = update_data_source(&router, &api_id, held, http_body(held, row.endpoint)).await;
        if row.reachable {
            assert_eq!(
                updated.status, 200,
                "case {case} (update): expected the update to be served, got {updated:?}"
            );
            // Put the stored endpoint back, so the next row starts from the same resolver.
            let restored = update_data_source(
                &router,
                &api_id,
                held,
                http_body(held, "https://orders.example.com"),
            )
            .await;
            assert_eq!(
                restored.status, 200,
                "case {case} (restore): expected the update to be served, got {restored:?}"
            );
        } else {
            assert_eq!(
                (
                    updated.status,
                    updated.error_type.as_str(),
                    updated.message.as_str()
                ),
                (
                    BAD_REQUEST_STATUS,
                    BAD_REQUEST_EXCEPTION,
                    INVALID_ENDPOINT_MESSAGE
                ),
                "case {case} (update): expected the modelled refusal, got {updated:?}"
            );
        }
        let read = get_data_source(&router, &api_id, held).await;
        assert_eq!(
            (read.status, read.body["dataSource"].clone()),
            (200, stored.clone()),
            "case {case}: expected the stored data source to be the one it was created as, got \
             {read:?}"
        );
    }
}
