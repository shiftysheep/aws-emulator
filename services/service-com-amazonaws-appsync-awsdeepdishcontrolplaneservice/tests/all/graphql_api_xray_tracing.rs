// SPDX-License-Identifier: CC0-1.0

//! What a GraphQL API with ACTIVE TRACING reports about the requests its published `GRAPHQL`
//! endpoint serves: AWS AppSync and AWS X-Ray on ONE engine, with the trace read back where a
//! client reads it (`BatchGetTraces` for the chain the answer named).
//!
//! The RULE these cases assert, one level above the recorded case (one `xrayEnabled` API, one
//! query carrying an upstream trace header, and the root echoed on the answer):
//!
//! > A request served by an API whose `xrayEnabled` flag is set is one hop of a request chain:
//! > the chain is the one the caller named in `X-Amzn-Trace-Id` where it named one in X-Ray's
//! > own form and one started for the request where it named none or named text that is not a
//! > trace id; the ANSWER names that chain back in the same header, as the root alone; the
//! > sampling decision is the caller's where it took one and the API's own where it did not;
//! > and the work of a recorded request is submitted to X-Ray as the API's own segment,
//! > hanging from the caller's span where the caller named one, carrying one subsegment per
//! > field a resolver of the API resolved, each named `<ParentType>.<fieldName>` and describing
//! > THAT RESOLVER in its own `aws.app_sync` block — the type that declares the field, the
//! > field, which kind of resolver ran and the data source it names, read off the API's own
//! > resolver and data-source records. An API whose flag is NOT set names no chain on its
//! > answers and records nothing.
//!
//! The rows differ along what the rule generalises over: what the caller supplied (a sampled
//! chain, a chain that took no decision, a chain with a parent span of its own, a chain whose
//! decision declines recording, a root that is not a trace id, no header at all) and whether
//! the API is tracing at all. Every assertion about the recorded work reads the segment back
//! through X-Ray's OWN reader, so a segment that did not reach that store cannot pass, and the
//! negative rows are graded against a POSITIVE CONTROL whose segment has already arrived —
//! nothing here waits a fixed time for a publication.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_appsync_awsdeepdishcontrolplaneservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::event_api_data_plane::appsync;
use crate::graphql_api_mapping_template_resolvers::{
    install_schema, try_post_answer, GRAPHQL_PATH, REGION,
};

/// The header a request's tracing context travels on, in both directions; the service's own
/// copy is `service_common::xray_trace::TRACE_HEADER`. Response fields are read back
/// lower-cased.
const TRACE_FIELD: &str = "x-amzn-trace-id";

/// The `origin` the segment of a GraphQL API carries, spelled out here rather than imported
/// from the implementation, so a wrong constant in the service cannot make a case pass.
const GRAPHQL_API_ORIGIN: &str = "AWS::AppSync::GraphQLAPI";

/// The schema every API of this suite is created with, and the one field it declares.
const SCHEMA: &str = "schema { query: Query }\n\ntype Query {\n  greeting: String\n}\n";
const FIELD: &str = "greeting";
const GREETING: &str = "hello from a local resolver";

/// The data source the field's resolver resolves against: `NONE` is "there is no data source",
/// so the resolver's own code decides the field.
const DATA_SOURCE: &str = "local";

/// The fields the resolver-describing case selects, one per resolver its API holds, and the
/// schema declaring them.
const DESCRIBED_FIELDS: [&str; 4] = ["greeting", "invoked", "fetched", "composed"];
const DESCRIBED_SCHEMA: &str = "schema { query: Query }\n\ntype Query {\n  greeting: String\n  \
                                invoked: String\n  fetched: String\n  composed: String\n}\n";

/// The data sources that API holds, one per `DataSourceType` a row describes a resolver over.
/// Source: the `DataSourceType` value set and the per-type configuration members of
/// `CreateDataSourceRequest` (`smithy_query(query="shape",shape="DataSourceType")`).
const LOCAL_SOURCE: &str = "local";
const LAMBDA_SOURCE: &str = "publisher";
const HTTP_SOURCE: &str = "endpointed";

/// The `runtime` the resolver is defined by. Source: `AppSyncRuntime`'s own members
/// (`smithy_query(query="shape",shape="AppSyncRuntime,RuntimeName")`).
const RUNTIME: (&str, &str) = ("APPSYNC_JS", "1.0.0");

/// A span id of X-Ray's own form (16 hexadecimal digits), for the row whose caller names the
/// span its own work is covered by.
const SUPPLIED_SPAN: &str = "53995c3f42cd8ad8";

/// How long a case waits for a segment to be readable at X-Ray, and how often it looks again:
/// the wait is on the CONDITION, so nothing here depends on how fast the host runs.
const DEADLINE: Duration = Duration::from_secs(60);
const LOOK: Duration = Duration::from_millis(50);

/// One emulator: AWS AppSync, CloudWatch (the API's own series) and AWS X-Ray on ONE shared
/// engine.
///
/// X-Ray is mounted BESIDE AppSync because a request's segment is submitted through the
/// in-process callback to X-Ray's own `PutTraceSegments`: with it absent there would be
/// nowhere to publish, and the path under test would not be exercised at all.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_xray_awsxray::EmulatedService::new(
        engine,
    ));
    router
}

/// One created GraphQL API: its id, its name, the address its GraphQL endpoint is published
/// on, and a live API key.
struct TracingApi {
    api_id: String,
    name: String,
    graphql: String,
    api_key: String,
}

#[tokio::test]
async fn a_tracing_api_names_the_chain_it_served_the_request_under() {
    let router = emulator();
    let api = create_api(&router, "named", true).await;

    /// One row: the tracing header a caller supplies, and what the answer must name.
    struct Row<'a> {
        case: &'a str,
        /// The header the request carries, or `None` for a request carrying none.
        supplied: Option<String>,
        /// The chain the answer must name, or `None` where the API starts one for the request
        /// — which is a root this suite cannot predict and grades by its FORM.
        continued: Option<&'a str>,
    }
    let roots = [
        "1-5759e988-bd862e3fe1be46a994272793",
        "1-5759e988-bd862e3fe1be46a994272794",
        "1-00000000-000000000000000000000000",
        "1-5759E988-BD862E3FE1BE46A994272795",
    ];
    let rows: Vec<Row> = vec![
        Row {
            case: "a chain the caller named, sampled",
            supplied: Some(format!("Root={};Sampled=1", roots[0])),
            continued: Some(roots[0]),
        },
        Row {
            case: "a chain the caller named with no decision of its own",
            supplied: Some(format!("Root={}", roots[1])),
            continued: Some(roots[1]),
        },
        Row {
            case: "a chain the caller named under a span of its own",
            supplied: Some(format!("Root={};Parent={SUPPLIED_SPAN};Sampled=1", roots[2])),
            continued: Some(roots[2]),
        },
        Row {
            case: "a chain written in upper-case hexadecimal digits",
            supplied: Some(format!("Root={};Sampled=1", roots[3])),
            continued: Some(roots[3]),
        },
        Row {
            case: "a chain the caller declined to have recorded",
            supplied: Some(format!("Root={};Sampled=0", roots[0])),
            continued: Some(roots[0]),
        },
        Row {
            case: "a root that is not a trace id, which starts a chain instead",
            supplied: Some("Root=not-a-trace-id".to_string()),
            continued: None,
        },
        Row {
            case: "a header carrying no root at all",
            supplied: Some("Sampled=1".to_string()),
            continued: None,
        },
        Row {
            case: "no tracing header at all",
            supplied: None,
            continued: None,
        },
    ];
    for row in &rows {
        let case = row.case;
        let (status, fields, document) = query(case, &api, row.supplied.as_deref()).await;
        assert_eq!(
            (status, document["data"][FIELD].as_str()),
            (200, Some(GREETING)),
            "case {case:?}: the request is answered whatever chain it names, got {status} and \
             {document}"
        );
        let echoed = field(&fields, TRACE_FIELD).unwrap_or_else(|| {
            panic!("case {case:?}: a tracing API's answer must name the chain, got {fields:?}")
        });
        let named = echoed
            .strip_prefix("Root=")
            .unwrap_or_else(|| panic!("case {case:?}: expected a Root= field, got {echoed:?}"));
        match row.continued {
            // The caller's own chain, carried back verbatim: the fixed text is the member name
            // and the variable part is the root the request named.
            Some(expected) => assert_eq!(
                echoed,
                format!("Root={expected}"),
                "case {case:?}: expected the chain the caller named, got {echoed:?}"
            ),
            // A chain the API started for the request: a root of X-Ray's own form, and never
            // the text the caller supplied.
            None => {
                assert!(
                    service_common::xray_trace::is_trace_id(named),
                    "case {case:?}: expected a chain started for the request, got {echoed:?}"
                );
                assert_ne!(
                    Some(named),
                    row.supplied.as_deref(),
                    "case {case:?}: the supplied text is no chain, got {echoed:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_tracing_api_records_the_request_with_a_subsegment_for_the_resolver() {
    let router = emulator();
    let api = create_api(&router, "recorded", true).await;

    /// One row: the tracing header a caller supplies, and the span the API's own work must
    /// hang from.
    struct Row<'a> {
        case: &'a str,
        supplied: String,
        /// The span the caller named as the parent of this API's work, or `None` where it
        /// named none — which makes the API's segment the root of the trace.
        parent: Option<&'a str>,
    }
    let roots = [
        "1-5759e988-ad862e3fe1be46a994272701",
        "1-5759e988-ad862e3fe1be46a994272702",
        "1-5759e988-ad862e3fe1be46a994272703",
    ];
    let rows: Vec<Row> = vec![
        Row {
            case: "a sampled chain with no span of its own",
            supplied: format!("Root={};Sampled=1", roots[0]),
            parent: None,
        },
        Row {
            case: "a sampled chain under the caller's own span",
            supplied: format!("Root={};Parent={SUPPLIED_SPAN};Sampled=1", roots[1]),
            parent: Some(SUPPLIED_SPAN),
        },
        Row {
            case: "a chain that took no decision, which this API records",
            supplied: format!("Root={}", roots[2]),
            parent: None,
        },
    ];
    for row in &rows {
        let case = row.case;
        let (status, _, document) = query(case, &api, Some(&row.supplied)).await;
        assert_eq!(
            (status, document["data"][FIELD].as_str()),
            (200, Some(GREETING)),
            "case {case:?}: the request must be answered, got {status} and {document}"
        );
        let root = row
            .supplied
            .strip_prefix("Root=")
            .and_then(|rest| rest.split(';').next())
            .unwrap_or_default();
        let segment = awaited_segment(&router, case, root).await;
        assert_eq!(
            (
                segment["name"].as_str(),
                segment["trace_id"].as_str(),
                segment["parent_id"].as_str(),
                annotation(&segment, "graphQLAPIId").as_deref(),
                segment["aws"]["app_sync"]["graphql_api_id"].as_str(),
                segment["aws"]["app_sync"]["operation"].as_str(),
                segment["http"]["response"]["status"].as_u64(),
                segment["fault"].as_bool(),
            ),
            (
                Some(api.name.as_str()),
                Some(root),
                row.parent,
                Some(api.api_id.as_str()),
                Some(api.api_id.as_str()),
                Some("QUERY"),
                Some(200),
                Some(false),
            ),
            "case {case:?}: expected the API's own segment of that chain, got {segment}"
        );
        // The resolver the request reached is a SPAN inside it, named for the field it
        // resolved and hanging from the API's own span.
        let subsegments = segment["subsegments"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let named: Vec<&str> = subsegments
            .iter()
            .filter_map(|subsegment| subsegment["name"].as_str())
            .collect();
        assert_eq!(
            named,
            vec![format!("Query.{FIELD}").as_str()],
            "case {case:?}: expected one subsegment per resolved resolver, got {segment}"
        );
        assert_eq!(
            (
                subsegments[0]["parent_id"].as_str(),
                subsegments[0]["error"].as_bool(),
                &subsegments[0]["aws"]["app_sync"],
            ),
            (
                segment["id"].as_str(),
                Some(false),
                // The resolver's OWN block: where the field sits, which kind of resolver ran
                // and the data source it names — and nothing of the segment's own block.
                &json!({
                    "type_name": "Query",
                    "field_name": FIELD,
                    "resolver_type": "UNIT",
                    "resolver_datasource_type": "NONE",
                    "resolver_datasource_name": DATA_SOURCE,
                }),
            ),
            "case {case:?}: the resolver's span hangs from the API's own and describes the \
             resolver that resolved the field, got {segment}"
        );
        assert!(
            subsegments[0]["start_time"].as_f64().is_some()
                && subsegments[0]["end_time"].as_f64().is_some(),
            "case {case:?}: expected the span the resolver ran over, got {segment}"
        );
    }
}

#[tokio::test]
async fn each_resolver_subsegment_describes_the_resolver_that_resolved_its_field() {
    // One tracing API, one query selecting every field it declares, and one subsegment per
    // resolver that ran: each names the resolver it covers rather than the request.
    let router = emulator();
    let api = create_described_api(&router, "described").await;
    let root = "1-5759e988-ad862e3fe1be46a994272711";
    let case = "a query selecting a field of each resolver the api holds";
    let (status, _, document) = query_document(
        case,
        &api,
        &json!({"query": format!("{{ {} }}", DESCRIBED_FIELDS.join(" "))}),
        Some(&format!("Root={root};Sampled=1")),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the request must be answered, got {status} and {document}"
    );
    let segment = awaited_segment(&router, case, root).await;
    let subsegments = segment["subsegments"]
        .as_array()
        .cloned()
        .unwrap_or_default();

    /// One row: a field of the query, and the block the subsegment of its resolver carries.
    ///
    /// The rows differ along what the rule generalises over: the kind of resolver that ran
    /// (`ResolverKind`'s two values) and the type of the data source it names
    /// (`smithy_query(query="shape",shape="DataSourceType")`), including a resolver that names
    /// no data source at all.
    struct Row<'a> {
        case: &'a str,
        field: &'a str,
        described: Value,
    }
    let rows: &[Row] = &[
        Row {
            case: "a unit resolver over a data source with no backend",
            field: "greeting",
            described: json!({
                "type_name": "Query",
                "field_name": "greeting",
                "resolver_type": "UNIT",
                "resolver_datasource_type": "NONE",
                "resolver_datasource_name": LOCAL_SOURCE,
            }),
        },
        Row {
            case: "a unit resolver over a function",
            field: "invoked",
            described: json!({
                "type_name": "Query",
                "field_name": "invoked",
                "resolver_type": "UNIT",
                "resolver_datasource_type": "AWS_LAMBDA",
                "resolver_datasource_name": LAMBDA_SOURCE,
            }),
        },
        Row {
            case: "a unit resolver over an http endpoint",
            field: "fetched",
            described: json!({
                "type_name": "Query",
                "field_name": "fetched",
                "resolver_type": "UNIT",
                "resolver_datasource_type": "HTTP",
                "resolver_datasource_name": HTTP_SOURCE,
            }),
        },
        Row {
            case: "a pipeline resolver, which names no data source of its own",
            field: "composed",
            described: json!({
                "type_name": "Query",
                "field_name": "composed",
                "resolver_type": "PIPELINE",
            }),
        },
    ];
    assert_eq!(
        subsegments.len(),
        rows.len(),
        "case {case:?}: expected one subsegment per resolver that ran, got {segment}"
    );
    for row in rows {
        let case = row.case;
        let named = format!("Query.{}", row.field);
        let subsegment = subsegments
            .iter()
            .find(|subsegment| subsegment["name"].as_str() == Some(named.as_str()))
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the span {named:?}, got {segment}")
            });
        assert_eq!(
            &subsegment["aws"]["app_sync"], &row.described,
            "case {case:?}: expected the resolver's own block {}, got {subsegment}",
            row.described
        );
    }
}

#[tokio::test]
async fn a_request_no_api_records_reaches_x_ray_as_no_trace_at_all() {
    // Twin APIs on ONE emulator, differing only in their `xrayEnabled` flag, and one chain
    // whose own decision declines recording: each case is graded once a POSITIVE CONTROL's
    // segment has arrived, so an absent trace is one that was never recorded rather than one
    // still in flight.
    let router = emulator();
    let tracing = create_api(&router, "twin-tracing", true).await;
    let untracing = create_api(&router, "twin-untracing", false).await;

    /// One row: the API the request is made to, the chain it names, and whether the answer
    /// names that chain back.
    struct Row<'a> {
        case: &'a str,
        api: &'a TracingApi,
        root: &'a str,
        decision: &'a str,
        answers_the_chain: bool,
    }
    let rows: Vec<Row> = vec![
        Row {
            case: "a chain the caller declined to have recorded",
            api: &tracing,
            root: "1-5759e988-bd862e3fe1be46a994272801",
            decision: "0",
            answers_the_chain: true,
        },
        Row {
            case: "a request to the twin API that is not tracing",
            api: &untracing,
            root: "1-5759e988-bd862e3fe1be46a994272802",
            decision: "1",
            answers_the_chain: false,
        },
    ];
    for row in &rows {
        let case = row.case;
        let supplied = format!("Root={};Sampled={}", row.root, row.decision);
        let (status, fields, document) = query(case, row.api, Some(&supplied)).await;
        assert_eq!(
            (status, document["data"][FIELD].as_str()),
            (200, Some(GREETING)),
            "case {case:?}: the request is answered whatever is recorded, got {status} and \
             {document}"
        );
        let echoed = field(&fields, TRACE_FIELD);
        let expected = row
            .answers_the_chain
            .then(|| format!("Root={}", row.root));
        assert_eq!(
            echoed, expected,
            "case {case:?}: expected the answer to name {expected:?}, got {echoed:?}"
        );
        // The control: one request of the tracing API that is always recorded, on a chain of
        // its own. Once its segment is readable, every earlier submission has been made.
        let control = "1-5759e988-bd862e3fe1be46a994272899";
        let (status, _, _) = query(
            case,
            &tracing,
            Some(&format!("Root={control};Sampled=1")),
        )
        .await;
        assert_eq!(status, 200, "case {case:?}: the control must be answered");
        awaited_segment(&router, case, control).await;
        let held = segments_of(&router, row.root).await;
        assert!(
            held.is_empty(),
            "case {case:?}: X-Ray must hold no segment of {:?}, got {held:?}",
            row.root
        );
    }
}

/// POST one `{ greeting }` query to the address `api` published, carrying its API key and the
/// tracing header `supplied` where a row supplies one.
async fn query(
    case: &str,
    api: &TracingApi,
    supplied: Option<&str>,
) -> (u16, Vec<(String, String)>, Value) {
    query_document(
        case,
        api,
        &json!({"query": format!("{{ {FIELD} }}")}),
        supplied,
    )
    .await
}

/// POST one GraphQL `body` to the address `api` published, carrying its API key and the tracing
/// header `supplied` where a row supplies one.
async fn query_document(
    case: &str,
    api: &TracingApi,
    body: &Value,
    supplied: Option<&str>,
) -> (u16, Vec<(String, String)>, Value) {
    let mut fields: Vec<(&str, &str)> = vec![("x-api-key", api.api_key.as_str())];
    if let Some(supplied) = supplied {
        fields.push(("X-Amzn-Trace-Id", supplied));
    }
    try_post_answer(case, &api.graphql, GRAPHQL_PATH, "POST", body, &fields)
        .await
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the published GraphQL endpoint {:?} must answer this request",
                api.graphql
            )
        })
}

/// The response field `name` an answer carries, or `None` where it carries none.
fn field(fields: &[(String, String)], name: &str) -> Option<String> {
    fields
        .iter()
        .find(|(field, _)| field == name)
        .map(|(_, value)| value.clone())
}

/// The annotation `name` a segment document carries, as text.
fn annotation(document: &Value, name: &str) -> Option<String> {
    document["annotations"][name].as_str().map(str::to_string)
}

/// Wait until X-Ray holds the API's segment of the chain `root`, and answer it.
///
/// The wait is for the CONDITION — a submission that has been made is readable — and the
/// deadline is only a backstop against one that never happens.
async fn awaited_segment(router: &MultiServiceRouter, case: &str, root: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        if let Some(segment) = segments_of(router, root)
            .await
            .into_iter()
            .find(|document| document["origin"].as_str() == Some(GRAPHQL_API_ORIGIN))
        {
            return segment;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: X-Ray never held a segment of the chain {root:?}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// Every segment document X-Ray holds under the chain `root`, read through its own reader
/// (`BatchGetTraces`), parsed.
async fn segments_of(router: &MultiServiceRouter, root: &str) -> Vec<Value> {
    let answered = xray(router, "/Traces", &json!({"TraceIds": [root]})).await;
    answered["Traces"]
        .as_array()
        .map(|traces| {
            traces
                .iter()
                .flat_map(|trace| trace["Segments"].as_array().cloned().unwrap_or_default())
                .filter_map(|segment| {
                    segment["Document"]
                        .as_str()
                        .and_then(|text| serde_json::from_str::<Value>(text).ok())
                })
                .collect()
        })
        .unwrap_or_default()
}

/// One X-Ray call over its `restJson1` wire, requiring a 200.
async fn xray(router: &MultiServiceRouter, path: &str, body: &Value) -> Value {
    let host = format!("xray.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIAEMULATOR/20260101/{REGION}/xray/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        )
        .body(bytes::Bytes::from(body.to_string().into_bytes()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed: Value = match bytes.is_empty() {
        true => Value::Null,
        false => serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    };
    assert_eq!(
        status, 200,
        "POST {path}: expected 200, got {status} with body {parsed}"
    );
    parsed
}

/// Create one GraphQL API with `xrayEnabled` as a case asks for it, with an API key,
/// [`SCHEMA`], the `NONE` data source and one resolver on the field it declares, and read the
/// address it published for its GraphQL endpoint.
async fn create_api(router: &MultiServiceRouter, name: &str, xray_enabled: bool) -> TracingApi {
    let name = format!("traced-{name}");
    let (status, created) = appsync(
        router,
        "POST",
        "/v1/apis",
        Some(json!({
            "name": name,
            "authenticationType": "API_KEY",
            // "A flag indicating whether to use X-Ray tracing for the GraphqlApi"
            // (`CreateGraphqlApi$xrayEnabled`).
            "xrayEnabled": xray_enabled,
        })),
    )
    .await;
    assert_eq!(status, 200, "CreateGraphqlApi must answer 200, got {created}");
    let api = &created["graphqlApi"];
    assert_eq!(
        api["xrayEnabled"].as_bool(),
        Some(xray_enabled),
        "CreateGraphqlApi must report the flag the api was created with, got {api}"
    );
    let api_id = api["apiId"].as_str().unwrap_or_default().to_string();
    let graphql = crate::graphql_api_endpoint_dns_records::published_authority(api, "GRAPHQL");
    let (status, key) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/apikeys"),
        Some(json!({"description": "the suite's key"})),
    )
    .await;
    assert_eq!(status, 200, "CreateApiKey must answer 200, got {key}");
    install_schema(router, &api_id, SCHEMA).await;
    let (status, source) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/datasources"),
        Some(json!({"name": DATA_SOURCE, "type": "NONE"})),
    )
    .await;
    assert_eq!(status, 200, "CreateDataSource must answer 200, got {source}");
    let (status, resolver) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/types/Query/resolvers"),
        Some(json!({
            "fieldName": FIELD,
            "kind": "UNIT",
            "dataSourceName": DATA_SOURCE,
            "code": format!(
                "export function request(ctx) {{ runtime.earlyReturn(\"{GREETING}\"); }}\n\
                 export function response(ctx) {{ return ctx.result; }}\n"
            ),
            "runtime": {"name": RUNTIME.0, "runtimeVersion": RUNTIME.1},
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateResolver must answer 200, got {resolver}"
    );
    TracingApi {
        api_id,
        name,
        graphql,
        api_key: key["apiKey"]["id"].as_str().unwrap_or_default().to_string(),
    }
}

/// Create one tracing GraphQL API holding a resolver per row of the resolver-describing case:
/// a UNIT resolver over a data source of each type named there and a PIPELINE resolver over one
/// function, every one of them ending its own step with a value so no backend is called.
async fn create_described_api(router: &MultiServiceRouter, name: &str) -> TracingApi {
    let name = format!("traced-{name}");
    let (status, created) = appsync(
        router,
        "POST",
        "/v1/apis",
        Some(json!({
            "name": name,
            "authenticationType": "API_KEY",
            "xrayEnabled": true,
        })),
    )
    .await;
    assert_eq!(status, 200, "CreateGraphqlApi must answer 200, got {created}");
    let api = &created["graphqlApi"];
    let api_id = api["apiId"].as_str().unwrap_or_default().to_string();
    let graphql = crate::graphql_api_endpoint_dns_records::published_authority(api, "GRAPHQL");
    let (status, key) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/apikeys"),
        Some(json!({"description": "the suite's key"})),
    )
    .await;
    assert_eq!(status, 200, "CreateApiKey must answer 200, got {key}");
    install_schema(router, &api_id, DESCRIBED_SCHEMA).await;
    // One data source per type a row describes a resolver over, each with the configuration
    // its own type takes.
    let sources = [
        json!({"name": LOCAL_SOURCE, "type": "NONE"}),
        json!({
            "name": LAMBDA_SOURCE,
            "type": "AWS_LAMBDA",
            "lambdaConfig": {
                "lambdaFunctionArn":
                    format!("arn:aws:lambda:{REGION}:000000000000:function:{LAMBDA_SOURCE}"),
            },
            "serviceRoleArn": "arn:aws:iam::000000000000:role/appsync-data-source",
        }),
        json!({
            "name": HTTP_SOURCE,
            "type": "HTTP",
            "httpConfig": {"endpoint": "https://127.0.0.1:1"},
        }),
    ];
    for body in &sources {
        let (status, source) = appsync(
            router,
            "POST",
            &format!("/v1/apis/{api_id}/datasources"),
            Some(body.clone()),
        )
        .await;
        assert_eq!(
            status, 200,
            "CreateDataSource {body} must answer 200, got {source}"
        );
    }
    // A UNIT resolver per data source: the definition ends its own step with the field's value,
    // so the backend the data source names is never called and only WHICH data source the
    // resolver names is under test.
    for (field, source) in [
        ("greeting", LOCAL_SOURCE),
        ("invoked", LAMBDA_SOURCE),
        ("fetched", HTTP_SOURCE),
    ] {
        let (status, resolver) = appsync(
            router,
            "POST",
            &format!("/v1/apis/{api_id}/types/Query/resolvers"),
            Some(json!({
                "fieldName": field,
                "kind": "UNIT",
                "dataSourceName": source,
                "code": format!(
                    "export function request(ctx) {{ runtime.earlyReturn(\"{field}\"); }}\n\
                     export function response(ctx) {{ return ctx.result; }}\n"
                ),
                "runtime": {"name": RUNTIME.0, "runtimeVersion": RUNTIME.1},
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "CreateResolver for {field} must answer 200, got {resolver}"
        );
    }
    // And one PIPELINE resolver, which is "composed of" the functions it invokes
    // (`Resolver$kind`) rather than of a data source of its own.
    let (status, function) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/functions"),
        Some(json!({
            "name": "step",
            "dataSourceName": LOCAL_SOURCE,
            "code": "export function request(ctx) { return {}; }\n\
                     export function response(ctx) { return ctx.result; }\n",
            "runtime": {"name": RUNTIME.0, "runtimeVersion": RUNTIME.1},
        })),
    )
    .await;
    assert_eq!(status, 200, "CreateFunction must answer 200, got {function}");
    let function_id = function["functionConfiguration"]["functionId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let (status, resolver) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/types/Query/resolvers"),
        Some(json!({
            "fieldName": "composed",
            "kind": "PIPELINE",
            "pipelineConfig": {"functions": [function_id]},
            "code": "export function request(ctx) { runtime.earlyReturn(\"composed\"); }\n\
                     export function response(ctx) { return ctx.result; }\n",
            "runtime": {"name": RUNTIME.0, "runtimeVersion": RUNTIME.1},
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateResolver for the pipeline must answer 200, got {resolver}"
    );
    TracingApi {
        api_id,
        name,
        graphql,
        api_key: key["apiKey"]["id"].as_str().unwrap_or_default().to_string(),
    }
}
