// SPDX-License-Identifier: CC0-1.0

//! Not a suite of its own: the wire harness every suite in this crate shares, reached
//! as `crate::support`.
//!
//! Every call goes through the real `MultiServiceRouter` the emulator boots, signed for
//! the `securityagent` signing name: as the `restJson1` `POST /<OperationName>` with a
//! JSON body most of this service's operations are bound to, or — through
//! [`call_route`] — as the method and URI the model binds an operation that is not
//! (sources: this crate's `OPERATIONS.md` "Wire protocol" section and the per-operation
//! `Route` lines). So nothing driven through here can pass against a handler that
//! answers a canned body: a value must come back out of the shared store through a read
//! before a case counts.

use std::sync::Arc;

use serde_json::Value;
use service_com_amazonaws_securityagent_securityagent::state::MAX_THREAT_MODEL_TITLE_LENGTH;
use service_com_amazonaws_securityagent_securityagent::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// One answer from the emulator.
pub struct Answer {
    pub status: u16,
    /// The wire error code: restJson1 carries it in the `x-amzn-errortype` header and
    /// in the body's `__type` discriminator. Empty on a success.
    pub error_code: String,
    pub body: Value,
}

/// A router carrying only this service, over ONE shared engine — the same
/// `EmulatedService::new(engine)` seam `core/router` mounts.
pub fn emulator() -> MultiServiceRouter {
    emulator_on(Arc::new(engine::InMemoryEngine::new()))
}

/// [`emulator`] over an engine the CALLER holds, for a suite that has to reach the
/// shared store itself — the state a listing reads when the operations that write it
/// are still scaffolds.
pub fn emulator_on(engine: Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    // Signatures are the emulator front door's concern, not this service's; these
    // cases drive unsigned requests whose credential scope still names the service.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// `POST /<operation>` with `body` as the JSON payload, signed for `region`.
///
/// The `Authorization` credential scope names `securityagent`, the signing name
/// `resolve_route_key` reads to pick this service, and the region inside it is what
/// the service reads when it derives a region-bearing value.
pub async fn call_in(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> Answer {
    request_in(router, region, "POST", &format!("/{operation}"), Some(body)).await
}

/// The same, for an operation this service's model binds to a method and a URI of its
/// own rather than to `POST /<OperationName>`: the tagging operations are
/// `GET|POST|DELETE /tags/{resourceArn}` (source: this crate's `OPERATIONS.md` "Route"
/// lines), so a case that drives one sends the request its model routes.
///
/// `target` is the path, with any query string, as the client sends it — every segment
/// already encoded ([`encoded_uri_component`]).
pub async fn call_route(
    router: &MultiServiceRouter,
    method: &str,
    target: &str,
    body: Option<&Value>,
) -> Answer {
    request_in(router, "us-east-1", method, target, body).await
}

/// `value` as ONE encoded URI component: every byte outside the RFC 3986 unreserved set
/// (`A-Z a-z 0-9 - . _ ~`) percent-encoded, which is how an AWS SDK renders a non-greedy
/// `@httpLabel` or an `@httpQuery` value — so the `:` and `/` of an ARN travel inside a
/// single path segment instead of splitting it.
pub fn encoded_uri_component(value: &str) -> String {
    percent_encoding::utf8_percent_encode(value, COMPONENT).to_string()
}

/// Everything but RFC 3986's unreserved characters, which is what an SDK leaves literal in
/// one URI component.
const COMPONENT: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// One signed request to `target`, the one path every call above goes through.
async fn request_in(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    target: &str,
    body: Option<&Value>,
) -> Answer {
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://securityagent.{region}.amazonaws.com{target}"
        ))
        .header("host", format!("securityagent.{region}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/{region}/securityagent/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        )
        .body(bytes::Bytes::from(match body {
            Some(body) => serde_json::to_vec(body).expect("the request body serializes"),
            None => Vec::new(),
        }))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let header_code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let raw = response.into_body();
    let body = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or_else(|e| {
            panic!(
                "{method} {target} answered a body that is not JSON ({e}): {}",
                String::from_utf8_lossy(&raw)
            )
        })
    };
    let error_code = if header_code.is_empty() {
        body.get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    } else {
        header_code
    };
    // Both renderings may carry a namespace or a URI prefix; a client matches on the
    // shape name.
    let error_code = error_code
        .rsplit(['#', '/', ':'])
        .next()
        .unwrap_or_default()
        .to_string();
    Answer {
        status,
        error_code,
        body,
    }
}

/// `call_in`, in the region every case that is not about the region uses.
pub async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> Answer {
    call_in(router, "us-east-1", operation, body).await
}

/// `call`, requiring HTTP 200 and naming the case when it is not.
pub async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value, case: &str) -> Value {
    let answer = call(router, operation, body).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected {operation} to answer 200, got {} ({}) with {}",
        answer.status, answer.error_code, answer.body
    );
    answer.body
}

/// A string member of a payload, or `None` when it is absent.
pub fn member(payload: &Value, name: &str) -> Option<String> {
    payload.get(name).and_then(Value::as_str).map(str::to_string)
}

/// A member of a payload that must be present AND a JSON array.
///
/// Shared because every batch operation of this service answers lists a case has to read —
/// the records a read resolved, the ids it did not, the ids a delete removed and the ones it
/// could not — so the one reader states what a missing or mistyped list looks like once.
pub fn array(payload: &Value, name: &str, case: &str) -> Vec<Value> {
    payload
        .get(name)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {name} member, got {payload}"))
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected {name} to be an array, got {payload}"))
        .clone()
}

/// An [`array`] whose every entry must be a string, as those strings.
pub fn strings(payload: &Value, name: &str, case: &str) -> Vec<String> {
    array(payload, name, case)
        .iter()
        .map(|entry| {
            entry
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a {name} entry is not a string: {entry}"))
                .to_string()
        })
        .collect()
}

/// A document list a request SUPPLIED, as a response of this service reports it back: every
/// member the request carried, plus the `location` of the object an entry's `s3Location`
/// names — the `{bucket, key}` of that `s3://<bucket>/<key>` URI.
///
/// Stated here once because every suite that compares a document list it supplied against the
/// list a response reports expects that one resolution, and spelled out from the URI rather
/// than read off the service's own reader, so the expectation is the suite's and not the
/// implementation's. It states the URI's SHAPE only: the service additionally reports no
/// location for a URI whose authority is no name Amazon S3 holds a bucket under, so a case
/// about such a URI states its expectation itself rather than through this helper.
pub fn documents_with_locations(documents: &Value) -> Value {
    let entries = documents
        .as_array()
        .unwrap_or_else(|| panic!("expected a document list, got {documents}"));
    Value::Array(
        entries
            .iter()
            .map(|entry| {
                let mut resolved = entry.clone();
                let Some((bucket, key)) = entry
                    .get("s3Location")
                    .and_then(Value::as_str)
                    .and_then(|uri| uri.strip_prefix("s3://"))
                    .and_then(|address| address.split_once('/'))
                    .filter(|(bucket, key)| !bucket.is_empty() && !key.is_empty())
                else {
                    return resolved;
                };
                if let Some(object) = resolved.as_object_mut() {
                    object.insert(
                        "location".to_string(),
                        serde_json::json!({"bucket": bucket, "key": key}),
                    );
                }
                resolved
            })
            .collect(),
    )
}

/// The `purpose` every SCOPED document a response of this service reports carries when the
/// request that supplied it named none: the service's own fixed default, spelled out here so
/// the expectation is the suite's rather than the implementation's.
pub const SCOPE_DOCUMENT_PURPOSE_DEFAULT: &str = "TEMP_DEFAULT_VALUE";

/// A `scopeDocs` list a request SUPPLIED, as a response of this service reports it back:
/// [`documents_with_locations`], plus the `purpose` the service fills in on an entry the
/// request gave none for ([`SCOPE_DOCUMENT_PURPOSE_DEFAULT`]).
pub fn scope_documents_as_reported(documents: &Value) -> Value {
    let mut reported = documents_with_locations(documents);
    for entry in reported
        .as_array_mut()
        .expect("documents_with_locations answers an array")
    {
        let object = entry
            .as_object_mut()
            .expect("expected a document list of objects");
        let stated = object
            .get("purpose")
            .and_then(Value::as_str)
            .is_some_and(|purpose| !purpose.is_empty());
        if !stated {
            object.insert(
                "purpose".to_string(),
                serde_json::json!(SCOPE_DOCUMENT_PURPOSE_DEFAULT),
            );
        }
    }
    reported
}

/// The nine lists every `assets` a threat-model response carries reports: the seven the
/// `Assets` shape declares plus the two the recorded wire carries beside them,
/// `excludePaths` and `allowedDomains`.
pub const REPORTED_ASSET_LISTS: [&str; 9] = [
    "endpoints",
    "actors",
    "documents",
    "sourceCode",
    "integratedRepositories",
    "trustedCaCertificates",
    "clientCertificates",
    "excludePaths",
    "allowedDomains",
];

/// An asset bag a request SUPPLIED, as a threat-model response reports it back: every one of
/// [`REPORTED_ASSET_LISTS`] present — the list the request named, or an empty one when it
/// named none — with each `documents` entry resolved to where it lives
/// ([`documents_with_locations`]).
///
/// Stated here once because every suite that compares an asset bag it supplied against the
/// bag a threat-model response reports expects that one projection, and spelled out rather
/// than read off the service's own projection, so the expectation is the suite's and not the
/// implementation's.
pub fn assets_as_reported(supplied: Option<&Value>) -> Value {
    let mut reported = serde_json::Map::new();
    for name in REPORTED_ASSET_LISTS {
        // `excludePaths` and `allowedDomains` are not members of the `Assets` INPUT shape, so
        // nothing a request supplies under either reaches the store: a response reports them
        // as the empty arrays the recorded wire carries, whatever a case sent.
        let supplied_list = match name {
            "excludePaths" | "allowedDomains" => None,
            _ => supplied.and_then(|assets| assets.get(name)),
        };
        let list = supplied_list
            .cloned()
            .unwrap_or_else(|| serde_json::json!([]));
        let list = if name == "documents" {
            documents_with_locations(&list)
        } else {
            list
        };
        reported.insert(name.to_string(), list);
    }
    Value::Object(reported)
}

/// The `(id, reason)` pairs the `failed` list of a batch operation reports, in order, reading
/// each entry's id from the member `id_member` the operation's failure shape names.
pub fn failures(payload: &Value, id_member: &str, case: &str) -> Vec<(String, String)> {
    array(payload, "failed", case)
        .iter()
        .map(|entry| {
            let id = member(entry, id_member).unwrap_or_else(|| {
                panic!("case {case:?}: a failed entry carries no {id_member}: {entry}")
            });
            let reason = member(entry, "reason").unwrap_or_else(|| {
                panic!("case {case:?}: a failed entry carries no reason: {entry}")
            });
            (id, reason)
        })
        .collect()
}

/// The ids the records of the list `list` carry under `id_member`, in the order the payload
/// reports them: what a batch read RESOLVED, read off the records themselves rather than off
/// anything the request sent.
pub fn resolved_ids(payload: &Value, list: &str, id_member: &str, case: &str) -> Vec<String> {
    array(payload, list, case)
        .iter()
        .map(|record| {
            member(record, id_member).unwrap_or_else(|| {
                panic!("case {case:?}: a {list} entry carries no {id_member}: {record}")
            })
        })
        .collect()
}

/// `label` as a threat model `title` the service accepts, for a fixture titled after the
/// case that creates it.
///
/// A threat model's title must open with a letter or a digit, may carry only letters,
/// digits, hyphens, underscores and forward slashes, and is at most
/// [`MAX_THREAT_MODEL_TITLE_LENGTH`] characters long
/// (`service_..::state::threat_model_title_violation`), so a case label — which reads as a
/// sentence — is rendered into that set: every other character becomes a hyphen and the
/// result is cut to the ceiling. Shared because several suites title their fixtures after
/// the case they drive, and `tests/all/threat_model_title_rule.rs` owns the rule itself.
pub fn threat_model_title(label: &str) -> String {
    let mut title: String = label
        .chars()
        .map(|character| match character {
            accepted if accepted.is_ascii_alphanumeric() => accepted,
            accepted @ ('-' | '_' | '/') => accepted,
            _ => '-',
        })
        .collect();
    title.truncate(MAX_THREAT_MODEL_TITLE_LENGTH);
    let title = title.trim_matches('-').to_string();
    assert!(
        title
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_alphanumeric()),
        "case {label:?}: expected a label that renders into a title opening with a letter or \
         a number, got {title:?}"
    );
    title
}

/// How many characters a hyphenated uuid carries, and where its hyphens fall: the
/// `8-4-4-4-12` groups. Shared because more than one suite asserts on the uuid BODY an
/// identifier of this service carries behind its resource class's prefix.
pub const UUID_LEN: usize = 36;
/// See [`UUID_LEN`].
pub const UUID_HYPHENS: [usize; 4] = [8, 13, 18, 23];

/// `value` is the hyphenated lowercase uuid a minted identifier's body is: the
/// [`UUID_LEN`] characters of the `8-4-4-4-12` groups, hex and nothing else, so the body
/// can carry no text from the request that asked for it.
pub fn assert_uuid_body(value: &str, case: &str, member: &str) {
    assert_eq!(
        value.len(),
        UUID_LEN,
        "case {case:?}: expected a {UUID_LEN}-character uuid body on {member}, got \
         {value:?}"
    );
    for (index, byte) in value.bytes().enumerate() {
        if UUID_HYPHENS.contains(&index) {
            assert_eq!(
                byte, b'-',
                "case {case:?}: expected a hyphen at {index} of the {member} uuid body, \
                 got {value:?}"
            );
        } else {
            assert!(
                byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase(),
                "case {case:?}: expected lowercase hex at {index} of the {member} uuid \
                 body, got {value:?}"
            );
        }
    }
}
