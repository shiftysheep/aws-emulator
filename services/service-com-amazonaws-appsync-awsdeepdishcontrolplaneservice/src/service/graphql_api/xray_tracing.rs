// SPDX-License-Identifier: CC0-1.0

//! The X-RAY TRACE a GraphQL API with ACTIVE TRACING records for the requests its `GRAPHQL`
//! endpoint serves, and the header its answers name that trace in.
//!
//! # The rule this module implements
//!
//! `GraphqlApi$xrayEnabled` is "a flag indicating whether to use X-Ray tracing for the
//! `GraphqlApi`" (`smithy_query(query="doc",shape="GraphqlApi",member="xrayEnabled")`), and
//! that one record is the whole of what decides it. A request served by an API whose flag is
//! set is a HOP of a request chain, exactly as a request served by any other traced AWS
//! endpoint is:
//!
//! * the CHAIN is the one the caller named in the tracing header, where it named one in
//!   X-Ray's own form ([`::service_common::xray_trace::continued_root`]), and one started for
//!   this request where it named none or named text that is not a trace id — so a malformed
//!   header never fails the request;
//! * the ANSWER names that chain back, in the same header the request carried it in
//!   ([`TRACE_HEADER`]), so the client that made the call — and any collector reading the
//!   answer — learns which trace served it and can carry that root onward;
//! * the SAMPLING DECISION is the caller's where it took one, and this API's own where it did
//!   not: an API that is tracing records the requests it is asked about, and `Sampled=0` is a
//!   request that is served and whose trace is not recorded;
//! * the WORK is submitted to X-Ray as a segment document ([`segment_document`]) — the API's
//!   own span, hanging from the caller's span where the caller named one, with one SUBSEGMENT
//!   per field a resolver of the API resolved for the request. The segment's own `aws.app_sync`
//!   block names the API and the request it served, while each SUBSEGMENT's names THAT RESOLVER
//!   — the type that declares the field, the field itself, which kind of resolver ran and the
//!   data source it names ([`resolver_subsegment`]).
//!
//! An API whose flag is NOT set records nothing and names nothing: its answers carry no
//! tracing header at all, and no segment of its requests reaches X-Ray.
//!
//! Each reading of the header is `service_common`'s one reading of that form
//! ([`::service_common::xray_trace`]) rather than this service's own, because every hop of a
//! chain takes them the same way, and the submission is the one in-process X-Ray client an
//! emulated service reports its own work through ([`::service_common::xray_segments`]).
//!
//! # When it is reported
//!
//! Reporting is never part of answering: the segment goes out AFTER the endpoint has decided
//! what the client is served (beside what the API LOGS about the same request,
//! [`super::field_logs`]), and a submission X-Ray refused — or an emulator assembled without
//! X-Ray at all — is traced and nothing else.

use ::std::time::{Duration, SystemTime};

use ::serde_json::{json, Value as Json};

use super::execution::{Answer, FieldTrace};
use super::PlaneContext;
use crate::state::ComAmazonawsAppsyncAwsdeepdishcontrolplaneserviceState as ServiceStore;

/// The HTTP header a request's tracing context travels on, in both directions: the field the
/// caller names its chain in and the field this endpoint's answer names the chain it served
/// the request under in. The tree's one spelling of it.
pub use ::service_common::xray_trace::TRACE_HEADER;

/// The field of a tracing header that holds the trace id, as X-Ray spells it —
/// [`::service_common::xray_trace::trace_root`] is the READING of the same field, and this is
/// what the answer's own header writes.
const ROOT_FIELD: &str = "Root";

/// The `origin` the segment of a GraphQL API's request carries: the resource type that ran the
/// service, as X-Ray types a node an AWS AppSync GraphQL API reported.
pub const GRAPHQL_API_ORIGIN: &str = "AWS::AppSync::GraphQLAPI";

/// How many of a request's resolved fields ONE segment reports a subsegment for.
///
/// An emulator resource guard, NOT an AWS quota: how many fields one request resolves is what
/// the document chooses, and the subsegments of one document are bounded by X-Ray's own
/// ingestion, so the fields reported are the first this many the execution resolved.
const MAX_REPORTED_RESOLVERS: usize = 64;

/// Whether the API `api_id` RECORDS its requests at X-Ray: its `xrayEnabled` flag, read off
/// the API's own record.
///
/// The ONE reading of that question, so what the execution COLLECTS about each field
/// ([`super::execution`]) and what this module REPORTS cannot disagree about which APIs trace.
#[must_use]
pub fn records(store: &ServiceStore, api_id: &str) -> bool {
    store
        .graphql_apis
        .get(api_id)
        .is_some_and(|api| api.xray_enabled)
}

/// The trace ONE request is served under, for an API that is tracing: the chain, this API's
/// own span, the span the caller named as its parent, the decision, and what the segment
/// reports about the call itself.
#[derive(Debug, Clone)]
pub struct Traced {
    /// The chain the request belongs to: the caller's where it named one, and one started for
    /// this request where it did not.
    root: String,
    /// The span of the API's own work, which is the root of the trace where the caller named
    /// no span of its own.
    api_span: String,
    /// The span the CALLER named as the parent of this API's work, where it named one.
    caller_span: Option<String>,
    /// Whether this chain is RECORDED: the caller's decision where it took one, and this API's
    /// own — which records what it is asked about — where it did not.
    sampled: bool,
    /// `GraphqlApi$name`, "the API name", which is the name of the service that handled the
    /// request.
    api_name: String,
    /// The API's own ARN, which is the resource the segment is of.
    api_arn: String,
    /// The account that owns the API, which the segment's `aws` block names.
    account_id: String,
    /// The Region the API was created in, which is where the trace is held and what the
    /// segment's `aws` block names.
    region: String,
    /// The verb the request arrived with, as the segment's `http.request.method` reports it.
    method: String,
    /// The URL the request was made to, as the segment's `http.request.url` reports it.
    url: String,
}

impl Traced {
    /// The chain this request is served under.
    #[must_use]
    pub fn root(&self) -> &str {
        &self.root
    }

    /// The tracing header the ANSWER carries: the chain this request was served under, in the
    /// field X-Ray names a trace's root by.
    ///
    /// The root ALONE, which is what AppSync names on an answer: the caller asked which trace
    /// served its request, and the spans inside that trace are what the segments report.
    #[must_use]
    pub fn reported_header(&self) -> String {
        format!("{ROOT_FIELD}={}", self.root)
    }

    /// Whether the work of this request is SUBMITTED: a chain the decision says is recorded.
    #[must_use]
    pub fn records(&self) -> bool {
        self.sampled
    }
}

/// The trace the request `parts` describes is served under, or `None` where the API serving it
/// records none — an API whose `xrayEnabled` flag is not set, and one this store no longer
/// holds a record of.
///
/// The chain, the decision and the parent span are taken ONCE here, for the whole request, so
/// every answer it may be given and the segment it records name the same trace.
#[must_use]
pub fn traced(
    context: &PlaneContext,
    parts: &::http::request::Parts,
    at: SystemTime,
) -> Option<Traced> {
    let (api_name, api_arn, account_id) = {
        let store = context.state.lock();
        let api = store.graphql_apis.get(&context.api_id)?;
        if !api.xray_enabled {
            return None;
        }
        (api.name.clone(), api.arn.clone(), api.owner.clone())
    };
    let supplied = parts
        .headers
        .get(TRACE_HEADER)
        .and_then(|value| value.to_str().ok());
    let root = supplied
        .and_then(::service_common::xray_trace::continued_root)
        .map(str::to_string)
        .unwrap_or_else(|| ::service_common::xray_trace::mint_trace_id(at));
    Some(Traced {
        root,
        api_span: ::service_common::xray_trace::mint_span_id(),
        caller_span: supplied
            .and_then(::service_common::xray_trace::parent_span)
            .map(str::to_string),
        sampled: supplied
            .and_then(::service_common::xray_trace::sampling_decision)
            .unwrap_or(true),
        api_name,
        api_arn,
        account_id,
        region: context.region.clone(),
        method: parts.method.to_string(),
        url: requested_url(parts),
    })
}

/// The URL the request was made to, as a segment's `http.request.url` reports it: "the full
/// URL of the request, compiled from the protocol, hostname, and path of the request".
///
/// The hostname is the authority the request was ADDRESSED on — the API publishes the socket
/// its endpoint is served on, and that is what a client dialled — and the path is the one it
/// arrived at. A request that named no authority at all has no hostname to compile one from,
/// so the path is the whole of what is known about it.
fn requested_url(parts: &::http::request::Parts) -> String {
    let path = parts.uri.path();
    let host = parts
        .headers
        .get(::http::header::HOST)
        .and_then(|value| value.to_str().ok())
        .or_else(|| parts.uri.host())
        .unwrap_or_default();
    match host.is_empty() {
        true => path.to_string(),
        false => format!("https://{host}{path}"),
    }
}

/// One request this endpoint answered, as the API's own segment reports it.
#[derive(Debug)]
pub struct Served<'a> {
    /// The id the answer carries the request under, which is what joins this trace to what the
    /// API LOGGED about producing the same answer ([`super::field_logs`]).
    pub request_id: &'a str,
    /// The status the client was answered with.
    pub status: u16,
    /// When the endpoint began answering it.
    pub started: SystemTime,
    /// How long answering it took.
    pub latency: Duration,
    /// What executing the document came to, or `None` for a request refused before anything of
    /// it was executed — which has no field of the API to report a subsegment for.
    pub answer: Option<&'a Answer>,
    /// The ROOT OPERATION TYPE the request executed, as GraphQL names the three of them
    /// ([`super::execution::selected_operation_type`]) — `None` for a request that selected no
    /// operation of the API at all.
    pub operation_type: Option<&'static str>,
}

/// Submit the segment this API records for one request it served.
///
/// Call it with NO store guard held — it awaits. A request of an API that records nothing, and
/// a chain the decision says is not recorded, submit nothing at all.
pub async fn reported(context: &PlaneContext, traced: Option<&Traced>, served: &Served<'_>) {
    let Some(traced) = traced.filter(|traced| traced.records()) else {
        return;
    };
    ::service_common::xray_segments::report_segments_through(
        &context.callback,
        &context.region,
        vec![segment_document(&context.api_id, traced, served)],
    )
    .await;
}

/// The segment document this API records for one request it served.
///
/// Every value is read off the request, this API's own record and what the request was
/// answered with: the chain the header named, the API that served it, the verb and URL it
/// arrived at, the status it was answered with, the instants the endpoint began and finished
/// answering it, and one subsegment per field a resolver of the API resolved. The API's work
/// is a CHILD of the caller's where the caller named its own span, and the root of the trace
/// where it did not.
#[must_use]
pub fn segment_document(api_id: &str, traced: &Traced, served: &Served<'_>) -> String {
    let started = ::service_common::xray_segments::epoch_seconds(served.started);
    let ended = ::service_common::xray_segments::epoch_seconds(served.started + served.latency);
    let outcome = outcome_flags(served.status);
    // What the GraphQL API itself reports about the call, which the `aws.app_sync` block of an
    // AppSync segment carries: the API that served it, the id its answer carries the request
    // under, and the root operation type the request executed, named as that block names it —
    // in upper case, whatever keyword the document wrote the operation with.
    let mut app_sync = json!({
        "graphql_api_id": api_id,
        "request_id": served.request_id,
    });
    if let Some(operation) = served.operation_type {
        insert(
            &mut app_sync,
            "operation",
            json!(operation.to_ascii_uppercase()),
        );
    }
    let mut document = json!({
        "trace_id": traced.root,
        "id": traced.api_span,
        // "the name of the service that handled the request" (`PutTraceSegments`), which for a
        // GraphQL API is the API itself.
        "name": traced.api_name,
        "start_time": started,
        "end_time": ended,
        "origin": GRAPHQL_API_ORIGIN,
        "resource_arn": traced.api_arn,
        // The outcome FLAGS X-Ray reads a segment's own result off ([`outcome_flags`]).
        "error": outcome.error,
        "throttle": outcome.throttle,
        "fault": outcome.fault,
        // What the trace is about, as the annotations a reader filters a trace by: the API
        // that served the request and the id its answer carries.
        "annotations": {
            "graphQLAPIId": api_id,
            "requestId": served.request_id,
        },
        "http": {
            "request": {
                "method": traced.method,
                "url": traced.url,
            },
            "response": {
                "status": served.status,
            },
        },
        // What the AWS SERVICE that handled the request reports about itself: the account and
        // the Region the API belongs to, and the service-specific block naming the GraphQL API
        // that served it.
        "aws": {
            "account_id": traced.account_id,
            "region": traced.region,
            "app_sync": app_sync,
        },
    });
    if let Some(caller_span) = traced.caller_span.as_deref() {
        insert(&mut document, "parent_id", json!(caller_span));
    }
    let subsegments = resolver_subsegments(traced, served);
    if !subsegments.is_empty() {
        insert(&mut document, "subsegments", Json::Array(subsegments));
    }
    document.to_string()
}

/// One subsegment per field a RESOLVER of the API resolved for this request, in the order the
/// execution resolved them.
///
/// A field the API attaches no resolver to is a member of the value its parent resolved to
/// rather than work of its own, so it is not a span: the spans inside an API's segment are the
/// resolvers it invoked. Each span covers exactly the part of the request that field took —
/// the offset the execution began resolving it at and the span it ran for, both of which the
/// execution already measures for the API's own field logging ([`FieldTrace`]).
fn resolver_subsegments(traced: &Traced, served: &Served<'_>) -> Vec<Json> {
    let traces = served
        .answer
        .map(|answer| answer.traces.as_slice())
        .unwrap_or_default();
    traces
        .iter()
        .filter(|trace| trace.resolver_arn.is_some())
        .take(MAX_REPORTED_RESOLVERS)
        .map(|trace| resolver_subsegment(traced, served, trace))
        .collect()
}

/// The subsegment covering ONE resolved field.
fn resolver_subsegment(traced: &Traced, served: &Served<'_>, trace: &FieldTrace) -> Json {
    let began = served.started + trace.start_offset;
    // What the API reports about the RESOLVER this span covers, which the `aws.app_sync` block
    // of a resolver subsegment carries: where the field sits (the type that declares it and the
    // field's own name), which kind of resolver resolved it, and the data source that resolver
    // names — the type the API's own record of that data source states, and the name it is held
    // under. Every value is read off the resolver and data-source records the API holds, so a
    // reader can group the span by type and field or by the backend it hit.
    let mut app_sync = json!({
        "type_name": trace.parent_type,
        "field_name": trace.field_name,
    });
    if let Some(kind) = trace.resolver_kind.as_deref() {
        insert(&mut app_sync, "resolver_type", json!(kind));
    }
    // A resolver that names no data source — a `PIPELINE` resolver, which resolves through the
    // functions it invokes — describes none here, and neither does one whose API no longer
    // holds the data source it names.
    if let Some(kind) = trace.data_source_type.as_deref() {
        insert(&mut app_sync, "resolver_datasource_type", json!(kind));
    }
    if let Some(name) = trace.data_source_name.as_deref() {
        insert(&mut app_sync, "resolver_datasource_name", json!(name));
    }
    let mut subsegment = json!({
        "id": ::service_common::xray_trace::mint_span_id(),
        "name": resolver_name(trace),
        "parent_id": traced.api_span,
        "start_time": ::service_common::xray_segments::epoch_seconds(began),
        "end_time": ::service_common::xray_segments::epoch_seconds(began + trace.duration),
        // A field that did not resolve is reported as an error of the span that resolved it:
        // the result the client is served carries that field's error.
        "error": trace.error.is_some(),
        "aws": { "app_sync": app_sync },
    });
    if let Some(message) = trace.error.as_deref() {
        insert(&mut subsegment, "cause", json!({ "message": message }));
    }
    subsegment
}

/// What one resolver's span is CALLED: the field the resolver is attached to, under the type
/// that declares it — the same pair the API's enhanced resolver-level series names a resolver
/// by ("recorded by API ID and resolver name").
fn resolver_name(trace: &FieldTrace) -> String {
    format!("{}.{}", trace.parent_type, trace.field_name)
}

/// The three OUTCOME flags a segment document carries, as X-Ray derives each from the status
/// the request was answered with: "`error` — boolean indicating that a client error occurred
/// (response status code was 4XX Client Error)", "`throttle` — boolean indicating that a
/// request was throttled (response status code was 429 Too Many Requests)" and "`fault` —
/// boolean indicating that a server error occurred (response status code was 5XX Server
/// Error)". They are EXCLUSIVE, and a throttle is reported as the throttle rather than as the
/// client error its status also is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Outcome {
    error: bool,
    throttle: bool,
    fault: bool,
}

/// The flags `status` gives, per the member documentation on [`Outcome`].
fn outcome_flags(status: u16) -> Outcome {
    Outcome {
        error: (400..500).contains(&status) && status != THROTTLED_STATUS,
        throttle: status == THROTTLED_STATUS,
        fault: (500..600).contains(&status),
    }
}

/// The status a THROTTLED request is answered with, which is the one 4xx X-Ray reports as a
/// throttle rather than as a client error.
const THROTTLED_STATUS: u16 = 429;

/// Put `value` on `document`, which is an object every caller here builds with `json!`.
fn insert(document: &mut Json, member: &str, value: Json) {
    if let Some(object) = document.as_object_mut() {
        object.insert(member.to_string(), value);
    }
}

#[cfg(test)]
mod tests {
    use ::std::time::{Duration, SystemTime, UNIX_EPOCH};

    use ::serde_json::{json, Value as Json};

    use super::{segment_document, Served, Traced, GRAPHQL_API_ORIGIN};
    use crate::service::graphql_api::execution::{Answer, FieldTrace};

    /// A trace context as [`super::traced`] builds one, for the chain and the caller span a row
    /// states.
    fn context(root: &str, caller_span: Option<&str>, sampled: bool) -> Traced {
        Traced {
            root: root.to_string(),
            api_span: "1111111111111111".to_string(),
            caller_span: caller_span.map(str::to_string),
            sampled,
            api_name: "the-api".to_string(),
            api_arn: "arn:aws:appsync:us-west-2:000000000000:apis/abc".to_string(),
            account_id: "000000000000".to_string(),
            region: "us-west-2".to_string(),
            method: "POST".to_string(),
            url: "https://127.0.0.1:1/graphql".to_string(),
        }
    }

    /// RULE: a tracing API's answer names the chain it served the request under, and the
    /// segment it records is of that same chain — over a TABLE whose rows differ along the
    /// chain, whether the caller named a parent span and what the decision says.
    #[test]
    fn the_answer_and_the_segment_name_the_chain_the_request_was_served_under() {
        let rows: [(&str, &str, Option<&str>, bool); 4] = [
            (
                "a chain the caller named, with no span of its own",
                "1-5759e988-bd862e3fe1be46a994272793",
                None,
                true,
            ),
            (
                "a chain the caller named under a span of its own",
                "1-5759e988-bd862e3fe1be46a994272794",
                Some("53995c3f42cd8ad8"),
                true,
            ),
            (
                "a chain started for this request",
                "1-00000000-000000000000000000000000",
                None,
                true,
            ),
            (
                "a chain the caller declined to have recorded",
                "1-5759e988-bd862e3fe1be46a994272795",
                None,
                false,
            ),
        ];
        for (case, root, caller_span, sampled) in rows {
            let traced = context(root, caller_span, sampled);
            assert_eq!(
                traced.reported_header(),
                format!("Root={root}"),
                "case {case:?}: the answer must name the chain, got {:?}",
                traced.reported_header()
            );
            assert_eq!(
                traced.records(),
                sampled,
                "case {case:?}: expected the work to be recorded={sampled}, got {}",
                traced.records()
            );
            let document: Json = ::serde_json::from_str(&segment_document(
                "abc",
                &traced,
                &Served {
                    request_id: "a-request",
                    status: 200,
                    started: UNIX_EPOCH + Duration::from_secs(1_480_615_200),
                    latency: Duration::from_millis(20),
                    answer: None,
                    operation_type: Some("Query"),
                },
            ))
            .expect("the segment document is JSON");
            assert_eq!(
                (
                    document["trace_id"].as_str(),
                    document["origin"].as_str(),
                    document["parent_id"].as_str(),
                    document["error"].as_bool(),
                    document["http"]["response"]["status"].as_u64(),
                    document["aws"]["app_sync"]["operation"].as_str(),
                ),
                (
                    Some(root),
                    Some(GRAPHQL_API_ORIGIN),
                    caller_span,
                    Some(false),
                    Some(200),
                    Some("QUERY"),
                ),
                "case {case:?}: expected the segment of that chain, got {document}"
            );
        }
    }

    /// RULE: the outcome flags a segment carries are the ones the answered status gives — over
    /// a TABLE spanning each class of status this endpoint answers, including both bounds of
    /// the client-error range and the one status reported as a throttle.
    #[test]
    fn the_segment_reports_the_outcome_the_answered_status_gives() {
        let rows: [(&str, u16, (bool, bool, bool)); 7] = [
            ("a request the api resolved", 200, (false, false, false)),
            ("the first client error", 400, (true, false, false)),
            ("an unauthorized request", 401, (true, false, false)),
            ("a throttled request", 429, (false, true, false)),
            ("the last client error", 499, (true, false, false)),
            ("a server error", 500, (false, false, true)),
            ("the last server error", 599, (false, false, true)),
        ];
        for (case, status, (error, throttle, fault)) in rows {
            let document: Json = ::serde_json::from_str(&segment_document(
                "abc",
                &context("1-5759e988-bd862e3fe1be46a994272793", None, true),
                &Served {
                    request_id: "a-request",
                    status,
                    started: SystemTime::now(),
                    latency: Duration::from_millis(1),
                    answer: None,
                    operation_type: Some("Query"),
                },
            ))
            .expect("the segment document is JSON");
            assert_eq!(
                (
                    document["error"].as_bool(),
                    document["throttle"].as_bool(),
                    document["fault"].as_bool(),
                ),
                (Some(error), Some(throttle), Some(fault)),
                "case {case:?}: expected the flags {:?} for {status}, got {document}",
                json!([error, throttle, fault])
            );
        }
    }

    /// One resolved field as the execution hands it to the reporting: where it sits, the
    /// resolver that resolved it, and the data source that resolver names (`None` for the
    /// name a resolver that names none has, and `None` for the type of one whose record the
    /// API no longer holds).
    fn trace(
        parent_type: &str,
        field_name: &str,
        resolver_kind: &str,
        data_source: (Option<&str>, Option<&str>),
    ) -> FieldTrace {
        FieldTrace {
            path: vec![json!(field_name)],
            parent_type: parent_type.to_string(),
            field_name: field_name.to_string(),
            return_type: "String".to_string(),
            resolver_arn: Some(format!(
                "arn:aws:appsync:us-west-2:000000000000:apis/abc/types/\
                 {parent_type}/resolvers/{field_name}"
            )),
            resolver_kind: Some(resolver_kind.to_string()),
            data_source_name: data_source.0.map(str::to_string),
            data_source_type: data_source.1.map(str::to_string),
            start_offset: Duration::from_millis(1),
            duration: Duration::from_millis(2),
            error: None,
            context: Json::Null,
            steps: Vec::new(),
        }
    }

    /// RULE: the `aws.app_sync` block of a RESOLVER subsegment describes that resolver — the
    /// type that declares the field, the field's own name, which kind of resolver ran and the
    /// data source it names — and carries nothing of the segment-level block.
    ///
    /// A TABLE whose rows differ along what the rule generalises over: the type declaring the
    /// field, the kind of resolver, the type of the data source it names, and whether it names
    /// a data source at all. Source of the values: `DataSourceType`
    /// (`smithy_query(query="shape",shape="DataSourceType")`) and `ResolverKind`, whose two
    /// values are the crate's own [`crate::state::UNIT_KIND`] and
    /// [`crate::state::PIPELINE_KIND`].
    #[test]
    fn a_resolver_subsegment_describes_the_resolver_that_resolved_the_field() {
        let rows: [(&str, FieldTrace, Json); 5] = [
            (
                "a unit resolver over a data source with no backend",
                trace("Query", "greeting", "UNIT", (Some("local"), Some("NONE"))),
                json!({
                    "type_name": "Query",
                    "field_name": "greeting",
                    "resolver_type": "UNIT",
                    "resolver_datasource_type": "NONE",
                    "resolver_datasource_name": "local",
                }),
            ),
            (
                "a unit resolver over a table",
                trace(
                    "Query",
                    "note",
                    "UNIT",
                    (Some("notes"), Some("AMAZON_DYNAMODB")),
                ),
                json!({
                    "type_name": "Query",
                    "field_name": "note",
                    "resolver_type": "UNIT",
                    "resolver_datasource_type": "AMAZON_DYNAMODB",
                    "resolver_datasource_name": "notes",
                }),
            ),
            (
                "a unit resolver of another type over a function",
                trace(
                    "Mutation",
                    "publish",
                    "UNIT",
                    (Some("publisher"), Some("AWS_LAMBDA")),
                ),
                json!({
                    "type_name": "Mutation",
                    "field_name": "publish",
                    "resolver_type": "UNIT",
                    "resolver_datasource_type": "AWS_LAMBDA",
                    "resolver_datasource_name": "publisher",
                }),
            ),
            (
                "a pipeline resolver, which names no data source of its own",
                trace("Query", "composed", "PIPELINE", (None, None)),
                json!({
                    "type_name": "Query",
                    "field_name": "composed",
                    "resolver_type": "PIPELINE",
                }),
            ),
            (
                "a resolver naming a data source the api no longer holds",
                trace("Query", "orphaned", "UNIT", (Some("removed"), None)),
                json!({
                    "type_name": "Query",
                    "field_name": "orphaned",
                    "resolver_type": "UNIT",
                    "resolver_datasource_name": "removed",
                }),
            ),
        ];
        let answer = Answer {
            traces: rows.iter().map(|(_, trace, _)| trace.clone()).collect(),
            ..Answer::default()
        };
        let document: Json = ::serde_json::from_str(&segment_document(
            "abc",
            &context("1-5759e988-bd862e3fe1be46a994272796", None, true),
            &Served {
                request_id: "a-request",
                status: 200,
                started: UNIX_EPOCH + Duration::from_secs(1_480_615_200),
                latency: Duration::from_millis(20),
                answer: Some(&answer),
                operation_type: Some("Query"),
            },
        ))
        .expect("the segment document is JSON");
        let subsegments = document["subsegments"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            subsegments.len(),
            rows.len(),
            "expected one subsegment per resolved resolver, got {document}"
        );
        for ((case, trace, expected), subsegment) in rows.iter().zip(&subsegments) {
            assert_eq!(
                subsegment["name"].as_str(),
                Some(format!("{}.{}", trace.parent_type, trace.field_name).as_str()),
                "case {case:?}: the span is named for the field it resolved, got {subsegment}"
            );
            assert_eq!(
                &subsegment["aws"]["app_sync"], expected,
                "case {case:?}: expected the resolver's own block {expected}, got {subsegment}"
            );
        }
    }
}
