// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS a request it refuses, end to end over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with a restJson1
//! request — so what is asserted is the body an SDK client reads.
//!
//! The rules under test, each over a SET of inputs rather than one request:
//!
//! * a value outside a MODELLED input constraint is HTTP 400 with the modelled
//!   `ValidationException`, whose `message` is the uncounted envelope over one clause per
//!   violated member — the member addressed by the JSON POINTER the model's
//!   `ValidationExceptionField$path` documentation asks for, both declared bounds where the
//!   member declares two, the LENGTH of the value for a `@length` violation and no echo of
//!   the value itself — and whose `fieldList` names that same pointer with that same
//!   clause;
//! * one member is reported ONCE: the `@pattern` violation a `@length` violation at the
//!   same member implies is not stated beside it;
//! * a `reportId` no submission minted is HTTP 404 whose message names the id that was
//!   looked up;
//! * a `nextToken` this listing never issued is HTTP 400 with AWS's fixed text for a stale
//!   cursor.
//!
//! Nothing here waits or measures the host: the emulator's clock is stopped by the
//! harness.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_abusesignal_abusereportapi::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the caller's credential scope names.
const REGION: &str = "eu-west-2";

/// The envelope every constraint refusal of this service opens with: no violation count.
const ENVELOPE: &str = "validation error detected. ";

/// `CorrelationId`'s modelled bounds (`@length(1..256)`, `^[a-zA-Z0-9-_]{1,256}$`), read
/// off `smithy_query(query="shape", shape="CorrelationId")`.
const CORRELATION_ID_MIN: usize = 1;
/// See [`CORRELATION_ID_MIN`].
const CORRELATION_ID_MAX: usize = 256;
/// `CorrelationId`'s modelled `@pattern`, as the model writes it.
const CORRELATION_ID_PATTERN: &str = "^[a-zA-Z0-9-_]{1,256}$";

/// `ReportId`'s modelled bounds (`@length(20..64)`, `^[a-zA-Z0-9]{20,64}$`), read off
/// `smithy_query(query="shape", shape="ReportId")`.
const REPORT_ID_MIN: usize = 20;
/// See [`REPORT_ID_MIN`].
const REPORT_ID_MAX: usize = 64;

/// `NextToken`'s modelled bounds (`@length(1..1024)`), read off
/// `smithy_query(query="shape", shape="NextToken")`.
const NEXT_TOKEN_MAX: usize = 1024;

/// `maxResults`' modelled `@range` for `ListAbuseReportStatuses` (1..50), read off
/// `smithy_query(query="operation", operation="ListAbuseReportStatuses")`.
const MAX_RESULTS_MIN: i64 = 1;
/// See [`MAX_RESULTS_MIN`].
const MAX_RESULTS_MAX: i64 = 50;

/// An abuse-signal emulator and the one wire path into it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        // With the clock stopped, no lifecycle step falls due while a case runs, so no
        // assertion here can depend on how fast the host ran the case before it.
        service_common::clock::stop(&*engine).expect("the in-memory engine holds a clock");
        Self { router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let payload = body
            .map(|value| serde_json::to_vec(&value).expect("a serializable request body"))
            .unwrap_or_default();
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://abuse.{REGION}.amazonaws.com{path}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260112/{REGION}/abuse/aws4_request, \
                     SignedHeaders=host, Signature=abc"
                ),
            )
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let raw = response.into_body();
        let parsed = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or_else(|error| {
                panic!(
                    "{method} {path} answered {status} with a body that is not JSON ({error}): {:?}",
                    String::from_utf8_lossy(&raw)
                )
            })
        };
        (status, parsed)
    }

    async fn create(&self, body: Value) -> (u16, Value) {
        self.call("POST", "/v1/abuse", Some(body)).await
    }

    /// Submit a report that must be accepted, answering its `reportId`.
    async fn create_ok(&self, case: &str, body: Value) -> String {
        let (status, response) = self.create(body).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected HTTP 202 from CreateAbuseReport, got {status} ({response})"
        );
        text(&response, "reportId")
    }

    async fn get(&self, report_id: &str) -> (u16, Value) {
        self.call("GET", &format!("/v1/abuse/{report_id}"), None).await
    }

    async fn list(&self, query: &str) -> (u16, Value) {
        self.call("GET", &format!("/v1/abusestatuses{query}"), None)
            .await
    }
}

/// The smallest XARF document this service accepts.
fn core_document(kind: &str) -> Value {
    json!({ "category": "content", "type": kind })
}

/// A string member of a response, or the empty string when it carries none.
fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The error code `restJson1` puts in `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The `path`/`message` pairs of a refusal's `fieldList`, or `None` when it carries none.
fn field_list(body: &Value) -> Option<Vec<(String, String)>> {
    Some(
        body.get("fieldList")?
            .as_array()?
            .iter()
            .map(|field| (text(field, "path"), text(field, "message")))
            .collect(),
    )
}

/// The clause a refusal states for `pointer`, with neither value echoed nor count stated.
fn clause(pointer: &str, subject: &str, requirement: &str) -> String {
    format!("{subject}at '{pointer}' failed to satisfy constraint: {requirement}")
}

/// The requirement a member bounded on both sides by `@length` states.
fn length_window(min: usize, max: usize) -> String {
    format!("Member must have length between {min} and {max}, inclusive")
}

/// A listing query string carrying one raw parameter.
fn listing(parameter: &str, value: &str) -> String {
    format!("?{parameter}={value}")
}

/// RULE: a value outside a modelled input constraint is the modelled `ValidationException`
/// — status 400, the uncounted envelope over one clause per violated member, the member
/// addressed as a JSON pointer, both declared bounds where the member declares two, the
/// LENGTH of the value for a `@length` violation, no echo of the value — and `fieldList`
/// names that pointer with that same clause.
#[tokio::test]
async fn a_constraint_refusal_states_the_member_as_a_json_pointer() {
    let emulator = Emulator::new();

    // The rows differ along what the rule generalises over: which operation carries the
    // member (a query parameter, a URI label, a request-body member), which constraint
    // class broke (a length floor, a length ceiling, a range, a pattern, an absent
    // required member), and which end of the bound the value fell outside.
    //
    // (case, the request, the pointer the refusal must name, the clause's subject, the
    //  requirement)
    let rows: Vec<(&str, Request, &str, String, String)> = vec![
        (
            "a correlationId past its length ceiling",
            Request::List(listing("correlationId", &"a".repeat(CORRELATION_ID_MAX + 1))),
            "/correlationId",
            format!("Value with length {} ", CORRELATION_ID_MAX + 1),
            length_window(CORRELATION_ID_MIN, CORRELATION_ID_MAX),
        ),
        (
            "a correlationId below its length floor",
            Request::List(listing("correlationId", "")),
            "/correlationId",
            "Value with length 0 ".to_string(),
            length_window(CORRELATION_ID_MIN, CORRELATION_ID_MAX),
        ),
        (
            "a correlationId of admissible length outside its pattern",
            Request::List(listing("correlationId", "case%201")),
            "/correlationId",
            "Value ".to_string(),
            format!("Member must satisfy regular expression pattern: {CORRELATION_ID_PATTERN}"),
        ),
        (
            "a nextToken past its length ceiling",
            Request::List(listing("nextToken", &"0".repeat(NEXT_TOKEN_MAX + 1))),
            "/nextToken",
            format!("Value with length {} ", NEXT_TOKEN_MAX + 1),
            length_window(1, NEXT_TOKEN_MAX),
        ),
        (
            "a maxResults below its range",
            Request::List(listing("maxResults", &(MAX_RESULTS_MIN - 1).to_string())),
            "/maxResults",
            "Value ".to_string(),
            format!("Member must be between {MAX_RESULTS_MIN} and {MAX_RESULTS_MAX}, inclusive"),
        ),
        (
            "a maxResults above its range",
            Request::List(listing("maxResults", &(MAX_RESULTS_MAX + 1).to_string())),
            "/maxResults",
            "Value ".to_string(),
            format!("Member must be between {MAX_RESULTS_MIN} and {MAX_RESULTS_MAX}, inclusive"),
        ),
        (
            "a reportId label below its length floor",
            Request::Get("a".repeat(REPORT_ID_MIN - 1)),
            "/reportId",
            format!("Value with length {} ", REPORT_ID_MIN - 1),
            length_window(REPORT_ID_MIN, REPORT_ID_MAX),
        ),
        (
            "a reportId label past its length ceiling",
            Request::Get("b".repeat(REPORT_ID_MAX + 1)),
            "/reportId",
            format!("Value with length {} ", REPORT_ID_MAX + 1),
            length_window(REPORT_ID_MIN, REPORT_ID_MAX),
        ),
        (
            "a reportId label of admissible length outside its pattern",
            Request::Get(format!("{}-{}", "c".repeat(REPORT_ID_MIN - 1), "d")),
            "/reportId",
            "Value ".to_string(),
            "Member must satisfy regular expression pattern: ^[a-zA-Z0-9]{20,64}$".to_string(),
        ),
        (
            "a body correlationId past its length ceiling",
            Request::Create(json!({
                "report": { "xarf": core_document("phishing") },
                "correlationId": "e".repeat(CORRELATION_ID_MAX + 1),
            })),
            "/correlationId",
            format!("Value with length {} ", CORRELATION_ID_MAX + 1),
            length_window(CORRELATION_ID_MIN, CORRELATION_ID_MAX),
        ),
        (
            "an absent required body member",
            Request::Create(json!({ "correlationId": "case-1" })),
            "/report",
            "Value ".to_string(),
            "Member must not be null".to_string(),
        ),
    ];

    for (case, request, pointer, subject, requirement) in rows {
        let (status, refused) = request.send(&emulator).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for a value the model does not admit, got {status} \
             ({refused})"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: expected the modelled validation refusal, got {refused}"
        );
        let expected_clause = clause(pointer, &subject, &requirement);
        assert_eq!(
            text(&refused, "message"),
            format!("{ENVELOPE}{expected_clause}"),
            "case {case:?}: expected the envelope over {expected_clause:?}, got {refused}"
        );
        assert_eq!(
            field_list(&refused),
            Some(vec![(pointer.to_string(), expected_clause.clone())]),
            "case {case:?}: expected fieldList to name {pointer:?} with that same clause, got \
             {refused}"
        );
    }
}

/// RULE: one member is reported ONCE — the `@pattern` violation a `@length` violation at
/// the same member implies is not stated beside it — and a value the model DOES admit is
/// not refused at all.
#[tokio::test]
async fn one_member_is_reported_once_and_an_admissible_value_is_served() {
    let emulator = Emulator::new();

    // Every row's value breaks BOTH the member's `@length` and the `@pattern` whose own
    // quantifier repeats that length, so a refusal that stated each constraint separately
    // would carry two clauses.
    let doubly_broken: [(&str, Request, &str); 4] = [
        (
            "a correlationId one character past both bounds",
            Request::List(listing("correlationId", &"f".repeat(CORRELATION_ID_MAX + 1))),
            "/correlationId",
        ),
        (
            "a correlationId far past both bounds",
            Request::List(listing("correlationId", &"g".repeat(CORRELATION_ID_MAX * 2))),
            "/correlationId",
        ),
        (
            "a reportId one character short of both bounds",
            Request::Get("h".repeat(REPORT_ID_MIN - 1)),
            "/reportId",
        ),
        (
            "a reportId one character past both bounds",
            Request::Get("i".repeat(REPORT_ID_MAX + 1)),
            "/reportId",
        ),
    ];
    for (case, request, pointer) in doubly_broken {
        let (status, refused) = request.send(&emulator).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} ({refused})"
        );
        let fields = field_list(&refused)
            .unwrap_or_else(|| panic!("case {case:?}: expected a fieldList, got {refused}"));
        assert_eq!(
            fields.len(),
            1,
            "case {case:?}: expected the member reported once, got {fields:?}"
        );
        assert_eq!(
            fields[0].0, pointer,
            "case {case:?}: expected fieldList to name {pointer:?}, got {:?}",
            fields[0].0
        );
        assert!(
            fields[0].1.contains("Member must have length between"),
            "case {case:?}: expected the length clause to be the one stated, got {:?}",
            fields[0].1
        );
        assert!(
            !text(&refused, "message").contains("regular expression pattern"),
            "case {case:?}: expected no pattern clause beside the length one, got {refused}"
        );
    }

    // The same members at each published bound, and one step inside it, are admitted: the
    // refusals above are about the value, not about the operation.
    let minted = emulator
        .create_ok(
            "a stored report",
            json!({ "report": { "xarf": core_document("spam") } }),
        )
        .await;
    for (case, length) in [
        ("the shortest correlationId the model admits", CORRELATION_ID_MIN),
        ("a correlationId inside both bounds", 32),
        ("the longest correlationId the model admits", CORRELATION_ID_MAX),
    ] {
        let (status, page) = emulator
            .list(&listing("correlationId", &"j".repeat(length)))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected a correlationId of {length} characters to be served, got \
             {status} ({page})"
        );
    }
    let (status, served) = emulator.get(&minted).await;
    assert_eq!(
        status, 200,
        "case \"a minted reportId\": expected the stored report to be served, got {status} \
         ({served})"
    );
}

/// RULE: a `reportId` no submission minted is the modelled 404 whose message names the id
/// that was looked up — the fixed text around the id the request carried, and nothing of
/// any other request.
#[tokio::test]
async fn a_report_that_was_never_minted_is_named_in_the_not_found_message() {
    let emulator = Emulator::new();
    let minted = emulator
        .create_ok(
            "a stored report",
            json!({ "report": { "xarf": core_document("phishing") } }),
        )
        .await;

    // The rows differ along the form of a well-formed id the store never minted: each
    // published bound of `ReportId`, digits only, letters only, and a mixed-case value.
    let rows: [(&str, String); 5] = [
        ("the shortest id the model admits", "A".repeat(REPORT_ID_MIN)),
        ("the longest id the model admits", "b".repeat(REPORT_ID_MAX)),
        ("digits only", "9".repeat(24)),
        ("letters only", "abcdefghijklmnopqrstuvwxyz".to_string()),
        ("a mixed-case value", "Ab12Cd34Ef56Gh78Ij90".to_string()),
    ];
    for (case, report_id) in rows {
        assert_ne!(
            report_id, minted,
            "case {case:?}: the row must name an id no submission minted"
        );
        let (status, refused) = emulator.get(&report_id).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404 for an id no submission minted, got {status} \
             ({refused})"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {case:?}: expected the modelled not-found, got {refused}"
        );
        assert_eq!(
            text(&refused, "message"),
            format!("Report with ID {report_id} not found"),
            "case {case:?}: expected the message to name the id that was looked up, got {refused}"
        );
        assert_eq!(
            text(&refused, "resourceId"),
            report_id,
            "case {case:?}: expected the id that was looked up in resourceId, got {refused}"
        );
    }
}

/// RULE: a `nextToken` this listing never issued is the modelled 400 stating AWS's fixed
/// text for a stale cursor — the whole message, with nothing of the token in it.
#[tokio::test]
async fn a_cursor_this_listing_never_issued_states_the_fixed_text() {
    let emulator = Emulator::new();
    for position in 0..3 {
        emulator
            .create_ok(
                &format!("submission {position}"),
                json!({
                    "report": { "xarf": {
                        "category": "content",
                        "type": "phishing",
                        "description": format!("submission {position}"),
                    } },
                    "correlationId": "case-1",
                }),
            )
            .await;
    }
    let first = emulator.list("?maxResults=1").await.1;
    let issued = text(&first, "nextToken");
    // The rows below address the cursor by character offset, so pin that it is the hex text
    // this listing hands back (`state::page_tokens`), long enough for a row to drop a byte
    // from: a row must fail for the cursor it names, not for an index into another encoding.
    assert!(
        issued.len() >= 4 && issued.chars().all(|c| c.is_ascii_hexdigit()),
        "a page of one of three must carry a hex nextToken of at least two bytes, got {first}"
    );

    // The rows differ along HOW the cursor fails: not a cursor at all, a cursor another
    // store authenticated, a truncated one, one with a byte changed, and an issued cursor
    // replayed under a filter it names no position in.
    let other = Emulator::new();
    for position in 0..2 {
        other
            .create_ok(
                &format!("another store's submission {position}"),
                json!({ "report": { "xarf": {
                    "category": "content",
                    "type": "spam",
                    "description": format!("another submission {position}"),
                } } }),
            )
            .await;
    }
    let foreign = text(&other.list("?maxResults=1").await.1, "nextToken");

    let rows: [(&str, String); 5] = [
        ("not a cursor at all", "notacursor".to_string()),
        ("a cursor another store issued", foreign),
        (
            "an issued cursor with its last hex byte dropped",
            issued[..issued.len() - 2].to_string(),
        ),
        (
            "an issued cursor with a hex character changed",
            format!(
                "{}{}",
                &issued[..issued.len() - 1],
                if issued.ends_with('0') { "1" } else { "0" }
            ),
        ),
        ("an issued cursor replayed under a filter", issued.clone()),
    ];
    for (case, token) in rows {
        let query = if case.ends_with("under a filter") {
            format!("?correlationId=case-1&maxResults=1&nextToken={token}")
        } else {
            format!("?maxResults=1&nextToken={token}")
        };
        let (status, refused) = emulator.list(&query).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for a cursor this listing did not issue, got \
             {status} ({refused})"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: expected the modelled validation refusal, got {refused}"
        );
        assert_eq!(
            text(&refused, "message"),
            "Invalid next token",
            "case {case:?}: expected AWS's fixed text for a stale cursor, got {refused}"
        );
        assert_eq!(
            field_list(&refused),
            None,
            "case {case:?}: the refusal states no modelled member, so it carries no fieldList, \
             got {refused}"
        );
    }
}

/// One request of a row, so the table can span the three operations without three tables.
enum Request {
    /// `CreateAbuseReport` with this body.
    Create(Value),
    /// `GetAbuseReportStatus` for this `reportId` label.
    Get(String),
    /// `ListAbuseReportStatuses` with this query string.
    List(String),
}

impl Request {
    async fn send(&self, emulator: &Emulator) -> (u16, Value) {
        match self {
            Self::Create(body) => emulator.create(body.clone()).await,
            Self::Get(report_id) => emulator.get(report_id).await,
            Self::List(query) => emulator.list(query).await,
        }
    }
}
