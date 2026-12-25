// SPDX-License-Identifier: CC0-1.0

//! The QUERY a UNIT resolver runs against its data source, and the refusal for a resolver
//! that states none.
//!
//! RULE: a UNIT resolver "run[s] a GraphQL query against a single data source"
//! (`Resolver$kind`, `smithy_query(query="shape",shape="ResolverKind")`), and that query comes
//! from exactly one of three places — the `code` the named `runtime` runs ("When code is used,
//! the `runtime` is required", `Resolver$code`), the `requestMappingTemplate` it is written as
//! in VTL, or, for a data source AppSync invokes DIRECTLY (`AWS_LAMBDA`, "the data source is an
//! Lambda function", `DataSource$type`), the request AppSync renders itself. A resolver with
//! none of the three states no query at all: the write is refused with the modelled 400
//! `BadRequestException` naming the member it was to be written in, and nothing is attached —
//! so `GetResolver` answers AppSync's absent-resolver 404 and the field's listing reports it
//! under no entry.
//!
//! The rows differ along the data source the resolver resolves against (one with no backend at
//! all, a DynamoDB table, and the Lambda function AppSync invokes directly), along WHICH of the
//! three definitions the write carries (the template, the code and its runtime, and neither),
//! and along the operation that writes the resolver (the create, and the update of a resolver
//! the field already carries) — so the rule is not read off one request's shape. A template
//! that arrived EMPTY is one row of each group: it is below `MappingTemplate`'s modelled
//! `@length` of 1..65536, so it supplies no template against any data source and is refused
//! under the same sentence.
//!
//! The harness (`call`, `router`, `Answer`) and the API helper are the error-contract suite's.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::error_contract::{call, create_api, router, Answer};
use crate::functions::{ACCOUNT, REGION, RUNTIME};

/// The error shape and status every operation that writes a resolver models for a request it
/// will not serve, and the ones a read of an absent resolver answers. Source:
/// `smithy_query(query="operation",operation="CreateResolver,UpdateResolver,GetResolver")`.
const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";
const BAD_REQUEST_STATUS: u16 = 400;
const NOT_FOUND_EXCEPTION: &str = "NotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// AppSync's sentence for a resolver that states no request mapping template: the member
/// stated as NOT SPECIFIED, with nothing of the request in it.
const TEMPLATE_MISSING_MESSAGE: &str = "Request mapping template not specified.";

/// AppSync's fixed sentence for a field that carries no resolver.
const RESOLVER_NOT_FOUND_MESSAGE: &str = "No resolver found.";

/// The type the resolvers are attached to, and the schema that declares the fields they
/// resolve.
const TYPE_NAME: &str = "Query";

/// The request mapping template a VTL resolver is defined by.
const REQUEST_TEMPLATE: &str = "{\"version\": \"2018-05-29\", \"operation\": \"Invoke\"}";

/// The `code` an APPSYNC_JS resolver is defined by.
const CODE: &str = "export function request(ctx) { return {}; }\n\
                    export function response(ctx) { return ctx.result; }\n";

/// The data sources the rows resolve against: a name, and the body that creates it.
///
/// `NONE` ("There is no data source"), `AMAZON_DYNAMODB` (a table AppSync reads a rendered
/// request against) and `AWS_LAMBDA` (the function AppSync invokes directly) — the last being
/// the one type a resolver may be attached to without stating a query of its own. Source: the
/// `DataSourceType` value set and the per-type configuration members of
/// `CreateDataSourceRequest`.
fn data_source_bodies() -> Vec<(&'static str, Value)> {
    vec![
        ("local", json!({"name": "local", "type": "NONE"})),
        (
            "items",
            json!({
                "name": "items",
                "type": "AMAZON_DYNAMODB",
                "serviceRoleArn": format!("arn:aws:iam::{ACCOUNT}:role/appsync-items"),
                "dynamodbConfig": {"tableName": "items", "awsRegion": REGION},
            }),
        ),
        (
            "invoked",
            json!({
                "name": "invoked",
                "type": "AWS_LAMBDA",
                "serviceRoleArn": format!("arn:aws:iam::{ACCOUNT}:role/appsync-invoked"),
                "lambdaConfig": {
                    "lambdaFunctionArn":
                        format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:invoked"),
                },
            }),
        ),
    ]
}

/// Which definition a row's write carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Definition {
    /// The request mapping template, i.e. the query written in VTL.
    Template,
    /// `code` and the runtime that runs it.
    CodeAndRuntime,
    /// Neither: the write states no query of its own.
    Neither,
    /// A request mapping template that arrived EMPTY, which supplies no template either.
    EmptyTemplate,
}

impl Definition {
    /// The members this definition contributes to a write.
    fn members(self) -> Value {
        match self {
            Self::Template => json!({"requestMappingTemplate": REQUEST_TEMPLATE}),
            Self::CodeAndRuntime => json!({
                "code": CODE,
                "runtime": {"name": RUNTIME.0, "runtimeVersion": RUNTIME.1},
            }),
            Self::Neither => json!({}),
            Self::EmptyTemplate => json!({"requestMappingTemplate": ""}),
        }
    }

    /// What the write states, named in every assertion of a row.
    fn label(self) -> &'static str {
        match self {
            Self::Template => "a request mapping template",
            Self::CodeAndRuntime => "code and its runtime",
            Self::Neither => "neither a template nor code",
            Self::EmptyTemplate => "a request mapping template that arrived empty",
        }
    }
}

/// Whether a resolver resolving against `data_source` and stating `definition` is served.
///
/// The one reading the rule states: a write states its query, or resolves against the data
/// source AppSync renders the request for. A template that arrived EMPTY is below
/// `MappingTemplate`'s modelled `@length` of 1..65536, so it is refused whatever the data
/// source is — under the same sentence, the member stated as not specified.
fn served(data_source: &str, definition: Definition) -> bool {
    match definition {
        Definition::Template | Definition::CodeAndRuntime => true,
        Definition::EmptyTemplate => false,
        Definition::Neither => data_source == "invoked",
    }
}

/// The body a write carries for `field`, resolving against `data_source` with `definition`.
fn write_body(field: &str, data_source: &str, definition: Definition) -> Value {
    let mut body = json!({
        "fieldName": field,
        "kind": "UNIT",
        "dataSourceName": data_source,
    });
    let object = body.as_object_mut().expect("the body is an object");
    if let Some(members) = definition.members().as_object() {
        for (name, value) in members {
            object.insert(name.clone(), value.clone());
        }
    }
    body
}

/// Create the API, its schema and every data source the rows name, and answer its id.
async fn api_with_data_sources(router: &MultiServiceRouter, name: &str) -> String {
    let api_id = create_api(router, name).await;
    for (data_source, body) in data_source_bodies() {
        let answer = call(
            router,
            "POST",
            &format!("/v1/apis/{api_id}/datasources"),
            Some(body),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case create the data source {data_source:?}: expected 200, got {answer:?}"
        );
    }
    api_id
}

/// `CreateResolver` for `field`.
async fn create_resolver(
    router: &MultiServiceRouter,
    api_id: &str,
    field: &str,
    data_source: &str,
    definition: Definition,
) -> Answer {
    call(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/types/{TYPE_NAME}/resolvers"),
        Some(write_body(field, data_source, definition)),
    )
    .await
}

/// `UpdateResolver` for `field`.
async fn update_resolver(
    router: &MultiServiceRouter,
    api_id: &str,
    field: &str,
    data_source: &str,
    definition: Definition,
) -> Answer {
    call(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/types/{TYPE_NAME}/resolvers/{field}"),
        Some(write_body(field, data_source, definition)),
    )
    .await
}

/// `GetResolver` for `field`.
async fn get_resolver(router: &MultiServiceRouter, api_id: &str, field: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("/v1/apis/{api_id}/types/{TYPE_NAME}/resolvers/{field}"),
        None,
    )
    .await
}

/// RULE on the CREATE: a resolver that states no query is refused and attaches nothing, while
/// one that states a query — or resolves against the data source AppSync renders the request
/// for — is served and read back.
#[tokio::test]
async fn a_unit_resolver_states_the_query_it_runs_or_is_refused() {
    let router = router();
    let api_id = api_with_data_sources(&router, "resolver-request-template-create").await;

    for (data_source, _) in data_source_bodies() {
        for definition in [
            Definition::Template,
            Definition::CodeAndRuntime,
            Definition::Neither,
            Definition::EmptyTemplate,
        ] {
            let field = format!("create_{data_source}_{}", definition as u8);
            let case = format!(
                "a UNIT resolver over the {data_source:?} data source stating {}",
                definition.label()
            );
            let answer = create_resolver(&router, &api_id, &field, data_source, definition).await;
            if served(data_source, definition) {
                assert_eq!(
                    answer.status, 200,
                    "case {case}: expected the create to be served, got {answer:?}"
                );
                let read = get_resolver(&router, &api_id, &field).await;
                assert_eq!(
                    (read.status, read.body["resolver"]["fieldName"].as_str()),
                    (200, Some(field.as_str())),
                    "case {case}: expected the attached resolver to be read back, got {read:?}"
                );
                continue;
            }
            assert_eq!(
                (
                    answer.status,
                    answer.error_type.as_str(),
                    answer.message.as_str()
                ),
                (
                    BAD_REQUEST_STATUS,
                    BAD_REQUEST_EXCEPTION,
                    TEMPLATE_MISSING_MESSAGE
                ),
                "case {case}: expected the modelled refusal {TEMPLATE_MISSING_MESSAGE:?}, got \
                 {answer:?}"
            );
            // The refused create attached nothing: the field carries no resolver.
            let read = get_resolver(&router, &api_id, &field).await;
            assert_eq!(
                (
                    read.status,
                    read.error_type.as_str(),
                    read.message.as_str()
                ),
                (
                    NOT_FOUND_STATUS,
                    NOT_FOUND_EXCEPTION,
                    RESOLVER_NOT_FOUND_MESSAGE
                ),
                "case {case}: expected the field to carry no resolver, got {read:?}"
            );
        }
    }
}

/// RULE on the UPDATE: the same reading holds of a resolver the field already carries, and a
/// refused update leaves the stored resolver exactly as it was.
#[tokio::test]
async fn an_update_is_held_to_the_same_query_rule() {
    let router = router();
    let api_id = api_with_data_sources(&router, "resolver-request-template-update").await;

    for (data_source, _) in data_source_bodies() {
        for definition in [
            Definition::Template,
            Definition::CodeAndRuntime,
            Definition::Neither,
            Definition::EmptyTemplate,
        ] {
            let field = format!("update_{data_source}_{}", definition as u8);
            let case = format!(
                "an update over the {data_source:?} data source stating {}",
                definition.label()
            );
            // The resolver every update addresses states its query as a template, so what a
            // served update leaves behind can only come from the update.
            let created = create_resolver(
                &router,
                &api_id,
                &field,
                data_source,
                Definition::Template,
            )
            .await;
            assert_eq!(
                created.status, 200,
                "case {case}: expected the seeded resolver to be served, got {created:?}"
            );
            let stored = created.body["resolver"].clone();

            let answer = update_resolver(&router, &api_id, &field, data_source, definition).await;
            if served(data_source, definition) {
                assert_eq!(
                    answer.status, 200,
                    "case {case}: expected the update to be served, got {answer:?}"
                );
                continue;
            }
            assert_eq!(
                (
                    answer.status,
                    answer.error_type.as_str(),
                    answer.message.as_str()
                ),
                (
                    BAD_REQUEST_STATUS,
                    BAD_REQUEST_EXCEPTION,
                    TEMPLATE_MISSING_MESSAGE
                ),
                "case {case}: expected the modelled refusal {TEMPLATE_MISSING_MESSAGE:?}, got \
                 {answer:?}"
            );
            let read = get_resolver(&router, &api_id, &field).await;
            assert_eq!(
                (read.status, read.body["resolver"].clone()),
                (200, stored),
                "case {case}: expected the stored resolver to survive the refusal, got {read:?}"
            );
        }
    }
}
