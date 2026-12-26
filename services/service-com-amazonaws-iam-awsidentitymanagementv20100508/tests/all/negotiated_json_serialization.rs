// SPDX-License-Identifier: CC0-1.0

//! The SERIALIZATION this service answers in, end to end over the wire: the protocol's own XML,
//! and the same document as JSON for a caller that asks for it.
//!
//! RULE: this service's protocol is `awsQuery`, whose documents are XML — a success is
//! `<{Operation}Response><{Operation}Result>…` and a failure
//! `<ErrorResponse><Error><Type/><Code/><Message/></Error>…`. A request that ASKS for
//! `application/json` is answered the SAME document serialized as JSON instead, announced under
//! that media type and with the status the answer carries either way; a request that asks for
//! nothing in particular — no `Accept` at all, `*/*`, or this protocol's own media type, which
//! is what an SDK and a command-line client send — keeps the XML. So code that signs this
//! service's requests by hand, without an XML parser, reads both a success and a refusal with a
//! JSON parser.
//!
//! Why it matters here: an API Gateway `AWS` integration naming one of this service's actions
//! carries the caller's ask to it and maps back whatever it answered, so a stage in front of
//! this api serves its documents in the serialization its own client asked for.
//!
//! The rows differ along what the rule generalises over: WHICH document the answer carries (a
//! success and a refusal), and HOW the request states what it accepts (JSON alone, JSON with a
//! quality parameter, JSON beside another type, JSON in another case, no header at all, anything
//! at all, and this protocol's own type).
//!
//! The awsQuery harness (`router`, `call`, `call_signed_with_headers`, `element`) is the one
//! `tests/all/user_lifecycle.rs` owns and every suite in this crate shares.

use crate::user_lifecycle::{call, call_signed_with_headers, element, router};

/// The trust policy the fixture role carries: an IAM policy document, which is all
/// `CreateRole` asks of one. Nothing here is an assertion about it.
const TRUST_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"dlm.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// The role the success rows read, and a name the account holds none under, which the refusal
/// rows read.
const HELD_ROLE: &str = "negotiated-json-role";
const ABSENT_ROLE: &str = "negotiated-json-absent";

/// The Region the harness's credential scope names, which this suite does not vary.
const REGION: &str = "us-east-1";

/// The media type the JSON serialization is asked for and answered under.
const JSON_MEDIA_TYPE: &str = "application/json";

#[tokio::test]
async fn a_request_asking_for_json_is_answered_the_same_document_as_json() {
    let router = router();
    let (created, body) = call(
        &router,
        "CreateRole",
        &[
            ("RoleName", HELD_ROLE),
            ("AssumeRolePolicyDocument", TRUST_POLICY),
        ],
    )
    .await;
    assert_eq!(
        created, 200,
        "setup CreateRole({HELD_ROLE}): expected 200, got {created} with {body:?}"
    );

    // (case, what the request accepts, the role it reads, the status, whether the answer is the
    // JSON serialization)
    let rows: &[(&str, Option<&str>, &str, u16, bool)] = &[
        (
            "the role document, asked for as JSON",
            Some(JSON_MEDIA_TYPE),
            HELD_ROLE,
            200,
            true,
        ),
        (
            "JSON with a quality parameter",
            Some("application/json; q=0.9"),
            HELD_ROLE,
            200,
            true,
        ),
        (
            "JSON beside another serialization",
            Some("text/xml, application/json"),
            HELD_ROLE,
            200,
            true,
        ),
        (
            "the media type spelled in another case",
            Some("Application/JSON"),
            HELD_ROLE,
            200,
            true,
        ),
        (
            "the refusal document, asked for as JSON",
            Some(JSON_MEDIA_TYPE),
            ABSENT_ROLE,
            404,
            true,
        ),
        (
            "a request that asks for nothing at all, as an SDK's does",
            None,
            HELD_ROLE,
            200,
            false,
        ),
        (
            "a request that accepts anything, as a command-line client's does",
            Some("*/*"),
            HELD_ROLE,
            200,
            false,
        ),
        (
            "a request that asks for this protocol's own serialization",
            Some("text/xml"),
            HELD_ROLE,
            200,
            false,
        ),
        (
            "the refusal document, with nothing asked for",
            None,
            ABSENT_ROLE,
            404,
            false,
        ),
    ];

    for (case, accepted, role, expected_status, as_json) in rows {
        let headers: Vec<(&str, &str)> = accepted
            .map(|accepted| vec![("accept", accepted)])
            .unwrap_or_default();
        let (status, body) = call_signed_with_headers(
            &router,
            None,
            REGION,
            &headers,
            "GetRole",
            &[("RoleName", role)],
        )
        .await;
        assert_eq!(
            status, *expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status} with {body:?}"
        );
        if *as_json {
            let read: serde_json::Value = serde_json::from_str(&body)
                .unwrap_or_else(|error| panic!("case {case:?}: {error}: {body}"));
            // The JSON document is the same document: a success names the role it read, and a
            // refusal names the class it was refused under.
            let named = match *expected_status {
                200 => read["GetRoleResponse"]["GetRoleResult"]["Role"]["RoleName"].clone(),
                _ => read["Error"]["Code"].clone(),
            };
            let expected = match *expected_status {
                200 => HELD_ROLE,
                _ => "NoSuchEntity",
            };
            assert_eq!(
                named.as_str(),
                Some(expected),
                "case {case:?}: expected the document to name {expected:?}, got {read}"
            );
        } else {
            assert!(
                body.trim_start().starts_with('<'),
                "case {case:?}: expected this protocol's own XML, got {body:?}"
            );
            // The XML document is the same one every other suite reads.
            let named = match *expected_status {
                200 => element(&body, "RoleName"),
                _ => element(&body, "Code"),
            };
            let expected = match *expected_status {
                200 => HELD_ROLE,
                _ => "NoSuchEntity",
            };
            assert_eq!(
                named, expected,
                "case {case:?}: expected the document to name {expected:?}, got {body:?}"
            );
        }
    }
}
