// SPDX-License-Identifier: CC0-1.0

//! How LONG the `encryptionKey` a `CreateDomain` names is makes no difference to whether it
//! is resolved against KMS.
//!
//! THE RULE: `CreateDomain` resolves its `encryptionKey` against KMS whatever the length of
//! the reference, so EVERY value inside `Arn`'s bound (`@length(min: 1, max: 1011)`,
//! `@pattern ^\S+$` — `smithy_query(query="shape",shape="Arn")`) that names no key the
//! endpoint holds is refused `ValidationException` (400) with `KMS key not found: ` and the
//! reference the request sent, and nothing is stored — so the later `DescribeDomain` for that
//! domain is `ResourceNotFoundException` (404) naming the domain and the account that would
//! own it. A value PAST that bound never reaches KMS at all: the modelled constraint refuses
//! it first, and it likewise leaves no domain.
//!
//! The rows differ along what the rule generalises over: the LENGTH of the reference — the
//! modelled floor (one character), a short alias, a thousand characters, exactly the modelled
//! ceiling, and one character past it — and, at the ceiling, along the FORM of the reference
//! as well (a bare alias name and an alias ARN), since a long value is still one of the four
//! spellings `encryptionKey` accepts.
//!
//! `tests/all/domain_encryption_key_contract.rs` holds the rest of what a create does with a
//! key (each key state, each key kind, the grant it takes, the policies that fence it out);
//! this suite holds the length dimension alone, and the control row at the end — a create
//! with a key KMS really holds — is what shows the refusals above are about the key and not
//! about the request.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::domain_resource_fields::{emulator_with_kms, kms};
use crate::harness::{call, create_domain, domain_not_found, Answer, ACCOUNT, REGION};

/// The one `ValidationExceptionReason` the model declares for a key that could not be used
/// (`state::domain_encryption::VALIDATION_REASON_ENCRYPTION_KEY_ERROR`).
const ENCRYPTION_KEY_ERROR: &str = "ENCRYPTION_KEY_ERROR";

/// `Arn`'s modelled length bound, which is the bound `encryptionKey` carries. Source:
/// `smithy_query(query="shape",shape="Arn")` — `@length(min: 1, max: 1011)`.
const ARN_MIN_LENGTH: usize = 1;
const ARN_MAX_LENGTH: usize = 1011;

/// `GET /v1/domain?domain=`.
async fn describe_domain(router: &MultiServiceRouter, domain: &str) -> Answer {
    call(router, "GET", &format!("/v1/domain?domain={domain}"), None).await
}

/// A reference of exactly `length` characters in the form `prefix` opens, padded with a
/// character `^\S+$` admits — so the row's length is the only thing that differs from the
/// short rows above it.
fn padded_to(prefix: &str, length: usize) -> String {
    let padding = length.saturating_sub(prefix.len());
    format!("{prefix}{}", "k".repeat(padding))
}

/// Assert that KMS itself holds no key for `reference` — each row's premise, read from the
/// service that OWNS keys rather than assumed. WHICH refusal KMS renders for a reference it
/// holds no key for is that service's business, so only the absence of a key is read here.
async fn assert_kms_holds_no_key(router: &MultiServiceRouter, reference: &str, case: &str) {
    let (_status, answer) = kms(router, "DescribeKey", json!({ "KeyId": reference })).await;
    assert!(
        answer.get("KeyMetadata").is_none(),
        "case {case:?}: KMS must hold no key for the reference, got {answer}"
    );
}

/// Assert that `domain` does not exist, in full: the status, the error shape the
/// `x-amzn-errortype` header names, the sentence, and the resource the refusal identifies.
async fn assert_no_domain(router: &MultiServiceRouter, domain: &str, case: &str) {
    let described = describe_domain(router, domain).await;
    assert_eq!(
        described.status, 404,
        "case {case:?}: a refused create must leave no domain to read, got {described:?}"
    );
    assert_eq!(
        described.code(),
        "ResourceNotFoundException",
        "case {case:?}: expected the not-found error shape, got {described:?}"
    );
    assert_eq!(
        described.message(),
        domain_not_found(domain, ACCOUNT),
        "case {case:?}: expected the domain-not-found sentence, got {:?}",
        described.message()
    );
    assert_eq!(
        described.body["resourceId"].as_str(),
        Some(domain),
        "case {case:?}: the refusal must identify the domain asked for, got {described:?}"
    );
    assert_eq!(
        described.body["resourceType"].as_str(),
        Some("domain"),
        "case {case:?}: the refusal must name the resource kind, got {described:?}"
    );
}

/// The domains `ListDomains` reports, by name.
async fn listed_domains(router: &MultiServiceRouter) -> Vec<String> {
    let listed = call(router, "POST", "/v1/domains", Some(json!({}))).await;
    assert_eq!(listed.status, 200, "ListDomains must answer 200, got {listed:?}");
    listed.body["domains"]
        .as_array()
        .unwrap_or_else(|| panic!("ListDomains reports no domains: {:?}", listed.body))
        .iter()
        .filter_map(|summary| summary.get("name").and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

#[tokio::test]
async fn a_reference_naming_no_key_is_refused_at_every_length_the_model_admits() {
    let router = emulator_with_kms();

    // Every row is inside `Arn`'s bound and satisfies its expression, so every one of them
    // reaches the handler and is resolved against KMS.
    let alias_arn_prefix = format!("arn:aws:kms:{REGION}:{ACCOUNT}:alias/absent-");
    let rows: Vec<(&str, String)> = vec![
        ("the shortest reference the model admits", padded_to("", ARN_MIN_LENGTH)),
        ("a short alias naming no key", "alias/no-such-domain-key".to_string()),
        (
            "a key id of the form KMS issues, naming no key",
            "49237235-6efc-526d-81b0-747ef643b3e7".to_string(),
        ),
        ("a thousand-character alias naming no key", padded_to("alias/", 1000)),
        (
            "an alias at the modelled length ceiling",
            padded_to("alias/", ARN_MAX_LENGTH),
        ),
        (
            "an alias ARN at the modelled length ceiling",
            padded_to(&alias_arn_prefix, ARN_MAX_LENGTH),
        ),
    ];

    for (index, (case, reference)) in rows.iter().enumerate() {
        assert!(
            (ARN_MIN_LENGTH..=ARN_MAX_LENGTH).contains(&reference.len()),
            "case {case:?}: the row must be inside the modelled bound, got {} characters",
            reference.len()
        );
        assert_kms_holds_no_key(&router, reference, case).await;

        let domain = format!("key-length-{index}");
        let created = create_domain(&router, &domain, Some(reference)).await;
        assert_eq!(
            created.status, 400,
            "case {case:?}: a reference naming no key must refuse the create, got {created:?}"
        );
        assert_eq!(
            created.code(),
            "ValidationException",
            "case {case:?}: expected the validation error shape, got {created:?}"
        );
        assert_eq!(
            created.message(),
            format!("KMS key not found: {reference}"),
            "case {case:?}: expected the sentence to carry the reference the request sent, got {:?}",
            created.message()
        );
        assert_eq!(
            created.body["reason"].as_str(),
            Some(ENCRYPTION_KEY_ERROR),
            "case {case:?}: expected the encryption-key reason, got {created:?}"
        );

        assert_no_domain(&router, &domain, case).await;
    }

    // The control: the identical call with a key KMS really holds is served, and the domain
    // it creates reads back with that key — so what the rows above refuse is the key, not the
    // length of the request.
    let (_status, created_key) = kms(&router, "CreateKey", json!({})).await;
    let key_arn = created_key["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateKey reports no Arn: {created_key}"))
        .to_string();
    let control = "key-length-control";
    let created = create_domain(&router, control, Some(&key_arn)).await;
    assert_eq!(
        (created.status, created.body["domain"]["encryptionKey"].as_str()),
        (200, Some(key_arn.as_str())),
        "the control create must be served with the key KMS holds, got {created:?}"
    );
    let described = describe_domain(&router, control).await;
    assert_eq!(
        (described.status, described.body["domain"]["encryptionKey"].as_str()),
        (200, Some(key_arn.as_str())),
        "the control domain must read back with its key, got {described:?}"
    );

    // Nothing the refused rows asked for was ever held: the account's domains are the control
    // domain and nothing else.
    assert_eq!(
        listed_domains(&router).await,
        vec![control.to_string()],
        "a refused create must leave the account holding only the served domain"
    );
}

#[tokio::test]
async fn a_reference_past_the_length_ceiling_is_refused_before_kms_is_asked() {
    let router = emulator_with_kms();

    // One character past `Arn`'s ceiling: the modelled constraint decides it, so the refusal
    // is the constraint's and names the member, not KMS's "key not found".
    let too_long = padded_to("alias/", ARN_MAX_LENGTH + 1);
    let domain = "key-length-over";
    let created = create_domain(&router, domain, Some(&too_long)).await;
    let case = "one character past the modelled ceiling";
    assert_eq!(
        created.status, 400,
        "case {case:?}: a reference past the bound must be refused, got {created:?}"
    );
    assert_eq!(
        created.code(),
        "ValidationException",
        "case {case:?}: expected the validation error shape, got {created:?}"
    );
    let message = created.message();
    assert!(
        message.contains(&format!(
            "Member must have length less than or equal to {ARN_MAX_LENGTH}"
        )) && message.contains("'encryptionKey'"),
        "case {case:?}: expected the length clause for encryptionKey, got {message:?}"
    );
    assert!(
        !message.contains("KMS key not found"),
        "case {case:?}: a value past the bound must not reach KMS, got {message:?}"
    );

    assert_no_domain(&router, domain, case).await;
    assert!(
        listed_domains(&router).await.is_empty(),
        "case {case:?}: a refused create must leave the account holding no domain"
    );
}
