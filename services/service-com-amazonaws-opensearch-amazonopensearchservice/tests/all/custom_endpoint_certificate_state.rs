// SPDX-License-Identifier: CC0-1.0

//! The STATE the certificate behind a custom endpoint has to be in, over both operations
//! that take a `DomainEndpointOptions` container and over the dry run of the one that
//! analyses a change.
//!
//! RULE under test: a container that enables a custom endpoint is accepted only while the
//! service that holds the named certificate reports it `ISSUED` — the one
//! `CertificateStatus` a certificate has key material behind it under — so a container
//! naming a certificate in ANY other status is refused with the operation's
//! `ValidationException` (HTTP 400) and the sentence that names the certificate and the
//! status its holder reports it under, creating no domain and changing no domain's endpoint.
//! A dry run is refused by the same rule: it reports what applying the change would do, and
//! this change cannot be applied.
//!
//! The rows span what the rule generalises over: EVERY value of the holder's
//! `CertificateStatus` enum (`smithy_query(query="shape",
//! shape="com.amazonaws.acm#CertificateStatus",
//! model_path="services/service-com-amazonaws-acm-certificatemanager/smithy-model/com-amazonaws-acm-certificatemanager.json")`
//! — `PENDING_VALIDATION`, `ISSUED`, `INACTIVE`, `EXPIRED`, `VALIDATION_TIMED_OUT`,
//! `REVOKED`, `FAILED`), with `ISSUED` as the accepted control, each driven through
//! `CreateDomain`, through a Verbose dry run of `UpdateDomainConfig` and through the real
//! change. Every certificate COVERS the host the row asks to be served, so what separates an
//! accepted row from a refused one is the status alone.
//!
//! The certificates are brought into Certificate Manager through that service's own
//! `ImportCertificate`, mounted on the same shared engine
//! ([`Emulator::with_certificates`]), and the statuses no implemented operation of that
//! service can put an imported certificate into are set on the record it stored — then read
//! back through its own `DescribeCertificate`, so a row's expectation rests on the status
//! that service REPORTS rather than on what this file wrote.
//!
//! [`a_certificate_the_holder_never_issued_is_refused_a_custom_endpoint`] needs no such
//! seeding at all: it asks that service for a certificate over a name no account can prove
//! control of, waits for the terminal status the clock owes that request, and offers THAT
//! certificate to the endpoint — the whole hand-off over both services' own wires.

use serde_json::{json, Value};
use service_com_amazonaws_acm_certificatemanager::state as acm_state;

use super::custom_endpoint_certificate::imported;
use super::domain_configuration_rules::{assert_no_domain, assert_refusal};
use super::domain_lifecycle::{
    baseline_create, create_baseline, poll_until, settled_domain, Emulator, REGION,
};
use super::service_software_update::message;

/// The error every refusal below carries: the operation's modelled 400 for a configuration
/// the service will not provision.
const REFUSAL: &str = "ValidationException";

/// The host every row asks to be served, and which every row's certificate covers.
const HOST: &str = "dashboards.probe-state.example.com";

/// The host the never-issued certificate of the second test covers: a name under a
/// second-level name the registries reserve, which is why no evidence from this account
/// could ever cover it.
const UNVALIDATABLE_HOST: &str = "dashboards.probe-never-issued.example.com";

/// Every `CertificateStatus` the holding service's model declares, in its own order. The
/// source is that model's enum, so a status it grows is a row this table is missing rather
/// than one it silently drops.
const STATUSES: &[&str] = &[
    "PENDING_VALIDATION",
    "ISSUED",
    "INACTIVE",
    "EXPIRED",
    "VALIDATION_TIMED_OUT",
    "REVOKED",
    "FAILED",
];

/// The sentence a configuration naming a certificate that is not in force is refused with,
/// stated here independently of the constants the implementation renders it from.
fn not_issued_message(certificate_arn: &str, status: &str) -> String {
    format!(
        "Certificate {certificate_arn} is not ISSUED. Current status is {status}. Please \
         provide a valid certificate."
    )
}

/// The `DomainEndpointOptions` container a row sends: a custom endpoint turned on over
/// [`HOST`], served under the certificate `certificate_arn` names.
fn container(certificate_arn: &str, host: &str) -> Value {
    json!({
        "EnforceHTTPS": true,
        "CustomEndpointEnabled": true,
        "CustomEndpoint": host,
        "CustomEndpointCertificateArn": certificate_arn,
    })
}

/// Put the certificate `certificate_arn` names into `status` in the store its own service
/// holds it in — the store this service resolves a
/// `DomainEndpointOptions$CustomEndpointCertificateArn` in.
///
/// Only the ONE member the rule reads is moved; everything else about the record, the names
/// it covers among them, is what that service's own `ImportCertificate` stored. An imported
/// certificate is `ISSUED` and no implemented operation of that service moves it to most of
/// the other statuses, so the row's precondition is set on the record and then read back
/// through `DescribeCertificate` ([`reported_status`]).
fn given_status(emulator: &Emulator, certificate_arn: &str, status: &str) {
    let store = acm_state::service_state(&**emulator.engine())
        .expect("the shared engine holds the Certificate Manager store");
    let mut guard = store.lock();
    let held = guard
        .certificates
        .get_mut(certificate_arn)
        .unwrap_or_else(|| panic!("case {certificate_arn}: the import must have stored it"));
    held.status = status.to_string();
}

/// The status Certificate Manager's own `DescribeCertificate` reports for `certificate_arn`.
async fn reported_status(emulator: &Emulator, certificate_arn: &str) -> String {
    let answer = emulator
        .acm_call(
            REGION,
            "DescribeCertificate",
            json!({ "CertificateArn": certificate_arn }),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case DescribeCertificate({certificate_arn}): expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["Certificate"]["Status"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case DescribeCertificate({certificate_arn}): expected a Status, got {:?}",
                answer.body
            )
        })
        .to_string()
}

/// The `DomainEndpointOptions` `DescribeDomain` reports for `name`.
async fn reported_options(emulator: &Emulator, name: &str) -> Option<Value> {
    let answer = emulator.describe(name).await;
    assert_eq!(
        answer.status, 200,
        "case DescribeDomain({name:?}): expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["DomainStatus"]
        .get("DomainEndpointOptions")
        .cloned()
}

/// The `DomainEndpointOptions.Options` `DescribeDomainConfig` reports for `name` — the other
/// read a refused change must leave as it was.
async fn configured_options(emulator: &Emulator, name: &str) -> Option<Value> {
    let answer = emulator.describe_config(name).await;
    assert_eq!(
        answer.status, 200,
        "case DescribeDomainConfig({name:?}): expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["DomainConfig"]["DomainEndpointOptions"]
        .get("Options")
        .cloned()
}

/// Every member of `sent` is reported back by `held`: the service completes the container
/// with the endpoint settings it defaults, so the reported container is a superset.
fn reports_back(sent: &Value, held: &Value, case: &str) {
    for (member, value) in sent.as_object().expect("the row sends an object") {
        assert_eq!(
            held.get(member),
            Some(value),
            "case {case}: expected the domain to report {member} as {value:?}, got {:?}",
            held.get(member)
        );
    }
}

/// RULE, over every status the holder may report: a create naming a certificate that is not
/// in force is refused with the sentence that names it and leaves no domain behind, while the
/// `ISSUED` control is accepted on the identical call.
#[tokio::test]
async fn only_an_issued_certificate_may_serve_a_custom_endpoint_a_create_asks_for() {
    let emulator = Emulator::with_certificates();

    for (index, status) in STATUSES.iter().enumerate() {
        let arn = imported(&emulator, REGION, &[HOST]).await;
        given_status(&emulator, &arn, status);
        assert_eq!(
            reported_status(&emulator, &arn).await,
            *status,
            "case {status}: the holding service must report the status the row is about"
        );

        let sent = container(&arn, HOST);
        let case = format!("CreateDomain(a {status} certificate)");
        let name = format!("ces-create-{index}");
        let mut body = baseline_create(&name);
        body["DomainEndpointOptions"] = sent.clone();
        let answer = emulator.create(body).await;

        if *status == "ISSUED" {
            assert_eq!(
                answer.status, 200,
                "case {case}: expected 200, got {} with {:?}",
                answer.status, answer.body
            );
            reports_back(
                &sent,
                &answer.body["DomainStatus"]["DomainEndpointOptions"],
                &case,
            );
            let reported = reported_options(&emulator, &name)
                .await
                .unwrap_or_else(|| panic!("case {case}: expected the stored container"));
            reports_back(&sent, &reported, &case);
            continue;
        }

        assert_refusal(&answer, REFUSAL, &case);
        assert_eq!(
            message(&answer, &case),
            not_issued_message(&arn, status),
            "case {case}: expected the refusal to name the certificate and the status its \
             holder reports it under"
        );
        // A refused create leaves no domain behind, so the name it asked for is still free.
        assert_no_domain(&emulator, &name).await;
    }
}

/// The same RULE on the change path, and on the analysis of a change: a Verbose dry run and
/// the real call are both refused for a certificate that is not in force, and the domain
/// keeps the endpoint it had in both of the reads that report it.
#[tokio::test]
async fn only_an_issued_certificate_may_serve_a_custom_endpoint_a_change_asks_for() {
    let emulator = Emulator::with_certificates();
    let name = "ces-update";
    create_baseline(&emulator, name).await;
    settled_domain(&emulator, name).await;

    let mut before = reported_options(&emulator, name).await;
    let mut configured_before = configured_options(&emulator, name).await;

    for status in STATUSES {
        let arn = imported(&emulator, REGION, &[HOST]).await;
        given_status(&emulator, &arn, status);
        assert_eq!(
            reported_status(&emulator, &arn).await,
            *status,
            "case {status}: the holding service must report the status the row is about"
        );

        let sent = container(&arn, HOST);
        let expected = not_issued_message(&arn, status);

        // The ANALYSIS of the change first: "Verbose runs an additional check to validate
        // the changes you're making", so a change that cannot be applied is what that check
        // has to report.
        let dry_case = format!("UpdateDomainConfig(a {status} certificate, Verbose dry run)");
        let dry = emulator
            .update_config(
                name,
                json!({
                    "DomainEndpointOptions": sent.clone(),
                    "DryRun": true,
                    "DryRunMode": "Verbose",
                }),
            )
            .await;
        if *status == "ISSUED" {
            assert_eq!(
                dry.status, 200,
                "case {dry_case}: expected 200, got {} with {:?}",
                dry.status, dry.body
            );
        } else {
            assert_refusal(&dry, REFUSAL, &dry_case);
            assert_eq!(
                message(&dry, &dry_case),
                expected,
                "case {dry_case}: expected the refusal to name the certificate and the \
                 status its holder reports it under"
            );
        }

        // ... and then the change itself.
        let case = format!("UpdateDomainConfig(a {status} certificate)");
        let answer = emulator
            .update_config(name, json!({ "DomainEndpointOptions": sent.clone() }))
            .await;

        if *status == "ISSUED" {
            assert_eq!(
                answer.status, 200,
                "case {case}: expected 200, got {} with {:?}",
                answer.status, answer.body
            );
            // An accepted change lands before the next row asks for another: the service
            // applies one change of a domain at a time.
            settled_domain(&emulator, name).await;
            let reported = reported_options(&emulator, name)
                .await
                .unwrap_or_else(|| panic!("case {case}: expected the stored container"));
            reports_back(&sent, &reported, &case);
            before = Some(reported);
            configured_before = configured_options(&emulator, name).await;
            continue;
        }

        assert_refusal(&answer, REFUSAL, &case);
        assert_eq!(
            message(&answer, &case),
            expected,
            "case {case}: expected the refusal to name the certificate and the status its \
             holder reports it under"
        );
        // Neither the dry run nor the refused change stores anything: both reads that
        // report the endpoint still report what the domain had.
        let reported = reported_options(&emulator, name).await;
        assert_eq!(
            reported, before,
            "case {case}: a refused change must leave the domain answering on {before:?}, \
             got {reported:?}"
        );
        let configured = configured_options(&emulator, name).await;
        assert_eq!(
            configured, configured_before,
            "case {case}: a refused change must leave the configured container as it was \
             ({configured_before:?}), got {configured:?}"
        );
    }
}

/// The same RULE reached without touching any record: the certificate is one Certificate
/// Manager was ASKED for over a name no account can prove control of, so the clock owes that
/// request a terminal status other than `ISSUED`, and the endpoint offered to it is refused.
#[tokio::test]
async fn a_certificate_the_holder_never_issued_is_refused_a_custom_endpoint() {
    let emulator = Emulator::with_certificates();
    let name = "ces-never-issued";
    create_baseline(&emulator, name).await;

    let requested = emulator
        .acm_call(
            REGION,
            "RequestCertificate",
            json!({ "DomainName": UNVALIDATABLE_HOST, "ValidationMethod": "DNS" }),
        )
        .await;
    assert_eq!(
        requested.status, 200,
        "case RequestCertificate({UNVALIDATABLE_HOST}): expected 200, got {} with {:?}",
        requested.status, requested.body
    );
    let arn = requested.body["CertificateArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case RequestCertificate({UNVALIDATABLE_HOST}): expected a CertificateArn, got \
                 {:?}",
                requested.body
            )
        })
        .to_string();

    // The outcome the clock owes that request, waited for as a client's waiter waits for it:
    // the CONDITION is a status other than the pending one, polled rather than slept for.
    poll_until("the requested certificate reaches a terminal status", || {
        let emulator = &emulator;
        let arn = arn.clone();
        async move { reported_status(emulator, &arn).await != "PENDING_VALIDATION" }
    })
    .await;
    let status = reported_status(&emulator, &arn).await;
    assert_ne!(
        status, "ISSUED",
        "case {UNVALIDATABLE_HOST}: a name no account can prove control of must not be issued"
    );

    settled_domain(&emulator, name).await;
    let before = reported_options(&emulator, name).await;
    let configured_before = configured_options(&emulator, name).await;
    let sent = container(&arn, UNVALIDATABLE_HOST);
    let expected = not_issued_message(&arn, &status);

    for (case, body) in [
        (
            format!("UpdateDomainConfig({status} from the holder, Verbose dry run)"),
            json!({
                "DomainEndpointOptions": sent.clone(),
                "DryRun": true,
                "DryRunMode": "Verbose",
            }),
        ),
        (
            format!("UpdateDomainConfig({status} from the holder)"),
            json!({ "DomainEndpointOptions": sent.clone() }),
        ),
    ] {
        let answer = emulator.update_config(name, body).await;
        assert_refusal(&answer, REFUSAL, &case);
        assert_eq!(
            message(&answer, &case),
            expected,
            "case {case}: expected the refusal to name the certificate and the status its \
             holder reports it under"
        );
        assert_eq!(
            (
                reported_options(&emulator, name).await,
                configured_options(&emulator, name).await
            ),
            (before.clone(), configured_before.clone()),
            "case {case}: a refused change must leave both reads of the endpoint as they were"
        );
    }
}
