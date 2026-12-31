// SPDX-License-Identifier: CC0-1.0

//! The `Catalog` a HANDLER of this service judges, held against the model that declares
//! the member.
//!
//! THE RULE: a member leaves the dispatch boundary's constraint walk because of the
//! REFUSAL it has to carry — the modelled `ValidationException` and its 422, which a
//! pre-dispatch refusal cannot carry, since it takes the protocol's own status — and not
//! because the syntax the service publishes for it differs from the member's modelled
//! constraint. Where the two are the same syntax, as they are for `Catalog`, the handler
//! that judges the member admits exactly the values that modelled constraint admits, and
//! refuses every other one with the service's own 422.
//!
//! Three tests, each over a TABLE of catalog values spanning the ways a name can sit
//! inside or outside that syntax (the characters it admits, the separators it forbids at
//! either end and next to each other, the bare version number it excludes, both ends of
//! the length it admits, and a value the member's `@length` admits but the syntax does
//! not):
//!
//! 1. the syntax the service publishes for a catalog name is the modelled `@pattern`,
//!    character for character;
//! 2. the handler's predicate admits exactly what that modelled pattern admits, judged by
//!    an independent regex engine rather than by the crate's own predicate;
//! 3. end to end over HTTP, from a query-bound and a body-bound `Catalog` alike, a value
//!    outside that syntax is refused with the modelled `ValidationException`, its 422 and
//!    the sentence quoting the value and the syntax; a well-formed name other than the one
//!    catalog this service serves is refused as naming nothing it has; and the served
//!    catalog is refused for nothing at all. The boundary's own refusal (the protocol's
//!    400) is never the answer, which is what taking the member off the walk is for.
//!
//! The modelled pattern is written out here rather than read from the crate, so an
//! implementation that publishes a syntax of its own cannot make this suite pass by
//! quoting it.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_marketplacecatalog_awsmpseymour::state::{
    is_catalog_name, CATALOG_PATTERN,
};
use service_com_amazonaws_marketplacecatalog_awsmpseymour::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The modelled `Catalog` `@pattern`, written out from the model
/// (`smithy_query(query="shape", shape="Catalog")`: `@length(min: 1, max: 64)` with this
/// pattern, whose own `{1,47}` is the length it leaves reachable).
const MODELLED_CATALOG_PATTERN: &str =
    r"^(?![.-])(?!.*[.-]{2})(?![0-9]+\.[0-9.]+$)[a-zA-Z0-9.-]{1,47}(?<![.-])$";

/// The maximum of the modelled `Catalog` `@length`, which the pattern above leaves
/// unreachable — a row at this length is admitted by the length and refused by the syntax.
const MODELLED_CATALOG_MAX_LENGTH: usize = 64;

/// The longest a name the modelled pattern admits can be: its own `{1,47}`.
const CATALOG_NAME_MAX: usize = 47;

/// The catalog every operation's `Catalog` member documents as its fixed value.
const CATALOG: &str = "AWSMarketplace";

/// A SigV4 credential scope naming this service's signing name (`aws-marketplace`), which
/// is what routes a request here.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/aws-marketplace/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// One catalog value under test: what makes it a case, and the value itself.
struct Case {
    what: String,
    value: String,
}

/// Every catalog value the tables below run over, spanning the class the rule
/// generalises over rather than one recorded request.
fn cases() -> Vec<Case> {
    let case = |what: &str, value: String| Case {
        what: what.to_string(),
        value,
    };
    vec![
        case("the one catalog this service serves", CATALOG.to_string()),
        case("a single letter, the shortest name", "A".to_string()),
        case("a single digit", "0".to_string()),
        case("letters, digits, a dot and a hyphen", "aws-cat.0".to_string()),
        case("digits before a non-numeric tail", "1.0a".to_string()),
        case("a version number behind a letter", "v1.0".to_string()),
        case("the longest name the syntax admits", "a".repeat(CATALOG_NAME_MAX)),
        case(
            "one character past that length",
            "a".repeat(CATALOG_NAME_MAX + 1),
        ),
        case(
            "the member's whole modelled length",
            "a".repeat(MODELLED_CATALOG_MAX_LENGTH),
        ),
        case("a leading dot", ".AWSMarketplace".to_string()),
        case("a leading hyphen", "-AWSMarketplace".to_string()),
        case("a trailing dot", "AWSMarketplace.".to_string()),
        case("a trailing hyphen", "AWSMarketplace-".to_string()),
        case("two adjacent hyphens", "AWS--Marketplace".to_string()),
        case("a dot beside a hyphen", "AWS.-Marketplace".to_string()),
        case("an underscore", "AWS_Marketplace".to_string()),
        case("a space", "AWS Marketplace".to_string()),
        case("a bare version number", "1.0".to_string()),
        case("a longer bare version number", "10.0.1".to_string()),
        case("a non-ASCII letter", "AWSMarketplacé".to_string()),
        case("no value at all", String::new()),
    ]
}

/// Whether the MODELLED pattern admits `value`, judged by a regex engine that implements
/// the lookarounds the pattern is written with — the independent oracle every table below
/// is read against.
fn modelled_pattern_admits(value: &str) -> bool {
    static PATTERN: std::sync::OnceLock<fancy_regex::Regex> = std::sync::OnceLock::new();
    let pattern = PATTERN.get_or_init(|| {
        fancy_regex::Regex::new(MODELLED_CATALOG_PATTERN)
            .expect("the modelled Catalog pattern compiles")
    });
    pattern
        .is_match(value)
        .expect("the modelled Catalog pattern matches without backtracking away")
}

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        let raw = self.body["__type"].as_str().unwrap_or_default();
        raw.rsplit('#').next().unwrap_or(raw)
    }

    /// The modelled `ValidationException$Message`, or the empty string when absent.
    fn message(&self) -> String {
        self.body
            .pointer("/Message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "catalog.marketplace.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_EU_WEST_1);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// `value` as a query-string parameter carries it: every byte outside the unreserved set
/// percent-encoded, so the handler reads the value exactly as the case states it.
fn encoded(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(*byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// A one-change `StartChangeSet` body carrying `catalog`, every other member of which the
/// catalog accepts — so the row is judged for its `Catalog` alone.
fn start_change_set_body(catalog: &str) -> Value {
    json!({
        "Catalog": catalog,
        "ChangeSet": [{
            "ChangeType": "CreateProduct",
            "Entity": {"Type": "AmiProduct@1.0"},
            "Details": json!({"ProductTitle": "catalog-syntax"}).to_string(),
        }],
    })
}

/// Every request under test for one catalog value: the operation, how the request carries
/// the member, and the request itself.
fn requests(catalog: &str) -> Vec<(String, &'static str, String, Option<Value>)> {
    vec![
        (
            "CancelChangeSet (query-bound)".to_string(),
            "PATCH",
            format!(
                "/CancelChangeSet?catalog={}&changeSetId=cs-0000000000000",
                encoded(catalog)
            ),
            None,
        ),
        (
            "DescribeEntity (query-bound)".to_string(),
            "GET",
            format!(
                "/DescribeEntity?catalog={}&entityId=prod-0000000000000",
                encoded(catalog)
            ),
            None,
        ),
        (
            "ListAssessments (body-bound)".to_string(),
            "POST",
            "/ListAssessments".to_string(),
            Some(json!({"Catalog": catalog})),
        ),
        (
            "StartChangeSet (body-bound)".to_string(),
            "POST",
            "/StartChangeSet".to_string(),
            Some(start_change_set_body(catalog)),
        ),
    ]
}

/// RULE, first half: the syntax this service publishes for a catalog name is the modelled
/// `Catalog` `@pattern`, character for character — so the member being judged by a handler
/// is not a wider syntax being applied in place of the model's.
#[test]
fn the_published_catalog_syntax_is_the_modelled_pattern() {
    assert_eq!(
        CATALOG_PATTERN, MODELLED_CATALOG_PATTERN,
        "case {:?}: the syntax the service quotes back for a catalog must be the modelled \
         Catalog @pattern, got {CATALOG_PATTERN:?}",
        "the published catalog syntax"
    );
}

/// RULE, second half: the handler's own predicate admits exactly the values the modelled
/// pattern admits — judged by an independent regex engine, so the crate is not compared
/// with itself.
#[test]
fn the_handler_admits_exactly_the_modelled_catalog_pattern() {
    for Case { what, value } in cases() {
        let expected = modelled_pattern_admits(&value);
        let actual = is_catalog_name(&value);
        assert_eq!(
            actual, expected,
            "case {what:?} ({value:?}): the handler must judge a catalog name exactly as \
             the modelled pattern does, expected {expected}, got {actual}"
        );
    }
}

/// RULE: whichever of the two faults a catalog earns, it is answered with the modelled
/// `ValidationException` and its 422 — never the request boundary's own refusal — and the
/// catalog this service serves earns neither.
///
/// The rows cross every kind of value in the table with a query-bound and a body-bound
/// `Catalog`, a read and a mutating entry point.
#[tokio::test]
async fn a_catalog_is_judged_by_the_handler_with_the_modelled_422() {
    let router = emulator();

    for Case { what, value } in cases() {
        let syntax_fault = format!(
            "[Requested catalog '{value}' is invalid. It should match with \
             {MODELLED_CATALOG_PATTERN}.]"
        );
        let wrong_catalog_fault = format!("[Catalog: Catalog must be {CATALOG}, not {value:?}]");

        for (operation, method, uri, body) in requests(&value) {
            let case = format!("{operation} / {what} ({value:?})");
            let answer = call(&router, method, &uri, body).await;

            if value == CATALOG {
                assert_ne!(
                    answer.status, 422,
                    "case {case:?}: the catalog this service serves must not be refused for \
                     its Catalog, got {} with {:?}",
                    answer.status, answer.body
                );
                assert!(
                    !answer.message().contains("catalog")
                        && !answer.message().contains("Catalog"),
                    "case {case:?}: no catalog fault may be stated for the catalog this \
                     service serves, got {:?}",
                    answer.message()
                );
                continue;
            }

            assert_eq!(
                (answer.status, answer.error_code()),
                (422, "ValidationException"),
                "case {case:?}: a handler-judged Catalog must be refused with the modelled \
                 ValidationException and its 422, got {} {:?} with {:?}",
                answer.status,
                answer.error_code(),
                answer.body
            );
            let expected = if modelled_pattern_admits(&value) {
                &wrong_catalog_fault
            } else {
                &syntax_fault
            };
            assert_eq!(
                &answer.message(),
                expected,
                "case {case:?}: expected the service's own sentence, got {:?}",
                answer.body
            );
            // The boundary's aggregate arrives under a lowercase `message` and carries no
            // `Message` at all; a handler-stated refusal is the other way round.
            assert_eq!(
                answer.body.pointer("/message"),
                None,
                "case {case:?}: the refusal must be the handler's, not the request \
                 boundary's, got {:?}",
                answer.body
            );
        }
    }
}
