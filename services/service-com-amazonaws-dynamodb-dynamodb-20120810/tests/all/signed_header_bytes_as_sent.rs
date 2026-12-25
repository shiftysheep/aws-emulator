// SPDX-License-Identifier: CC0-1.0

//! What a SigV4 signature covers on this endpoint: the WHITE SPACE in a signed header's value
//! as the canonical request folds it.
//!
//! The canonical request a signature is taken over names each header the request's
//! `SignedHeaders` element lists and states the value that header carried, "trimmed of excess
//! white space before and after, with sequential spaces converted into a single space" (AWS
//! General Reference, *Create a canonical request*). The white space that sentence is about is
//! every whitespace byte a field value may carry — the SPACE and the horizontal tab — so the
//! rule under test is:
//!
//! > A correctly signed request is served whatever WHITE SPACE its signed header values carry:
//! > the value is trimmed and every interior run of white space, a tab among them, folds into
//! > ONE space before the signature is taken, so a client whose HTTP stack emits such a value
//! > is admitted and the operation it named answers normally.
//!
//! The boundary is pinned beside it, because the rule is about WHICH string the signature is
//! taken over and not about waving a caller through: a signature value its signer never
//! computed, and a credential this emulator never issued, are each still refused in this
//! service's own envelope.
//!
//! Every row drives a real `awsJson1_0` request through a router with request authentication ON
//! — the configuration the emulator serves traffic in — carrying a signature computed here from
//! the published key pair, so what is pinned is the wire behaviour a client signing such a
//! request sees.
//!
//! Why it matters: a client whose HTTP stack puts a tab in any header value it signs (a note, a
//! trace token, a user agent folded across lines) signs exactly such a request. An endpoint that
//! recomputes the signature over any other reading of that value refuses a caller entitled to
//! the call — and because the refusal is a 4xx the client treats it as its own bug rather than
//! retrying.

use std::time::SystemTime;

use serde_json::{json, Value};
use service_common::authentication_refusal::{
    SIGNATURE_MISMATCH_MESSAGE, UNRESOLVED_CREDENTIAL_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{error_type, message, signed_at, REGION};

/// The signing name this endpoint verifies a signature for, and the host a DynamoDB call in
/// [`REGION`] is addressed to — which the signature covers.
const SIGNING_NAME: &str = "dynamodb";
const SERVICE_HOST: &str = "dynamodb.us-east-1.amazonaws.com";

/// The one algorithm an AWS4 signature names, and the media type this protocol is served under.
const SIGV4_ALGORITHM: &str = "AWS4-HMAC-SHA256";
const PROTOCOL_MEDIA_TYPE: &str = "application/x-amz-json-1.0";

/// The classes this endpoint refuses a signature that does not verify and a key id it never
/// issued with, and the statuses each carries
/// (`tests/all/authentication_refusal_wording.rs` owns that half of the rule).
const SIGNATURE_MISMATCH_CODE: &str = "com.amazon.coral.service#InvalidSignatureException";
const UNRESOLVED_CREDENTIAL_CODE: &str = "UnrecognizedClientException";
const SIGNATURE_FAILURE_STATUS: u16 = 400;
const IDENTITY_FAILURE_STATUS: u16 = 403;

/// An access key id of the issued long-term form that this emulator never minted.
const NEVER_ISSUED_KEY_ID: &str = "AKIAIOSFODNN7EXAMPLE";

/// The table every row below calls on, created by the setup call.
const TABLE: &str = "SignedHeaderBytesAsSent";

/// What `DescribeTimeToLive` reports for a table on which TTL was never enabled: the status
/// alone, with no `AttributeName` beside it
/// (`smithy_query(query="shape",shape="TimeToLiveDescription")`).
const TTL_NEVER_ENABLED: &str = "DISABLED";

/// The credential a request presents.
#[derive(Clone, Debug)]
struct Credential {
    access_key_id: String,
    secret_access_key: String,
}

/// A router with just this service mounted on a fresh shared engine and request authentication
/// ON, beside the key pair this process published for the run.
fn authenticating_emulator() -> (MultiServiceRouter, Credential) {
    let engine: std::sync::Arc<engine::InMemoryEngine> =
        std::sync::Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(true);
    let account = match router.vended_credentials().into_iter().next() {
        Some(emulator_server::VendedCredentials::AwsAccessKey {
            access_key_id,
            secret_access_key,
        }) => Credential {
            access_key_id,
            secret_access_key,
        },
        other => panic!("with verification on the emulator must vend a key pair, got {other:?}"),
    };
    router.register_service(
        service_com_amazonaws_dynamodb_dynamodb_20120810::EmulatedService::new(engine),
    );
    (router, account)
}

/// `value` trimmed, with every interior run of the white space a field value may carry folded
/// into ONE space — the canonical form of a signed header's value, written out here rather than
/// read from the code under test.
fn folded(value: &[u8]) -> Vec<u8> {
    let start = value
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
        .unwrap_or(value.len());
    let end = value
        .iter()
        .rposition(|byte| !byte.is_ascii_whitespace())
        .map_or(start, |last| last + 1);
    let mut folded: Vec<u8> = Vec::with_capacity(end - start);
    for byte in value[start..end].iter().copied() {
        match byte.is_ascii_whitespace() {
            true if folded.last() == Some(&b' ') => continue,
            true => folded.push(b' '),
            false => folded.push(byte),
        }
    }
    folded
}

/// The hex SHA-256 of `bytes`, which is how SigV4 writes every digest it carries.
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(bytes))
}

/// One request this suite signs and sends.
struct Signed<'a> {
    /// The operation named in `X-Amz-Target`, and the body it carries.
    operation: &'a str,
    body: Vec<u8>,
    /// The headers the signature covers beside `host`, the signing instant and the target, each
    /// with the bytes the request puts on the wire.
    signs: &'a [(&'a str, Vec<u8>)],
    /// The credential the signature is made with.
    credential: Credential,
    /// Whether the signature VALUE the request presents is one its signer never computed.
    forged: bool,
}

/// Sign `signed` and send it to `router`, answering the status and the parsed document.
async fn send(router: &MultiServiceRouter, signed: &Signed<'_>) -> (u16, Value) {
    let (stamp, date) = signed_at();
    let scope = format!(
        "{}/{date}/{REGION}/{SIGNING_NAME}/aws4_request",
        signed.credential.access_key_id
    );
    let target = format!("DynamoDB_20120810.{}", signed.operation);

    // The headers the signature covers, each with the bytes the request sends.
    let mut covered: Vec<(String, Vec<u8>)> = vec![
        ("host".to_string(), SERVICE_HOST.as_bytes().to_vec()),
        ("x-amz-date".to_string(), stamp.clone().into_bytes()),
        ("x-amz-target".to_string(), target.clone().into_bytes()),
    ];
    covered.extend(
        signed
            .signs
            .iter()
            .map(|(name, value)| (name.to_ascii_lowercase(), value.clone())),
    );
    let mut names: Vec<String> = covered.iter().map(|(name, _)| name.clone()).collect();
    names.sort();
    let signed_headers = names.join(";");

    // The canonical request, with each covered value in the ONE form SigV4 states it. Built as
    // bytes, because a header field value is a byte string.
    let mut lines: Vec<Vec<u8>> = covered
        .iter()
        .map(|(name, value)| {
            let mut line = name.clone().into_bytes();
            line.push(b':');
            line.extend_from_slice(&folded(value));
            line.push(b'\n');
            line
        })
        .collect();
    lines.sort();
    let mut canonical_request: Vec<u8> = b"POST\n/\n\n".to_vec();
    for line in &lines {
        canonical_request.extend_from_slice(line);
    }
    canonical_request.push(b'\n');
    canonical_request.extend_from_slice(signed_headers.as_bytes());
    canonical_request.push(b'\n');
    canonical_request.extend_from_slice(sha256_hex(&signed.body).as_bytes());

    // The string to sign: the algorithm, the signing instant, the credential scope with its key
    // id dropped, and the hash of the canonical request.
    let scoped: Vec<&str> = scope.split('/').skip(1).collect();
    let string_to_sign = format!(
        "{SIGV4_ALGORITHM}\n{stamp}\n{}\n{}",
        scoped.join("/"),
        sha256_hex(&canonical_request)
    );
    let key = aws_sigv4::sign::v4::generate_signing_key(
        &signed.credential.secret_access_key,
        SystemTime::now(),
        REGION,
        SIGNING_NAME,
    );
    let computed = aws_sigv4::sign::v4::calculate_signature(key, string_to_sign.as_bytes());
    let signature = match signed.forged {
        false => computed,
        // A value of the right shape its signer never computed: one hex digit changed.
        true => {
            let mut digits: Vec<char> = computed.chars().collect();
            let middle = digits.len() / 2;
            digits[middle] = if digits[middle] == '0' { '1' } else { '0' };
            digits.into_iter().collect()
        }
    };

    let mut builder = http::Request::builder()
        .method("POST")
        .uri(format!("https://{SERVICE_HOST}/"))
        .header("content-type", PROTOCOL_MEDIA_TYPE)
        .header(
            "authorization",
            format!(
                "{SIGV4_ALGORITHM} Credential={scope}, SignedHeaders={signed_headers}, \
                 Signature={signature}"
            ),
        );
    for (name, value) in &covered {
        builder = builder.header(
            name.as_str(),
            http::HeaderValue::from_bytes(value).expect("the row must state a header value"),
        );
    }
    let request = builder
        .body(bytes::Bytes::from(signed.body.clone()))
        .expect("a well-formed awsJson request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// What one row owes.
#[derive(Clone, Debug)]
enum Owed {
    /// Served 200, reporting this top-level member of the answer.
    Served(&'static str),
    /// Refused with this status, this `__type` and this sentence.
    Refused(u16, &'static str, &'static str),
}

/// One row: the case, the operation addressed, the body it sends, the headers it signs, which
/// credential it signs with, whether its signature value is its signer's, and what it owes.
struct Row {
    case: &'static str,
    operation: &'static str,
    body: Value,
    signs: Vec<(&'static str, Vec<u8>)>,
    never_issued: bool,
    forged: bool,
    owed: Owed,
}

/// The `PutItem` body a mutation row sends, and the `GetItem` body that reads it back.
fn item_key(id: &str) -> Value {
    json!({"pk": {"S": id}})
}

/// RULE: a correctly signed request is served whatever white space its signed header values
/// carry — each value is trimmed and every interior run of white space, a tab among them, folds
/// into one space before the signature is taken — while a forged signature and a credential this
/// emulator never issued are refused.
///
/// The rows differ along what the rule generalises over: WHICH white space the signed value
/// carries (none at all, an interior tab, a tab among single spaces, a run of spaces, leading and
/// trailing white space, a value that is nothing but white space), HOW MANY such headers travel
/// at once, and the OPERATION addressed — the TTL read the recorded wire is about, a table
/// description, an account-wide read that names nothing, and a MUTATION — so what is answered
/// follows from the signature rather than from the call.
#[tokio::test]
async fn a_signed_request_is_verified_against_the_white_space_its_headers_sent() {
    let (router, account) = authenticating_emulator();

    // Setup: the table every row calls on, created over the same signed wire.
    let (status, created) = send(
        &router,
        &Signed {
            operation: "CreateTable",
            body: serde_json::to_vec(&json!({
                "TableName": TABLE,
                "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
                "BillingMode": "PAY_PER_REQUEST",
            }))
            .expect("the setup body serializes"),
            signs: &[],
            credential: account.clone(),
            forged: false,
        },
    )
    .await;
    assert_eq!(
        status, 200,
        "case setup: CreateTable must be served, got {status} with {created}"
    );
    // ...and polled, over the same signed wire, until it serves the rows below: a table is
    // reported `CREATING` until the clock makes it `ACTIVE`, and a write to one that is
    // still being created is refused for the table rather than for its signature.
    let started = std::time::Instant::now();
    loop {
        let (status, described) = send(
            &router,
            &Signed {
                operation: "DescribeTable",
                body: serde_json::to_vec(&json!({"TableName": TABLE}))
                    .expect("the setup body serializes"),
                signs: &[],
                credential: account.clone(),
                forged: false,
            },
        )
        .await;
        if status == 200 && described["Table"]["TableStatus"] == json!("ACTIVE") {
            break;
        }
        assert!(
            started.elapsed() < crate::emulator::ACTIVE_DEADLINE,
            "case setup: the table never became ACTIVE, last {status} with {described}"
        );
        tokio::time::sleep(crate::emulator::POLL_INTERVAL).await;
    }

    let rows = vec![
        Row {
            case: "a signed header of plain text, which no fold changes",
            operation: "DescribeTimeToLive",
            body: json!({"TableName": TABLE}),
            signs: vec![("x-sim-note", b"plain-ascii".to_vec())],
            never_issued: false,
            forged: false,
            owed: Owed::Served("TimeToLiveDescription"),
        },
        Row {
            case: "an interior tab, which the fold does change",
            operation: "DescribeTimeToLive",
            body: json!({"TableName": TABLE}),
            signs: vec![("x-sim-note", b"left\tright".to_vec())],
            never_issued: false,
            forged: false,
            owed: Owed::Served("TimeToLiveDescription"),
        },
        Row {
            case: "a tab among single spaces",
            operation: "DescribeTimeToLive",
            body: json!({"TableName": TABLE}),
            signs: vec![("x-sim-note", b"one \t two three".to_vec())],
            never_issued: false,
            forged: false,
            owed: Owed::Served("TimeToLiveDescription"),
        },
        Row {
            case: "a run of spaces with leading and trailing white space",
            operation: "DescribeTimeToLive",
            body: json!({"TableName": TABLE}),
            signs: vec![("x-sim-note", b" \tleft   right\t ".to_vec())],
            never_issued: false,
            forged: false,
            owed: Owed::Served("TimeToLiveDescription"),
        },
        Row {
            case: "a value that is nothing but white space, which trims to nothing",
            operation: "DescribeTimeToLive",
            body: json!({"TableName": TABLE}),
            signs: vec![("x-sim-note", b" \t ".to_vec())],
            never_issued: false,
            forged: false,
            owed: Owed::Served("TimeToLiveDescription"),
        },
        Row {
            case: "three such headers at once, beside one of plain text",
            operation: "DescribeTimeToLive",
            body: json!({"TableName": TABLE}),
            signs: vec![
                ("x-sim-note", b"left\tright".to_vec()),
                ("x-sim-trace", b"a  b\tc".to_vec()),
                ("x-sim-text", b"plain-ascii".to_vec()),
            ],
            never_issued: false,
            forged: false,
            owed: Owed::Served("TimeToLiveDescription"),
        },
        Row {
            // Another read of the same table: the rule is the ENDPOINT's, not one call's.
            case: "such a value on a table description",
            operation: "DescribeTable",
            body: json!({"TableName": TABLE}),
            signs: vec![("x-sim-note", b"left\tright".to_vec())],
            never_issued: false,
            forged: false,
            owed: Owed::Served("Table"),
        },
        Row {
            // An account-wide read that names no table.
            case: "such a value on a read that names nothing",
            operation: "ListTables",
            body: json!({}),
            signs: vec![("x-sim-note", b"left\tright".to_vec())],
            never_issued: false,
            forged: false,
            owed: Owed::Served("TableNames"),
        },
        Row {
            // And a MUTATION, read back below.
            case: "such a value on a write, whose signature also covers its body",
            operation: "PutItem",
            body: json!({"TableName": TABLE, "Item": item_key("tabbed")}),
            signs: vec![("x-sim-note", b"left\tright".to_vec())],
            never_issued: false,
            forged: false,
            owed: Owed::Served("Attributes"),
        },
        Row {
            case: "a signature value its signer never computed",
            operation: "DescribeTimeToLive",
            body: json!({"TableName": TABLE}),
            signs: vec![("x-sim-note", b"left\tright".to_vec())],
            never_issued: false,
            forged: true,
            owed: Owed::Refused(
                SIGNATURE_FAILURE_STATUS,
                SIGNATURE_MISMATCH_CODE,
                SIGNATURE_MISMATCH_MESSAGE,
            ),
        },
        Row {
            case: "a credential this emulator never issued",
            operation: "DescribeTimeToLive",
            body: json!({"TableName": TABLE}),
            signs: vec![("x-sim-note", b"left\tright".to_vec())],
            never_issued: true,
            forged: false,
            owed: Owed::Refused(
                IDENTITY_FAILURE_STATUS,
                UNRESOLVED_CREDENTIAL_CODE,
                UNRESOLVED_CREDENTIAL_MESSAGE,
            ),
        },
    ];

    for row in rows {
        let credential = match row.never_issued {
            true => Credential {
                access_key_id: NEVER_ISSUED_KEY_ID.to_string(),
                secret_access_key: account.secret_access_key.clone(),
            },
            false => account.clone(),
        };
        let (status, answer) = send(
            &router,
            &Signed {
                operation: row.operation,
                body: serde_json::to_vec(&row.body).expect("the row's body serializes"),
                signs: &row.signs,
                credential,
                forged: row.forged,
            },
        )
        .await;
        let case = row.case;
        match row.owed {
            Owed::Served(member) => {
                assert_eq!(
                    status, 200,
                    "case {case:?} on {}: expected the request served, got {status} with {answer}",
                    row.operation
                );
                // A write reports nothing when it was asked for nothing, so its answer is read
                // back below instead of through a member of this document.
                if member != "Attributes" {
                    assert!(
                        answer.get(member).is_some(),
                        "case {case:?} on {}: expected the answer to report {member}, got {answer}",
                        row.operation
                    );
                }
                // The TTL read's whole document, which is what the rule's own call answers: the
                // status of a table TTL was never enabled on, and nothing beside it.
                if row.operation == "DescribeTimeToLive" {
                    assert_eq!(
                        answer.get("TimeToLiveDescription"),
                        Some(&json!({"TimeToLiveStatus": TTL_NEVER_ENABLED})),
                        "case {case:?}: expected the TTL status of a table it was never enabled \
                         on and nothing beside it, got {answer}"
                    );
                }
            }
            Owed::Refused(expected_status, expected_code, expected_message) => {
                assert_eq!(
                    (status, error_type(&answer), message(&answer)),
                    (
                        expected_status,
                        expected_code.to_string(),
                        expected_message.to_string()
                    ),
                    "case {case:?} on {}: expected {expected_status} {expected_code}, got {status} \
                     with {answer}",
                    row.operation
                );
            }
        }
    }

    // The admitted MUTATION really wrote: the item the signed `PutItem` stored is read back
    // through a signed `GetItem`, so what admitted the caller served a backed call.
    let (status, read) = send(
        &router,
        &Signed {
            operation: "GetItem",
            body: serde_json::to_vec(&json!({"TableName": TABLE, "Key": item_key("tabbed")}))
                .expect("the read body serializes"),
            signs: &[("x-sim-note", b"left\tright".to_vec())],
            credential: account.clone(),
            forged: false,
        },
    )
    .await;
    assert_eq!(
        (status, read.get("Item")),
        (200, Some(&item_key("tabbed"))),
        "case the store after the admitted write: GetItem must report the stored item, got \
         {status} with {read}"
    );
}
