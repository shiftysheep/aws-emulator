// SPDX-License-Identifier: CC0-1.0

//! How `GET /revocations` answers a `platformId` outside the character class its
//! published contract declares for one, end to end over HTTP.
//!
//! The rule under test: a value outside a character class the API publishes for
//! an input member is refused at the request boundary — HTTP 400
//! `ValidationException` in the constraint envelope naming the member path and
//! the published expression — BEFORE the value is resolved against anything the
//! service holds. So the two answers a `platformId` can take stay distinct: a
//! value the class excludes is refused for its syntax (it is not a platform id
//! at all), while a value the class admits that names no published platform is
//! refused for the value it carried, named by the member that carried it
//! (`Invalid platformId: <value>`) — this read reports revocations, not
//! resources, so it states no resource as missing.
//!
//! The cases are tables spanning what the rule generalises over: which character
//! puts the value outside the class (a space, `!`, `/`, `.`, `+`, `:`, a
//! non-ASCII letter), where in the value it sits (leading, inside, trailing),
//! the empty value, how long the value is — and, on the other side, in-class
//! values that are unknown, and every id the catalog actually publishes.

use std::sync::Arc;

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use bytes::Bytes;
use serde_json::Value;
use service_com_amazonaws_signer_wallabyservice::state::{
    platform_id_pattern_refusal, REVOCATION_PLATFORM_ID_PATTERN, SIGNING_PLATFORM_CATALOG,
};
use service_com_amazonaws_signer_wallabyservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region these requests are signed for.
const REGION: &str = "us-west-2";

/// The access key id every request below is signed with.
const ACCESS_KEY_ID: &str = "AKIDEXAMPLE";

/// The account id every generated emulator presents (`EMULATOR_ACCOUNT_ID`),
/// spelled out here so a wrong account in the handlers fails.
const ACCOUNT_ID: &str = "000000000000";

/// The instant the `signatureTimestamp` of every request below names.
const BASE_EPOCH_SECS: i64 = 1_700_000_000;

/// The character class the route's published contract declares for a
/// `platformId`, written out rather than imported: a refusal quotes the
/// expression, so the text a client matches on is pinned here independently of
/// the service's own copy (which
/// [`the_published_expression_is_the_one_the_service_states`] holds to it).
const PLATFORM_ID_PATTERN: &str = "^[a-zA-Z0-9_-]+$";

/// The query string of one case: the `@httpQuery` parameters it carries.
type Params = Vec<(&'static str, String)>;

/// A SigV4 credential scope naming this service for `region`. It is what routes a
/// request to signer.
fn signed_for(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={ACCESS_KEY_ID}/20260101/{region}/signer/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the body as JSON.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error shape (`__type`), or the empty string on a success.
    fn shape(&self) -> &str {
        self.body["__type"].as_str().unwrap_or_default()
    }

    /// Whether the body carries a `code` member at all — the question a refusal of
    /// the revocation read is held to, which a present-but-empty member must not
    /// satisfy.
    fn carries_a_code(&self) -> bool {
        self.body.get("code").is_some()
    }

    /// The `message` member, or the empty string when the body carries none.
    fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }
}

/// `value` percent-encoded for ONE query value, which is what an SDK sends: a
/// `platformId` the class excludes carries characters a query string cannot hold
/// literally (a space, a `+`, a `%`), so everything outside the unreserved set
/// is encoded and the handler sees the value the case names.
fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

/// `GET /revocations` with exactly the query parameters given, each value
/// encoded the way a client sends it.
async fn get_revocations(router: &MultiServiceRouter, params: &Params) -> Answer {
    let query = params
        .iter()
        .map(|(name, value)| format!("{name}={}", encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    let uri = format!("/revocations?{query}");
    let request = ::http::Request::builder()
        .method("GET")
        .uri(&uri)
        .header("host", format!("signer.{REGION}.amazonaws.com"))
        .header("authorization", signed_for(REGION))
        .body(Bytes::new())
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body().to_vec();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "GET {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// A `signatureTimestamp` query value: the ISO 8601 (`date-time`) rendering a
/// `@httpQuery`-bound timestamp carries by default.
fn timestamp_param() -> String {
    DateTime::from_secs(BASE_EPOCH_SECS)
        .fmt(Format::DateTime)
        .expect("an epoch-based instant renders as date-time")
}

/// A certificate hash of the documented shape: two hex SHA-384 digests, the
/// subject certificate's TBS hash followed by its parent CA's
/// (`smithy_query(query="doc",shape="GetRevocationStatusRequest",
/// member="certificateHashes")`).
fn certificate_hash(child: &str, parent: &str) -> String {
    use sha2::Digest;
    format!(
        "{}{}",
        hex::encode(sha2::Sha384::digest(child.as_bytes())),
        hex::encode(sha2::Sha384::digest(parent.as_bytes()))
    )
}

/// A published `platformId`, taken from the catalog this service serves rather
/// than written out.
fn published_platform_id() -> &'static str {
    SIGNING_PLATFORM_CATALOG
        .first()
        .expect("this service publishes at least one signing platform")
        .platform_id
}

/// Every required query parameter of `GetRevocationStatus`, in the order the
/// model declares them, with `platform_id` as the one under test and every other
/// value one this endpoint serves: well-formed ARNs of this account and region
/// naming nothing stored, which the operation reports as "not revoked" rather
/// than refusing, so a case is only ever answered for its `platformId`.
fn request_for(platform_id: &str) -> Params {
    vec![
        ("signatureTimestamp", timestamp_param()),
        ("platformId", platform_id.to_string()),
        (
            "profileVersionArn",
            format!(
                "arn:aws:signer:{REGION}:{ACCOUNT_ID}:/signing-profiles/Class_Profile/abcde12345"
            ),
        ),
        (
            "jobArn",
            format!(
                "arn:aws:signer:{REGION}:{ACCOUNT_ID}:/signing-jobs/\
                 1a2b3c4d-5e6f-7890-abcd-ef1234567890"
            ),
        ),
        ("certificateHashes", certificate_hash("child", "root")),
    ]
}

/// The whole refusal a value outside the published class takes, as the boundary
/// validator words a constraint violation: the envelope over one clause naming
/// the member path, echoing the rejected value, and quoting the expression it
/// had to satisfy.
fn pattern_refusal(value: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at 'platformId' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: {PLATFORM_ID_PATTERN}"
    )
}

/// The refusal an in-class id that names no published platform takes: the value
/// it carried, named by its member, in the voice every refusal of this read's own
/// rules speaks.
fn unknown_platform_refusal(value: &str) -> String {
    format!("Invalid platformId: {value}")
}

/// The expression the service states is the published one: the refusal quotes it
/// verbatim, so the two copies cannot drift apart silently.
#[test]
fn the_published_expression_is_the_one_the_service_states() {
    assert_eq!(
        REVOCATION_PLATFORM_ID_PATTERN, PLATFORM_ID_PATTERN,
        "case \"the published expression\": expected {PLATFORM_ID_PATTERN:?}, got {:?}",
        REVOCATION_PLATFORM_ID_PATTERN
    );
}

/// The decision the service takes agrees with the expression it quotes, for
/// EVERY character a value can carry rather than for the handful the tables
/// below send: a one-character value is admitted exactly when that character is
/// one `^[a-zA-Z0-9_-]+$` admits, and the empty value is admitted by neither.
///
/// The expected answer is derived from the class the expression spells
/// (`[a-zA-Z0-9_-]`) rather than from the service's own predicate, so the two
/// cannot agree by construction.
#[test]
fn the_decision_agrees_with_the_expression_for_every_character() {
    let admitted = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    // Every ASCII character, plus characters from outside ASCII that no class of
    // the expression names.
    let candidates = (0u8..128)
        .map(char::from)
        .chain(['é', 'π', 'п', '字', '\u{1F600}']);
    for candidate in candidates {
        let value = candidate.to_string();
        let refusal = platform_id_pattern_refusal("platformId", &value);
        assert_eq!(
            refusal.is_none(),
            admitted(candidate),
            "case {value:?}: expected admitted={}, got refusal {refusal:?}",
            admitted(candidate)
        );
    }
    let empty = platform_id_pattern_refusal("platformId", "");
    assert!(
        empty.is_some(),
        "case \"the empty value\": the expression requires at least one character, got {empty:?}"
    );
}

/// A rejected value is stated in FULL — the caller's own bytes, which is what
/// the clause is built from — up to the one ceiling that keeps an oversized
/// query parameter from becoming an equally large error body, past which it is
/// stated as the prefix that fits plus its whole length.
#[tokio::test]
async fn a_rejected_value_is_stated_whole_up_to_its_bound() {
    let router = emulator();

    // The ceiling this service states for a value a clause carries whole.
    const BOUND: usize = 16 * 1024;

    // (case, the value sent)
    let rows: Vec<(&str, String)> = vec![
        ("a long value well inside the bound", format!("{}.", "a".repeat(1_000))),
        // The last size stated whole: the ceiling is inclusive.
        ("exactly at the bound", format!("{}.", "a".repeat(BOUND - 1))),
        ("one character past the bound", format!("{}.", "a".repeat(BOUND))),
        ("far past the bound", format!("{}.", "a".repeat(BOUND * 2))),
    ];

    for (case, value) in &rows {
        let answer = get_revocations(&router, &request_for(value)).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} {:?}",
            answer.status, answer.body
        );
        let expected = if value.len() <= BOUND {
            pattern_refusal(value)
        } else {
            pattern_refusal(&format!("{}... [{} bytes]", &value[..BOUND], value.len()))
        };
        assert_eq!(
            answer.message(),
            expected,
            "case {case:?}: expected a message of {} bytes, got one of {} bytes",
            expected.len(),
            answer.message().len()
        );
    }
}

/// A `platformId` the published class excludes is refused for that constraint,
/// whatever character puts it outside the class and wherever that character
/// sits — never as a platform that does not exist.
#[tokio::test]
async fn a_platform_id_outside_the_published_class_is_refused_for_the_constraint() {
    let router = emulator();
    let published = published_platform_id();

    // One row per way a value falls outside `^[a-zA-Z0-9_-]+$`: which character
    // is outside the class, where in the value it sits, and how long the value
    // is. The last rows take ids the catalog DOES publish and put one excluded
    // character in them, so the refusal cannot be coming from the catalog.
    let mut values: Vec<(&str, String)> = vec![
        ("a space inside the value", "bad platform".to_string()),
        ("a space and a bang", "bad platform!".to_string()),
        ("a slash", "a/b".to_string()),
        ("a dot", "plat.form".to_string()),
        ("a colon", "platform:1".to_string()),
        ("a plus", "Notation+OCI".to_string()),
        ("a percent", "plat%form".to_string()),
        ("a leading space", " AWSLambda".to_string()),
        ("a trailing bang", "AWSLambda!".to_string()),
        ("the empty value", String::new()),
        ("a single excluded character", "!".to_string()),
        ("a non-ASCII letter", "платформа".to_string()),
        ("two admitted characters either side of a space", "a b".to_string()),
        (
            "a long value with one excluded character",
            format!("{}.", "a".repeat(200)),
        ),
    ];
    for entry in SIGNING_PLATFORM_CATALOG {
        values.push((
            "a published id with a trailing space",
            format!("{} ", entry.platform_id),
        ));
    }
    // Also a published id broken in the MIDDLE, so the value is neither a
    // prefix nor a suffix of one the catalog holds.
    values.push((
        "a published id with an excluded character inside it",
        published.replace('-', " "),
    ));

    for (case, value) in &values {
        let case = format!("{case}: {value:?}");
        let answer = get_revocations(&router, &request_for(value)).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} {:?}",
            answer.status, answer.body
        );
        assert!(
            answer.shape().contains("ValidationException"),
            "case {case:?}: expected a ValidationException, got {:?}",
            answer.body
        );
        assert!(
            !answer.carries_a_code(),
            "case {case:?}: this read's refusals carry message alone, so the body states no \
             code member at all, got {:?}",
            answer.body
        );
        assert_eq!(
            answer.message(),
            pattern_refusal(value),
            "case {case:?}: expected {:?}, got {:?}",
            pattern_refusal(value),
            answer.message()
        );
        assert!(
            !answer.message().starts_with("Invalid platformId"),
            "case {case:?}: expected the constraint refusal, not the catalog's, got {:?}",
            answer.message()
        );
    }
}

/// A `platformId` the class ADMITS that names no published platform keeps the
/// catalog's answer: the id is one this endpoint can serve no platform for, so it
/// is refused for the value it carried rather than for its syntax. The two
/// classes stay separate.
#[tokio::test]
async fn an_in_class_platform_id_naming_nothing_published_is_still_unknown() {
    let router = emulator();

    // One row per in-class shape a value can take: each of the four admitted
    // character kinds on its own, the shortest possible value, a long one, and a
    // near-miss of a published id.
    let published = published_platform_id();
    let values: Vec<(&str, String)> = vec![
        ("letters only", "NotARealPlatform".to_string()),
        ("digits only", "123456".to_string()),
        ("an underscore", "Not_A_Real_Platform".to_string()),
        ("a hyphen", "Not-A-Real-Platform".to_string()),
        ("every admitted kind at once", "No_Such-Platform9".to_string()),
        ("one character", "x".to_string()),
        ("a long in-class value", "a".repeat(200)),
        (
            "a published id with one letter changed",
            format!("Z{}", &published[1..]),
        ),
    ];

    for (case, value) in &values {
        let case = format!("{case}: {value:?}");
        let answer = get_revocations(&router, &request_for(value)).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.message(),
            unknown_platform_refusal(value),
            "case {case:?}: expected {:?}, got {:?}",
            unknown_platform_refusal(value),
            answer.message()
        );
    }
}

/// Every id the catalog publishes is served: the class admits all of them, so
/// the check added at the boundary refuses none of the requests that were being
/// answered before it.
#[tokio::test]
async fn every_published_platform_id_is_served() {
    let router = emulator();

    for entry in SIGNING_PLATFORM_CATALOG {
        let answer = get_revocations(&router, &request_for(entry.platform_id)).await;
        assert_eq!(
            answer.status, 200,
            "case {:?}: expected HTTP 200, got {} {:?}",
            entry.platform_id, answer.status, answer.body
        );
        let reported = answer.body["revokedEntities"].as_array().unwrap_or_else(|| {
            panic!(
                "case {:?}: expected revokedEntities, got {:?}",
                entry.platform_id, answer.body
            )
        });
        assert!(
            reported.is_empty(),
            "case {:?}: nothing named is revoked, got {reported:?}",
            entry.platform_id
        );
    }
}

/// The length the route's published contract declares for either ARN member — `jobArn`
/// and `profileVersionArn` both target `Arn`, `@length(min: 20, max: 2048)`
/// (`smithy_query(query="operation",operation="GetRevocationStatus")`) — written out
/// here so the bytes a client reads are pinned independently of the model. This copy of
/// the model CARRIES it, so the framework's boundary walk refuses it before any handler
/// of the route runs.
const ARN_MIN_LENGTH: usize = 20;

/// The other end of that length (see [`ARN_MIN_LENGTH`]).
const ARN_MAX_LENGTH: usize = 2048;

/// [`request_for`], with the named query parameters carrying the values given instead of
/// the well-formed ones — so a case can miswrite one member beside the `platformId` under
/// test.
fn request_with(platform_id: &str, overrides: &[(&str, String)]) -> Params {
    let mut params = request_for(platform_id);
    for (name, value) in overrides {
        for carried in params.iter_mut() {
            if carried.0 == *name {
                carried.1.clone_from(value);
            }
        }
    }
    params
}

/// The clause a value outside a member's published `@length` earns, as the boundary
/// validator words one: the value as the request carried it, the member's own path and the
/// requirement it failed.
fn arn_length_clause(member: &str, value: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{member}' failed to satisfy constraint: {requirement}")
}

/// The clause the published character class earns, without the envelope around it (see
/// [`pattern_refusal`], which is this clause in the envelope of a refusal stating it alone).
fn platform_class_clause(value: &str) -> String {
    format!(
        "Value '{value}' at 'platformId' failed to satisfy constraint: Member must satisfy \
         regular expression pattern: {PLATFORM_ID_PATTERN}"
    )
}

/// The envelope a refusal states its constraint clauses in.
fn constraint_envelope(clauses: &[String]) -> String {
    match clauses {
        [only] => format!("1 validation error detected: {only}"),
        several => format!(
            "{} validation errors detected: {}",
            several.len(),
            several.join("; ")
        ),
    }
}

/// RULE: every constraint of the route's published contract is judged at the SAME
/// boundary, so one request's violations of them are stated together in ONE envelope, each
/// clause where the model declares its member — the constraints this service's own copy of
/// the model carries and the ones it omits and states for itself alike. So a caller that
/// miswrote a `platformId` beside a value outside its member's published length is told
/// about both, rather than about the length alone and about the class only once it has
/// fixed the length.
///
/// The rows span what the rule generalises over: WHICH member carries the value outside its
/// published length (each ARN member), WHERE that value falls (one character under the
/// floor, on each published bound, one past the ceiling, far past it), HOW MANY members
/// offend at once, and the control rows either side — the carried constraint alone, and the
/// omitted one alone. The clause order the rows assert is the order the model declares the
/// members (`platformId`, then `profileVersionArn`, then `jobArn`), which is where the
/// boundary walk states each of its own.
#[tokio::test]
async fn a_published_class_is_stated_beside_a_published_length_in_one_envelope() {
    let router = emulator();
    let outside_the_class = "Not.A.Platform";

    let too_short = format!("Member must have length greater than or equal to {ARN_MIN_LENGTH}");
    let too_long = format!("Member must have length less than or equal to {ARN_MAX_LENGTH}");

    let job_under_the_floor = "a".repeat(ARN_MIN_LENGTH - 1);
    let profile_under_the_floor = "b".repeat(ARN_MIN_LENGTH - 1);
    let on_the_floor = "c".repeat(ARN_MIN_LENGTH);
    let on_the_ceiling = "d".repeat(ARN_MAX_LENGTH);
    let one_past_the_ceiling = "e".repeat(ARN_MAX_LENGTH + 1);
    let far_past_the_ceiling = "f".repeat(ARN_MAX_LENGTH * 2);

    // (case, the platformId, the overridden query parameters, the whole `message`)
    type Row<'r> = (&'static str, &'r str, Vec<(&'static str, String)>, String);
    let rows: Vec<Row<'_>> = vec![
        (
            "a jobArn one character under the published floor",
            outside_the_class,
            vec![("jobArn", job_under_the_floor.clone())],
            constraint_envelope(&[
                platform_class_clause(outside_the_class),
                arn_length_clause("jobArn", &job_under_the_floor, &too_short),
            ]),
        ),
        (
            "a profileVersionArn one character under the published floor",
            outside_the_class,
            vec![("profileVersionArn", profile_under_the_floor.clone())],
            constraint_envelope(&[
                platform_class_clause(outside_the_class),
                arn_length_clause("profileVersionArn", &profile_under_the_floor, &too_short),
            ]),
        ),
        (
            "both ARN members under the published floor",
            outside_the_class,
            vec![
                ("profileVersionArn", profile_under_the_floor.clone()),
                ("jobArn", job_under_the_floor.clone()),
            ],
            constraint_envelope(&[
                platform_class_clause(outside_the_class),
                arn_length_clause("profileVersionArn", &profile_under_the_floor, &too_short),
                arn_length_clause("jobArn", &job_under_the_floor, &too_short),
            ]),
        ),
        (
            "a jobArn one character past the published ceiling",
            outside_the_class,
            vec![("jobArn", one_past_the_ceiling.clone())],
            constraint_envelope(&[
                platform_class_clause(outside_the_class),
                arn_length_clause("jobArn", &one_past_the_ceiling, &too_long),
            ]),
        ),
        (
            "a jobArn far past the published ceiling",
            outside_the_class,
            vec![("jobArn", far_past_the_ceiling.clone())],
            constraint_envelope(&[
                platform_class_clause(outside_the_class),
                arn_length_clause("jobArn", &far_past_the_ceiling, &too_long),
            ]),
        ),
        (
            "a jobArn exactly on the published floor, which the length admits",
            outside_the_class,
            vec![("jobArn", on_the_floor.clone())],
            constraint_envelope(&[platform_class_clause(outside_the_class)]),
        ),
        (
            "a jobArn exactly on the published ceiling, which the length admits",
            outside_the_class,
            vec![("jobArn", on_the_ceiling.clone())],
            constraint_envelope(&[platform_class_clause(outside_the_class)]),
        ),
        (
            "a jobArn under the published floor beside a platformId the class admits",
            published_platform_id(),
            vec![("jobArn", job_under_the_floor.clone())],
            constraint_envelope(&[arn_length_clause(
                "jobArn",
                &job_under_the_floor,
                &too_short,
            )]),
        ),
    ];

    for (case, platform_id, overrides, expected) in &rows {
        let answer = get_revocations(&router, &request_with(platform_id, overrides)).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} {:?}",
            answer.status, answer.body
        );
        assert!(
            answer.shape().contains("ValidationException"),
            "case {case:?}: expected a ValidationException, got {:?}",
            answer.shape()
        );
        assert_eq!(
            answer.message(),
            expected.as_str(),
            "case {case:?}: expected a message of {} bytes, got one of {} bytes",
            expected.len(),
            answer.message().len()
        );
    }
}

/// The awsQuery wire readings the suites of this crate's test target share: the encoder a
/// form body's values are escaped with, and the reader that pulls one element's text out of
/// an XML answer. ONE copy, here, because a suite that writes its own escaping or its own
/// reading of an element asserts something slightly different from the suite beside it. The
/// crate's test root is a hand-written `tests/all.rs` the merge gate refuses edits to, so the
/// shared readings live in a module of a suite the way the router test target's own
/// `query_wire` does, and the suites that need them import from here.
pub(crate) mod query_wire {
    use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};

    /// RFC 3986's unreserved set (`ALPHA / DIGIT / "-" / "." / "_" / "~"`): every other byte
    /// of a form-body component is escaped, which is what the UTF-8 form encoding an AWS SDK
    /// sends does.
    const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');

    /// Percent-encode one `application/x-www-form-urlencoded` component, through the crate
    /// that owns percent-encoding.
    pub(crate) fn form_encode(value: &str) -> String {
        utf8_percent_encode(value, UNRESERVED).to_string()
    }

    /// The inner text of the first `<name>…</name>` element of an awsQuery answer; panics
    /// quoting the whole answer when it is absent. A reader, not an XML parser, and only for
    /// documents this emulator itself produced: machine-generated element trees with no
    /// comments, no CDATA and no same-name nesting.
    pub(crate) fn element(body: &str, name: &str) -> String {
        let open = format!("<{name}>");
        let close = format!("</{name}>");
        let found = body.find(&open).and_then(|at| {
            let start = at + open.len();
            body[start..]
                .find(&close)
                .map(|end| body[start..start + end].to_string())
        });
        found.unwrap_or_else(|| panic!("no <{name}> element in {body}"))
    }
}

/// A constraint the `/revocations` route publishes on one of its members is refused at the
/// same point by BOTH endpoints that serve the route.
///
/// RULE under test: a constraint the route's published contract declares on an input member
/// is judged by the request's boundary walk, which runs before the operation's handler — so
/// it preempts every rule that handler takes, its value rules and its authorization decision
/// alike, and a request that violates such a constraint beside anything else is refused for
/// the constraint, in the clause the boundary walk words, at either endpoint. The character
/// class of `platformId` is such a constraint: the data plane's copy of the operation
/// carries it as `@pattern`
/// (`smithy_query(query="operation", operation="GetRevocationStatus",
/// model_path="services/service-com-amazonaws-signerdata-signerdataplane/smithy-model/com-amazonaws-signerdata-signerdataplane.json")`
/// reads `"platformId": {… "pattern": "^[a-zA-Z0-9_-]+$"}`), while this service's own copy
/// omits the trait, so this endpoint has to state the published class itself — and it has to
/// state it where the walk would have taken it, or one request is refused for two different
/// members at the two endpoints of the one route.
///
/// `GET /revocations` is served by this control plane, which holds the revocation records,
/// and by Signer's data plane, which holds none of its own; which of them answers a request
/// is resolved from that request's credential scope, and the authorization rows need IAM to
/// hold the document and STS to mint the session the call is signed with — so all four are
/// mounted here, each of them a dependency of this crate (the data plane test-only).
///
/// The rows vary what the rule generalises over: WHICH character puts the `platformId`
/// outside the published class and where in the value it sits, WHICH other member of the
/// same request is miswritten beside it and which rule of the handler that member would
/// have earned (the timestamp rule, the two ARN rules, the certificate-identifier rule, the
/// batch cap), and HOW MANY of them are miswritten at once. The in-class rows are the
/// negative controls: with the published class satisfied the rules below decide, in the
/// order the model declares the members, at either endpoint.
mod published_constraint_precedes_every_rule {
    use std::sync::Arc;
    use std::time::{Duration, SystemTime};

    use aws_smithy_types::date_time::Format;
    use aws_smithy_types::DateTime;
    use serde_json::{json, Value};
    use smithy_server_runtime::MultiServiceRouter;

    /// The region every request here is signed for and every ARN below carries.
    const REGION: &str = "us-west-2";

    /// AWS Signer's signing name, which is also its CONTROL plane's endpoint prefix.
    const SIGNER: &str = "signer";

    /// The endpoint prefix of Signer's DATA plane, which publishes the same `/revocations`
    /// route behind its own endpoint.
    const DATA_SIGNER: &str = "data-signer";

    /// Both endpoints of the one route, so every row below is asked at each of them.
    const ENDPOINTS: [&str; 2] = [SIGNER, DATA_SIGNER];

    /// The long-term key every emulator publishes, which is the account's own credential. No IAM
    /// document bounds it, so a request signed with it reaches the operation's own rules.
    const AMBIENT_KEY: &str = "AKIAIOSFODNN7EXAMPLE";

    /// `iam`'s and `sts`' own awsQuery API versions, the `Version` each setup call carries.
    const IAM_API_VERSION: &str = "2010-05-08";
    const STS_API_VERSION: &str = "2011-06-15";

    /// The role the authorization rows' session is a session of, the name of its inline
    /// document, and the name the session is minted under.
    const ROLE: &str = "signer_reader";
    const ROLE_POLICY_NAME: &str = "inline";
    const SESSION_NAME: &str = "revocation-read-1";

    /// The character class the route publishes for `platformId`, written out HERE rather than
    /// read from a crate: the expression is quoted by the refusal, so it is the requirement, and
    /// a drift in what either endpoint answers has to fail this suite instead of travelling with
    /// it. Source: the `@pattern` the data plane's model declares on `PlatformId` (see this
    /// module's header).
    const PLATFORM_ID_PATTERN: &str = "^[a-zA-Z0-9_-]+$";

    /// A `platformId` INSIDE the published class that the catalog publishes no platform for: the
    /// value the negative-control rows carry, so with the class satisfied the rules below are
    /// what decide.
    const IN_CLASS_UNPUBLISHED_PLATFORM: &str = "Notation_OCI_2";

    /// A `platformId` the catalog does publish, for the row every rule admits.
    const PUBLISHED_PLATFORM: &str = "AWSLambda-SHA384-ECDSA";

    /// The modelled error shape a refusal of a request's own values names, and the one an
    /// unauthorized call names.
    const VALIDATION: &str = "ValidationException";
    const ACCESS_DENIED: &str = "AccessDeniedException";

    use super::query_wire::{element, form_encode};

    /// A `certificateHashes` entry of the documented shape: hexadecimal, and between 128 and 256
    /// characters — two digests end to end, the subject certificate's TBS hash followed by its
    /// parent CA's.
    fn well_formed_hash() -> String {
        "ab".repeat(96)
    }

    /// The four services this suite exercises, mounted on ONE engine exactly as
    /// `core/router/src/lib.rs` mounts them.
    fn build_router() -> MultiServiceRouter {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These cases exercise operation behaviour, not request signing.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_signer_wallabyservice::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(
            service_com_amazonaws_signerdata_signerdataplane::EmulatedService::new(engine),
        );
        router
    }

    /// A SigV4 `Authorization` header whose credential scope names `signing_name` and whose
    /// credential is `access_key_id`: the router resolves which service serves a request from
    /// that scope's service field, and each endpoint reads the caller and the region it answers
    /// for from it. No signature is verified — request authentication is off on this router.
    fn authorization(access_key_id: &str, signing_name: &str) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{signing_name}/\
             aws4_request, SignedHeaders=host, Signature=not-verified"
        )
    }

    /// One answer, as a client reads it: the status, the modelled shape its `__type` names, and
    /// its `message` (both empty for a success).
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct Answer {
        status: u16,
        code: String,
        message: String,
        body: String,
    }

    impl Answer {
        /// What two endpoints of one route owe one request alike: the status, the modelled shape
        /// and the sentence. The raw body is not compared — each endpoint's `__type` names the
        /// shape in ITS OWN model's namespace, which is a fact about which service answered and
        /// not about what the request was refused for.
        fn judgement(&self) -> (u16, &str, &str) {
            (self.status, self.code.as_str(), self.message.as_str())
        }
    }

    /// One `GET` at the endpoint `signing_name` names, signed with `access_key_id`.
    async fn get(
        router: &MultiServiceRouter,
        access_key_id: &str,
        signing_name: &str,
        path: &str,
    ) -> Answer {
        let host = format!("{signing_name}.{REGION}.amazonaws.com");
        let request = http::Request::builder()
            .method("GET")
            .uri(format!("https://{host}{path}"))
            .header("host", &host)
            .header("authorization", authorization(access_key_id, signing_name))
            .body(bytes::Bytes::new())
            .expect("a well-formed restJson1 request");
        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        let answered = response.into_body();
        let parsed: Value = if answered.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&answered).unwrap_or(Value::Null)
        };
        let raw_code = parsed
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        Answer {
            status,
            code: raw_code
                .split('#')
                .next_back()
                .unwrap_or(raw_code)
                .to_string(),
            message: parsed
                .get("message")
                .or_else(|| parsed.get("Message"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            body: parsed.to_string(),
        }
    }

    /// One awsQuery form call to `signing_name`, signed with the account's own credential,
    /// reported as `(status, the XML text the wire carried)`. Used by the setup the
    /// authorization rows need.
    async fn query(router: &MultiServiceRouter, signing_name: &str, body: String) -> (u16, String) {
        let host = format!("{signing_name}.{REGION}.amazonaws.com");
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{host}/"))
            .header("host", &host)
            .header("content-type", "application/x-www-form-urlencoded")
            .header("authorization", authorization(AMBIENT_KEY, signing_name))
            .body(bytes::Bytes::from(body))
            .expect("a well-formed awsQuery request");
        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        (status, String::from_utf8_lossy(response.body()).to_string())
    }

    /// The query string `GetRevocationStatus` binds its five `@required` members to, with the
    /// list member repeated once per entry — the wire form of an `@httpQuery` list. Each value
    /// is percent-encoded the way an SDK sends one, through [`form_encode`]: a value outside the
    /// unreserved set — a space, a `+`, an ARN's `:` and `/`, a character outside ASCII — is
    /// escaped, so each endpoint sees exactly the bytes the case names.
    fn revocation_query(
        signature_timestamp: &str,
        platform_id: &str,
        profile_version_arn: &str,
        job_arn: &str,
        hashes: &[String],
    ) -> String {
        let mut parameters: Vec<(&str, String)> = vec![
            ("signatureTimestamp", signature_timestamp.to_string()),
            ("platformId", platform_id.to_string()),
            ("profileVersionArn", profile_version_arn.to_string()),
            ("jobArn", job_arn.to_string()),
        ];
        for hash in hashes {
            parameters.push(("certificateHashes", hash.clone()));
        }
        let query = parameters
            .iter()
            .map(|(name, value)| format!("{name}={}", form_encode(value)))
            .collect::<Vec<_>>()
            .join("&");
        format!("/revocations?{query}")
    }

    /// An instant the present has long passed, as a `@httpQuery` timestamp renders it: a
    /// signature is made before its revocation is checked.
    fn past_instant() -> String {
        DateTime::from_secs(1_700_000_000)
            .fmt(Format::DateTime)
            .expect("an epoch-based instant renders as date-time")
    }

    /// An instant the service's present time has not reached, which names no signature that can
    /// exist — the value the timestamp rule refuses.
    fn future_instant() -> String {
        let ahead = SystemTime::now() + Duration::from_secs(3_600);
        DateTime::from(ahead)
            .fmt(Format::DateTime)
            .expect("an instant an hour ahead renders as date-time")
    }

    /// A well-formed signing-profile VERSION ARN of this account and region. Shape is all either
    /// endpoint judges, so it names no profile anything created.
    fn profile_version_arn(profile: &str) -> String {
        format!(
            "arn:aws:signer:{REGION}:{}:/signing-profiles/{profile}/aaaaaaaaaa",
            ::engine::emulator_account_id()
        )
    }

    /// A well-formed signing-job ARN of this account and region, in the same resource form.
    fn job_arn(job_id: &str) -> String {
        format!(
            "arn:aws:signer:{REGION}:{}:/signing-jobs/{job_id}",
            ::engine::emulator_account_id()
        )
    }

    /// The whole refusal a `platformId` outside the published class takes, as the boundary walk
    /// words a constraint violation: the envelope over one clause, naming the member path,
    /// echoing the rejected value, and quoting the expression it had to satisfy.
    fn pattern_refusal(value: &str) -> String {
        format!(
            "1 validation error detected: Value '{value}' at 'platformId' failed to satisfy \
             constraint: Member must satisfy regular expression pattern: {PLATFORM_ID_PATTERN}"
        )
    }

    /// What a row's refusal must say: the whole sentence, for the clause this rule is about, or
    /// the text it must carry, for a rule whose own wording other suites pin.
    #[derive(Debug, Clone)]
    enum Refusal {
        Whole(String),
        Carries(String),
    }

    /// One request that miswrites its `platformId`, or does not, beside another member — and the
    /// refusal both endpoints owe it.
    struct Row {
        case: &'static str,
        platform_id: String,
        signature_timestamp: String,
        profile_version_arn: String,
        job_arn: String,
        hashes: Vec<String>,
        refusal: Refusal,
    }

    #[tokio::test]
    async fn a_published_constraint_is_refused_before_every_value_rule_at_either_endpoint() {
        let router = build_router();
        let good_profile = profile_version_arn("release_profile");
        let good_job = job_arn("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee");
        let good_hash = well_formed_hash();
        // Values a rule of the handler refuses: a value of the modelled length (20..2048) that
        // is no ARN at all, an ARN of another service, an entry that is no pair of digests, and
        // a batch past the cap one request may ask about.
        let not_an_arn = "a".repeat(68);
        let another_services_arn = format!(
            "arn:aws:iam::{}:user/not-a-signing-job",
            ::engine::emulator_account_id()
        );
        let bad_hash = "not-a-digest".to_string();
        let oversized_batch: Vec<String> = (0..6)
            .map(|ordinal| format!("{}{ordinal:02}", "cd".repeat(95)))
            .collect();

        let rows: Vec<Row> = vec![
            Row {
                case: "a space in the platform id beside a future timestamp",
                platform_id: "bad id".to_string(),
                signature_timestamp: future_instant(),
                profile_version_arn: good_profile.clone(),
                job_arn: good_job.clone(),
                hashes: vec![good_hash.clone()],
                refusal: Refusal::Whole(pattern_refusal("bad id")),
            },
            Row {
                case: "a dot in the platform id beside a profileVersionArn that is no ARN",
                platform_id: "plat.form".to_string(),
                signature_timestamp: past_instant(),
                profile_version_arn: not_an_arn.clone(),
                job_arn: good_job.clone(),
                hashes: vec![good_hash.clone()],
                refusal: Refusal::Whole(pattern_refusal("plat.form")),
            },
            Row {
                case: "a plus in the platform id beside a jobArn of another service",
                platform_id: "Notation+OCI".to_string(),
                signature_timestamp: past_instant(),
                profile_version_arn: good_profile.clone(),
                job_arn: another_services_arn.clone(),
                hashes: vec![good_hash.clone()],
                refusal: Refusal::Whole(pattern_refusal("Notation+OCI")),
            },
            Row {
                case: "a published platform id with a space in it beside a malformed hash",
                platform_id: "AWSLambda SHA384-ECDSA".to_string(),
                signature_timestamp: past_instant(),
                profile_version_arn: good_profile.clone(),
                job_arn: good_job.clone(),
                hashes: vec![bad_hash.clone()],
                refusal: Refusal::Whole(pattern_refusal("AWSLambda SHA384-ECDSA")),
            },
            Row {
                case: "a slash in the platform id beside a batch past the cap",
                platform_id: "a/b".to_string(),
                signature_timestamp: past_instant(),
                profile_version_arn: good_profile.clone(),
                job_arn: good_job.clone(),
                hashes: oversized_batch.clone(),
                refusal: Refusal::Whole(pattern_refusal("a/b")),
            },
            Row {
                case: "a platform id outside ASCII beside three other miswritten values",
                platform_id: "plätform".to_string(),
                signature_timestamp: future_instant(),
                profile_version_arn: not_an_arn.clone(),
                job_arn: another_services_arn.clone(),
                hashes: vec![bad_hash.clone()],
                refusal: Refusal::Whole(pattern_refusal("plätform")),
            },
            // The negative controls: the published class is satisfied, so the rules below decide
            // in the order the model declares the members — the timestamp first, then the
            // platform catalog, then the two ARNs, then the entries.
            Row {
                case: "an in-class platform id beside a future timestamp",
                platform_id: IN_CLASS_UNPUBLISHED_PLATFORM.to_string(),
                signature_timestamp: future_instant(),
                profile_version_arn: good_profile.clone(),
                job_arn: good_job.clone(),
                hashes: vec![good_hash.clone()],
                refusal: Refusal::Carries("Invalid signatureTimestamp:".to_string()),
            },
            Row {
                case: "an in-class platform id the catalog publishes nothing for",
                platform_id: IN_CLASS_UNPUBLISHED_PLATFORM.to_string(),
                signature_timestamp: past_instant(),
                profile_version_arn: not_an_arn.clone(),
                job_arn: good_job.clone(),
                hashes: vec![bad_hash.clone()],
                refusal: Refusal::Carries(format!(
                    "Invalid platformId: {IN_CLASS_UNPUBLISHED_PLATFORM}"
                )),
            },
            Row {
                case: "a published platform id beside a profileVersionArn that is no ARN",
                platform_id: PUBLISHED_PLATFORM.to_string(),
                signature_timestamp: past_instant(),
                profile_version_arn: not_an_arn.clone(),
                job_arn: good_job.clone(),
                hashes: vec![good_hash.clone()],
                refusal: Refusal::Carries(format!("Invalid profileVersionArn: {not_an_arn}")),
            },
            Row {
                case: "a published platform id beside a malformed certificate hash",
                platform_id: PUBLISHED_PLATFORM.to_string(),
                signature_timestamp: past_instant(),
                profile_version_arn: good_profile.clone(),
                job_arn: good_job.clone(),
                hashes: vec![bad_hash.clone()],
                refusal: Refusal::Carries("Certificate hash not-a-digest".to_string()),
            },
        ];

        for row in &rows {
            let path = revocation_query(
                &row.signature_timestamp,
                &row.platform_id,
                &row.profile_version_arn,
                &row.job_arn,
                &row.hashes,
            );
            let mut answers = Vec::with_capacity(ENDPOINTS.len());
            for endpoint in ENDPOINTS {
                let case = format!("{} at {endpoint}", row.case);
                let answer = get(&router, AMBIENT_KEY, endpoint, &path).await;
                assert_eq!(
                    (answer.status, answer.code.as_str()),
                    (400, VALIDATION),
                    "case {case:?}: expected the modelled 400 {VALIDATION}, got {} {} ({})",
                    answer.status,
                    answer.code,
                    answer.body
                );
                match &row.refusal {
                    Refusal::Whole(expected) => assert_eq!(
                        &answer.message, expected,
                        "case {case:?}: expected the refusal {expected:?}, got {:?}",
                        answer.message
                    ),
                    Refusal::Carries(expected) => assert!(
                        answer.message.contains(expected.as_str()),
                        "case {case:?}: the refusal must carry {expected:?}, got {:?}",
                        answer.message
                    ),
                }
                answers.push(answer);
            }
            assert_eq!(
                answers[0].judgement(),
                answers[1].judgement(),
                "case {:?}: both endpoints of the one route must refuse one request alike, got \
                 {:?} at {SIGNER} and {:?} at {DATA_SIGNER}",
                row.case,
                answers[0],
                answers[1]
            );
        }
    }

    /// A role trust policy admitting this account's own principals to `sts:AssumeRole`.
    fn trust_policy() -> Value {
        json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": { "AWS": format!("arn:aws:iam::{}:root", ::engine::emulator_account_id()) },
                "Action": "sts:AssumeRole",
            }],
        })
    }

    /// A policy allowing every action of this service everywhere, with `action` denied: the
    /// shape of the control a client fences one call off with.
    fn allow_all_but(action: &str) -> Value {
        json!({
            "Version": "2012-10-17",
            "Statement": [
                { "Effect": "Allow", "Action": format!("{SIGNER}:*"), "Resource": "*" },
                { "Effect": "Deny", "Action": action, "Resource": "*" },
            ],
        })
    }

    /// The access key id one session was minted under: the credential a later request signs
    /// with, whose principal the denying document is in force on.
    async fn given_denied_session(router: &MultiServiceRouter, action: &str) -> String {
        let (status, created) = query(
            router,
            "iam",
            format!(
                "Action=CreateRole&Version={IAM_API_VERSION}&RoleName={ROLE}\
                 &AssumeRolePolicyDocument={}",
                form_encode(&trust_policy().to_string())
            ),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup CreateRole({ROLE:?}): expected 200, got {status} {created}"
        );

        let (status, stored) = query(
            router,
            "iam",
            format!(
                "Action=PutRolePolicy&Version={IAM_API_VERSION}&RoleName={ROLE}\
                 &PolicyName={ROLE_POLICY_NAME}&PolicyDocument={}",
                form_encode(&allow_all_but(action).to_string())
            ),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup PutRolePolicy({ROLE:?}): expected 200, got {status} {stored}"
        );

        let role_arn = format!("arn:aws:iam::{}:role/{ROLE}", ::engine::emulator_account_id());
        let (status, assumed) = query(
            router,
            "sts",
            format!(
                "Action=AssumeRole&Version={STS_API_VERSION}&RoleArn={}\
                 &RoleSessionName={SESSION_NAME}",
                form_encode(&role_arn)
            ),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup AssumeRole({ROLE:?}): expected 200, got {status} {assumed}"
        );
        element(&assumed, "AccessKeyId")
    }

    #[tokio::test]
    async fn a_published_constraint_is_refused_before_the_authorization_decision_at_either_endpoint(
    ) {
        let router = build_router();
        let action = format!("{SIGNER}:GetRevocationStatus");
        let denied_key = given_denied_session(&router, &action).await;
        let good_profile = profile_version_arn("release_profile");
        let good_job = job_arn("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee");
        let good_hash = well_formed_hash();

        // (case, the platformId the request carries, the status and shape it is answered with,
        // and the refusal the published constraint owes it where it is violated)
        type DecidedRow = (&'static str, &'static str, u16, &'static str, Option<String>);
        let rows: Vec<DecidedRow> = vec![
            // The control: the published class is satisfied, so the request reaches the
            // handler and the caller's own document decides it.
            (
                "a published platform id under a denying document",
                PUBLISHED_PLATFORM,
                403,
                ACCESS_DENIED,
                None,
            ),
            // The same caller, the same document, one member outside the published class: the
            // boundary walk refuses it before the handler decides anything.
            (
                "a platform id outside the published class under a denying document",
                "bad id",
                400,
                VALIDATION,
                Some(pattern_refusal("bad id")),
            ),
            (
                "a platform id the class excludes for its last character",
                "Notation-OCI-SHA384-ECDSA!",
                400,
                VALIDATION,
                Some(pattern_refusal("Notation-OCI-SHA384-ECDSA!")),
            ),
        ];

        for (case, platform_id, expected_status, expected_code, expected_message) in rows {
            let path = revocation_query(
                &past_instant(),
                platform_id,
                &good_profile,
                &good_job,
                std::slice::from_ref(&good_hash),
            );
            let mut answers = Vec::with_capacity(ENDPOINTS.len());
            for endpoint in ENDPOINTS {
                let at = format!("{case} at {endpoint}");
                let answer = get(&router, &denied_key, endpoint, &path).await;
                assert_eq!(
                    (answer.status, answer.code.as_str()),
                    (expected_status, expected_code),
                    "case {at:?}: expected {expected_status} {expected_code}, got {} {} ({})",
                    answer.status,
                    answer.code,
                    answer.body
                );
                if let Some(expected) = &expected_message {
                    assert_eq!(
                        &answer.message, expected,
                        "case {at:?}: expected the refusal {expected:?}, got {:?}",
                        answer.message
                    );
                }
                answers.push(answer);
            }
            assert_eq!(
                answers[0].judgement(),
                answers[1].judgement(),
                "case {case:?}: both endpoints of the one route must answer one request alike, got \
                 {:?} at {SIGNER} and {:?} at {DATA_SIGNER}",
                answers[0],
                answers[1]
            );
        }
    }

    #[tokio::test]
    async fn a_request_every_published_constraint_and_rule_admits_is_served_at_either_endpoint() {
        let router = build_router();
        let good_hash = well_formed_hash();

        // The rows differ in how many certificate identifiers the request carries beside the two
        // entities it asks about, which is what the list member generalises over.
        let batches: Vec<Vec<String>> = vec![
            vec![good_hash.clone()],
            vec![good_hash.clone(), "ef".repeat(64)],
            vec![good_hash.clone(), "ef".repeat(64), "12".repeat(128)],
        ];

        for (ordinal, hashes) in batches.iter().enumerate() {
            let path = revocation_query(
                &past_instant(),
                PUBLISHED_PLATFORM,
                &profile_version_arn("release_profile"),
                &job_arn("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"),
                hashes,
            );
            for endpoint in ENDPOINTS {
                let case = format!("{} certificate hashes at {endpoint}", hashes.len());
                let answer = get(&router, AMBIENT_KEY, endpoint, &path).await;
                assert_eq!(
                    (answer.status, answer.code.as_str()),
                    (200, ""),
                    "case {case:?} (row {ordinal}): a request every rule admits must be served, got \
                     {} {} ({})",
                    answer.status,
                    answer.code,
                    answer.body
                );
                // Nothing the request names is revoked, and the member reports that as an empty
                // list rather than as an absent member.
                assert_eq!(
                    answer.body, "{\"revokedEntities\":[]}",
                    "case {case:?} (row {ordinal}): expected an empty revokedEntities, got {}",
                    answer.body
                );
            }
        }
    }
}
