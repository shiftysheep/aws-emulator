// SPDX-License-Identifier: CC0-1.0

//! An `UpdateCertificateOptions` request that asks for NO change, end to end over the
//! wire (`POST /`, `X-Amz-Target: CertificateManager.<Op>`, awsJson1_1).
//!
//! RULE under test: every member of `CertificateOptions` is optional
//! (`smithy_query(query="shape", shape="com.amazonaws.acm#CertificateOptions")`:
//! `CertificateTransparencyLoggingPreference`, `Export` and `ValidationMethod`, none
//! required), so a request may name any subset of them — the empty structure included.
//! One that names only values the certificate already reports reconfigures nothing, so
//! no precondition of this operation can rule it out: neither the certificate's
//! processing state nor the rule that fixes `Export` at creation, since neither has
//! anything to decide about. ACM serves such a request with HTTP 200 and an empty body
//! and leaves the record exactly as it is. A request that does change an option keeps
//! the gate it had.
//!
//! The tables span what the rule generalises over: every `CertificateStatus` a stored
//! certificate can be in (a public request held inside its validation window, a public
//! request whose validation timed out, a name the public DNS delegates to nobody, an
//! issued private certificate, a recorded revocation) crossed with every `Options` shape
//! that asks for no change — each member alone at the value in force, all of them at
//! once, and an `Options` naming none — with the values in force READ OFF the record
//! rather than written into the test. Every row reads the certificate back with
//! `DescribeCertificate` before and after, so nothing here can pass on a response the
//! store does not back.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_lifecycle::{
    call, describe, error_code, error_message, hold_pending_validations, request_certificate,
    router_with_engine,
};
use crate::certificate_revocation::mark_exported;
use crate::certificate_validation_state_machine::{make_validation_due_now, PRIVATE_CA_ARN};

/// The modelled error this operation answers when an admissible request meets a
/// certificate whose processing cannot serve it
/// (`smithy_query(query="operation", operation="UpdateCertificateOptions")` lists it
/// among this operation's errors, at HTTP 400).
const PROCESSING_STATE_ERROR: &str = "InvalidStateException";

/// The modelled error this operation answers when the REQUEST fails a constraint of its
/// own (same listing, also HTTP 400).
const REQUEST_CONSTRAINT_ERROR: &str = "ValidationException";

/// How a row's fixture reaches the status it asserts.
#[derive(Debug, Clone, Copy)]
enum Fixture {
    /// A request held inside its validation window, so it is still pending.
    HeldPending,
    /// A request whose owed validation outcome is materialised, which the names it
    /// covers decide (a name the public DNS delegates to nobody fails, a public name
    /// times out, a private-CA request is issued).
    Settled,
    /// An issued certificate carried all the way to a recorded revocation.
    Revoked,
}

/// Call `UpdateCertificateOptions` for one certificate and return `(status, body)`.
async fn update_options(router: &MultiServiceRouter, arn: &str, options: &Value) -> (u16, Value) {
    call(
        router,
        "UpdateCertificateOptions",
        &json!({ "CertificateArn": arn, "Options": options }),
    )
    .await
}

/// Stand up a store holding one certificate in the status `fixture` reaches from `body`,
/// and return the router beside its ARN.
async fn certificate_in_status(
    case: &str,
    body: &Value,
    fixture: Fixture,
) -> (MultiServiceRouter, String) {
    let (router, engine) = router_with_engine();
    let arn = request_certificate(&router, body).await;
    match fixture {
        Fixture::HeldPending => hold_pending_validations(&engine),
        Fixture::Settled => make_validation_due_now(&engine),
        Fixture::Revoked => {
            crate::certificate_validation_state_machine::make_validation_succeed_now(&engine, &arn);
            mark_exported(&engine, &arn);
            let (status, response) = call(
                &router,
                "RevokeCertificate",
                &json!({ "CertificateArn": &arn, "RevocationReason": "KEY_COMPROMISE" }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case}: the fixture's revocation must succeed, got {status} {response}"
            );
        }
    }
    (router, arn)
}

/// One fixture: what it exercises, the `RequestCertificate` body, how it reaches its
/// status, and the `CertificateStatus` it must then be in.
type StatusFixture = (&'static str, Value, Fixture, &'static str);

/// One certificate per `CertificateStatus` a stored record can be in, reached the way a
/// request reaches it.
fn fixtures() -> Vec<StatusFixture> {
    vec![
        (
            "a public request held inside its validation window",
            json!({
                "DomainName": "noop-pending.probe-domain.net",
                "ValidationMethod": "EMAIL",
            }),
            Fixture::HeldPending,
            "PENDING_VALIDATION",
        ),
        (
            "a wildcard public request whose validation timed out",
            json!({
                "DomainName": "*.noop-timedout.probe-domain.io",
                "SubjectAlternativeNames": ["noop-timedout.probe-domain.io"],
                "ValidationMethod": "DNS",
            }),
            Fixture::Settled,
            "VALIDATION_TIMED_OUT",
        ),
        (
            // A name whose top-level label the public DNS delegates to nobody (RFC
            // 6761), so the request fails up front rather than waiting.
            "a request for a name that can never be proven",
            json!({ "DomainName": "noop-failed.invalid", "ValidationMethod": "HTTP" }),
            Fixture::Settled,
            "FAILED",
        ),
        (
            "an issued private certificate",
            json!({
                "DomainName": "noop-issued.probe-domain.net",
                "ValidationMethod": "DNS",
                "CertificateAuthorityArn": PRIVATE_CA_ARN,
            }),
            Fixture::Settled,
            "ISSUED",
        ),
        (
            "a certificate whose revocation is recorded",
            crate::certificate_revocation::revocable_request("noop-revoked.probe-domain.net", &[]),
            Fixture::Revoked,
            "REVOKED",
        ),
    ]
}

/// Every `Options` shape that asks for no change of the certificate `detail` reports:
/// each member it reports, alone at the value in force; all of them at once; and an
/// `Options` naming no member at all.
fn no_change_shapes(case: &str, detail: &Value) -> Vec<(String, Value)> {
    let reported = detail["Options"]
        .as_object()
        .unwrap_or_else(|| panic!("case {case}: the record reports no Options in {detail}"));
    let mut shapes: Vec<(String, Value)> = Vec::new();
    let mut together = Map::new();
    for (member, value) in reported {
        shapes.push((
            format!("{member} at the value in force ({value})"),
            json!({ member: value }),
        ));
        together.insert(member.clone(), value.clone());
    }
    assert!(
        !together.is_empty(),
        "case {case}: the record must report at least one option, got {detail}"
    );
    shapes.push((
        format!("every reported member at once ({})", together.len()),
        Value::Object(together),
    ));
    shapes.push(("an Options naming no member at all".to_string(), json!({})));
    shapes
}

/// RULE: an `Options` naming only values already in force — or naming none — asks for no
/// change, so it is served with HTTP 200 and an empty body in EVERY status a stored
/// certificate can be in, and the record it leaves behind is the one it found.
#[tokio::test]
async fn an_options_update_that_changes_nothing_is_served_in_every_status() {
    for (case, body, fixture, expected_status) in fixtures() {
        let (router, arn) = certificate_in_status(case, &body, fixture).await;

        let before = describe(&router, &arn).await;
        assert_eq!(
            before["Status"].as_str(),
            Some(expected_status),
            "case {case}: the fixture must be {expected_status}, got {before}"
        );

        for (shape, options) in no_change_shapes(case, &before) {
            let case = format!("{case} ({expected_status}) asked for {shape}");
            let (status, response) = update_options(&router, &arn, &options).await;
            assert_eq!(
                (status, &response),
                (200, &json!({})),
                "case {case}: a request that changes nothing must be served with an \
                 empty body, got {status} {response}"
            );

            let after = describe(&router, &arn).await;
            assert_eq!(
                after, before,
                "case {case}: the record must be the one the call found, got {after}"
            );
        }
    }
}

/// RULE, from the other side: the gate is about the CHANGE a request asks for, so the
/// same certificate that serves a no-change request still refuses one that does change
/// an option — the certificate's processing state for a request that asks only about its
/// record, a constraint failure of the request for a member that directs issuance work
/// ACM has yet to perform — and nothing is written either way.
#[tokio::test]
async fn an_options_update_that_does_change_something_keeps_its_refusal() {
    // Rows: the fixture, the `Options` that changes something, and the modelled error
    // that draws for a certificate ACM has not issued.
    let rows: &[(&str, Value, Fixture, &str, Value, &str)] = &[
        (
            "a pending request asked to turn transparency logging off",
            json!({
                "DomainName": "change-pending.probe-domain.net",
                "ValidationMethod": "EMAIL",
            }),
            Fixture::HeldPending,
            "PENDING_VALIDATION",
            json!({ "CertificateTransparencyLoggingPreference": "DISABLED" }),
            PROCESSING_STATE_ERROR,
        ),
        (
            "a pending request asked to migrate its validation method",
            json!({
                "DomainName": "change-method.probe-domain.net",
                "ValidationMethod": "EMAIL",
            }),
            Fixture::HeldPending,
            "PENDING_VALIDATION",
            json!({ "ValidationMethod": "DNS" }),
            REQUEST_CONSTRAINT_ERROR,
        ),
        (
            "a failed request asked to opt into export",
            json!({ "DomainName": "change-failed.invalid", "ValidationMethod": "DNS" }),
            Fixture::Settled,
            "FAILED",
            json!({ "Export": "ENABLED" }),
            REQUEST_CONSTRAINT_ERROR,
        ),
    ];

    for (case, body, fixture, expected_status, options, expected_code) in rows {
        let (router, arn) = certificate_in_status(case, body, *fixture).await;
        let before = describe(&router, &arn).await;
        assert_eq!(
            before["Status"].as_str(),
            Some(*expected_status),
            "case {case}: the fixture must be {expected_status}, got {before}"
        );

        let (status, response) = update_options(&router, &arn, options).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, *expected_code),
            "case {case}: a change must still be refused 400 {expected_code}, \
             got {status} {response}"
        );
        // The sentence is fixed text naming nothing of the request, so a client can
        // match it.
        let message = error_message(&response);
        assert!(
            !message.is_empty() && !message.contains(&arn),
            "case {case}: the refusal carries a sentence naming nothing of the request, \
             got {message:?}"
        );

        let after = describe(&router, &arn).await;
        assert_eq!(
            after, before,
            "case {case}: a refused update must leave the record untouched, got {after}"
        );

        // The same certificate serves a request that changes nothing, so what was
        // refused is the change and not the call.
        let (status, response) = update_options(&router, &arn, &json!({})).await;
        assert_eq!(
            (status, &response),
            (200, &json!({})),
            "case {case}: an Options naming no member must still be served, \
             got {status} {response}"
        );
    }
}
