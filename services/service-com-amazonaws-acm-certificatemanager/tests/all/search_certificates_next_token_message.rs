// SPDX-License-Identifier: CC0-1.0

//! How `SearchCertificates` refuses a `NextToken` it cannot resume a page from, over the wire
//! (`POST /`, `X-Amz-Target: CertificateManager.SearchCertificates`, awsJson1_1).
//!
//! RULE under test: a pagination token is opaque and belongs to the page that issued it, so a
//! token this operation cannot resume from names no position at all — and ACM refuses every
//! such token with ONE fixed sentence, `Invalid Next Token received`, carrying nothing of the
//! token, of the order it was presented against or of the store. A caller cannot repair an
//! opaque value, so the sentence tells it the one thing it can act on: start the walk again.
//!
//! The member comes from the model
//! (`smithy_query(query="operation", operation="SearchCertificates")`): `NextToken` targets
//! `NextToken`, `@length` 1..10000 with `@pattern
//! ^[\u0009\u000A\u000D\u0020-\u00FF]*$`, and the operation models `ValidationException`
//! (`@httpError 400`).
//!
//! The rows span what the rule generalises over — every way a token can fail to name a
//! position in the order being paged: a value that is not the encoding at all, one that
//! decodes to bytes that are not text, one with too few fields, one naming something that is
//! not a certificate, and one this operation DID issue but for another `SortBy` or
//! `SortOrder`. The last two rows need a real token, so the suite pages a stored certificate
//! to get one, which is also what shows that a token this operation issued resumes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_lifecycle::{
    call, error_code, error_message, request_certificate, router, ACCOUNT, REGION,
};

/// The whole sentence ACM refuses an unusable token with.
const INVALID_NEXT_TOKEN: &str = "Invalid Next Token received";

/// The byte separating the fields inside a token this operation issues.
const CURSOR_SEPARATOR: char = '\u{1f}';

/// Two certificates, so a page can be cut and a token issued.
async fn store_two(router: &MultiServiceRouter) -> Vec<String> {
    let mut arns = Vec::new();
    for domain in ["alpha.example.com", "beta.example.com"] {
        arns.push(
            request_certificate(
                router,
                &json!({ "DomainName": domain, "ValidationMethod": "DNS" }),
            )
            .await,
        );
    }
    arns
}

/// A token of this operation's own encoding over `fields`, which is how a forged one is built
/// without reaching into the handler.
fn forged(fields: &[&str]) -> String {
    hex::encode(fields.join(&CURSOR_SEPARATOR.to_string()))
}

/// RULE: every unusable token is refused with the one fixed sentence.
#[tokio::test]
async fn every_unusable_next_token_is_refused_with_one_fixed_sentence() {
    let router = router();
    store_two(&router).await;

    // A token this operation really issued, for the order the first page was cut in.
    let first = json!({ "SortBy": "COMMON_NAME", "SortOrder": "ASCENDING", "MaxResults": 1 });
    let (status, response) = call(&router, "SearchCertificates", &first).await;
    assert_eq!(
        status, 200,
        "case setup: the first page must succeed, got {status} {response}"
    );
    let issued = response["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case setup: a truncated page must carry a NextToken, got {response}"))
        .to_string();

    // (case, the request, the caller text that must not be echoed)
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "a value that is not this operation's encoding at all",
            json!({ "NextToken": "not-a-token" }),
            "not-a-token".to_string(),
        ),
        (
            "an encoding whose bytes are not text",
            json!({ "NextToken": "ff" }),
            "ff".to_string(),
        ),
        (
            "an encoding with too few fields",
            json!({ "NextToken": forged(&["COMMON_NAME", "A"]) }),
            forged(&["COMMON_NAME", "A"]),
        ),
        (
            "a token naming something that is not a certificate",
            json!({
                "NextToken": forged(&[
                    "COMMON_NAME",
                    "A",
                    "alpha.example.com",
                    "arn:aws:acm:us-west-2:111122223333:not-a-certificate",
                ]),
            }),
            "not-a-certificate".to_string(),
        ),
        (
            "a token naming a certificate of a store this service does not hold",
            json!({
                "NextToken": forged(&[
                    "COMMON_NAME",
                    "A",
                    "alpha.example.com",
                    &format!(
                        "arn:aws:acm:{REGION}:{ACCOUNT}:certificate/\
                         11111111-2222-3333-4444-555555555555"
                    ),
                ]),
            }),
            "11111111-2222-3333-4444-555555555555".to_string(),
        ),
        (
            "a token this operation issued, presented against another SortOrder",
            json!({
                "SortBy": "COMMON_NAME",
                "SortOrder": "DESCENDING",
                "MaxResults": 1,
                "NextToken": issued.clone(),
            }),
            issued.clone(),
        ),
        (
            "a token this operation issued, presented against another SortBy",
            json!({
                "SortBy": "CERTIFICATE_ARN",
                "SortOrder": "ASCENDING",
                "MaxResults": 1,
                "NextToken": issued.clone(),
            }),
            issued.clone(),
        ),
        (
            "a token this operation issued, presented against the defaulted order",
            json!({ "MaxResults": 1, "NextToken": issued.clone() }),
            issued.clone(),
        ),
    ];

    for (case, body, withheld) in rows {
        let (status, response) = call(&router, "SearchCertificates", &body).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} {response}"
        );
        let stated = error_message(&response);
        assert_eq!(
            stated, INVALID_NEXT_TOKEN,
            "case {case:?}: expected the one fixed sentence, got {stated:?}"
        );
        assert!(
            !stated.contains(&withheld),
            "case {case:?}: the sentence must carry nothing of the request, got {stated:?}"
        );
    }
}

/// RULE: a token this operation issued, presented against the order it was cut in, RESUMES —
/// so every refusal above is the token's doing rather than a member this emulator cannot take.
#[tokio::test]
async fn a_token_this_operation_issued_resumes_its_own_order() {
    let router = router();
    store_two(&router).await;

    let first = json!({ "SortBy": "COMMON_NAME", "SortOrder": "ASCENDING", "MaxResults": 1 });
    let (status, response) = call(&router, "SearchCertificates", &first).await;
    assert_eq!(
        status, 200,
        "case first page: expected HTTP 200, got {status} {response}"
    );
    let issued = response["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case first page: expected a NextToken, got {response}"))
        .to_string();

    let mut resumed = first.clone();
    resumed["NextToken"] = json!(issued);
    let (status, response) = call(&router, "SearchCertificates", &resumed).await;
    assert_eq!(
        status, 200,
        "case resumed page: expected HTTP 200, got {status} {response}"
    );
    assert_eq!(
        response["Results"].as_array().map(Vec::len),
        Some(1),
        "case resumed page: expected the next single result, got {response}"
    );
}
