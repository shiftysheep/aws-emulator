// SPDX-License-Identifier: CC0-1.0

//! WHO a private certificate authority records as having asked it for each certificate it
//! signed for ACM, end to end over the wire: ACM's `POST /` with
//! `X-Amz-Target: CertificateManager.<Op>` beside ACM Private CA's own `ACMPrivateCA.<Op>`,
//! both mounted on ONE engine exactly as `core/router` assembles them.
//!
//! RULE under test: a private CA attributes an issuance to an Amazon Web Services service
//! principal exactly when that service asked it for the certificate ON ITS OWN ACCOUNT, and
//! to nobody when the ACCOUNT asked for it. So of the certificates one CA's key signs for an
//! account that works through a certificate manager:
//!
//! * the certificate ACM's MANAGED RENEWAL reissues is ACM's own request — the account asked
//!   for a renewal of its certificate, not for that certificate — so the CA records
//!   `acm.amazonaws.com` for it, under a `certificateArn` of that CA's own
//!   `<caArn>/certificate/` form;
//! * the certificate the account's own `RequestCertificate` produced was asked for by the
//!   account, which ACM only passed along, so the CA records no service principal for it;
//! * the CA's own certificate, which nobody asked it for, carries none either.
//!
//! That attribution is the audit report's `requestedByServicePrincipal` column, read here off
//! the report body the CA builds ([`audit_report_body`]) — the deposit of that body in object
//! storage, and the column's place in both report formats, are the Private CA crate's own
//! suites.
//!
//! The rows span what the rule generalises over: the `KeyAlgorithm` the reissued key pair is
//! minted under and the shape of the names the certificate covers (a plain name, and a
//! wildcard beside a subject alternative name).
//!
//! Nothing here asserts on the wall clock: every owed transition is reached by moving the
//! instant the emulator itself stored.

use serde_json::{json, Value};
use service_com_amazonaws_acmpca_acmprivateca::state::{audit_report_body, service_state};

use crate::certificate_lifecycle::describe;
use crate::certificate_validation_state_machine::make_validation_due_now;
use crate::private_ca_certificate_issuance::Emulator;
use crate::private_ca_certificate_renewal::complete_renewals_now;

/// The service principal a certificate manager asks a private CA for a certificate as.
///
/// Visible to the suites beside this one: the attribution they read is the same column of
/// the same report, so a second copy of these names would drift from this one.
pub(crate) const ACM_PRINCIPAL: &str = "acm.amazonaws.com";

/// The column an audit-report row states the asking service's principal in.
pub(crate) const REQUESTED_BY: &str = "requestedByServicePrincipal";

/// The rows of the report the CA `ca_arn` has built as of now, as the JSON array it is.
pub(crate) fn audit_rows(emulator: &Emulator, case: &str, ca_arn: &str) -> Vec<Value> {
    let state = service_state(&*emulator.engine)
        .unwrap_or_else(|| panic!("case {case:?}: the shared engine must carry the Private CA store"));
    let body = {
        let state = state.lock();
        let ca = state
            .certificate_authorities
            .get(ca_arn)
            .unwrap_or_else(|| panic!("case {case:?}: the store holds no CA under {ca_arn}"));
        audit_report_body(ca, "JSON")
    };
    let report: Value = serde_json::from_slice(&body)
        .unwrap_or_else(|error| panic!("case {case:?}: the report body is JSON: {error}"));
    report
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: a JSON report is an array, got {report}"))
        .clone()
}

/// A serial as the ARN of a certificate spells it: an audit-report row states it in the
/// octet-pair rendering X.509 tooling prints, which is the same number.
pub(crate) fn undelimited(serial: &str) -> String {
    serial.replace(':', "").to_ascii_lowercase()
}

/// The report row whose serial is `serial`, failing the test when the report has none.
pub(crate) fn row_for<'a>(case: &str, rows: &'a [Value], serial: &str, what: &str) -> &'a Value {
    rows.iter()
        .find(|row| {
            row["serial"]
                .as_str()
                .is_some_and(|stated| undelimited(stated) == undelimited(serial))
        })
        .unwrap_or_else(|| {
            panic!("case {case:?}: the report states no row for the {what} serial {serial:?}: {rows:?}")
        })
}

/// A string member of a described certificate, failing the test when it is absent.
pub(crate) fn reported(case: &str, detail: &Value, member: &str) -> String {
    detail[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the certificate carried no {member}: {detail}"))
        .to_string()
}

/// THE RULE: the CA names ACM for the certificate ACM's managed renewal asked it for, and
/// names nobody for the one the account's own request produced or for its own certificate.
#[tokio::test]
async fn a_renewal_is_attributed_to_the_certificate_manager_and_a_request_to_nobody() {
    // (case, the KeyAlgorithm the pair is minted under, the names the certificate covers)
    let cases: &[(&str, &str, &[&str])] = &[
        (
            "one plain name on RSA",
            "RSA_2048",
            &["plain.requester.private.example.com"],
        ),
        (
            "a wildcard and an alternative name on an elliptic curve",
            "EC_prime256v1",
            &[
                "*.wild.requester.private.example.com",
                "alt.wild.requester.private.example.com",
            ],
        ),
    ];

    let emulator = Emulator::new();
    let (ca_arn, _ca_certificate) = emulator
        .active_root_ca("fixture", "requester-ca.example.com", "GENERAL_PURPOSE")
        .await;

    // Every serial the account's own requests produced, and every serial ACM's renewals
    // reissued, so the report can be judged as a whole once the rows have run.
    let mut requested: Vec<String> = Vec::new();
    let mut renewed: Vec<String> = Vec::new();

    for (case, key_algorithm, names) in cases {
        let mut body = json!({
            "DomainName": names[0],
            "CertificateAuthorityArn": &ca_arn,
            "KeyAlgorithm": key_algorithm,
        });
        if names.len() > 1 {
            body["SubjectAlternativeNames"] = json!(&names[1..]);
        }
        let arn = emulator.request_certificate(case, &body).await;
        make_validation_due_now(&emulator.engine);

        let issued = describe(&emulator.router, &arn).await;
        assert_eq!(
            issued["Status"].as_str(),
            Some("ISSUED"),
            "case {case:?}: the private request must be issued first, got {issued}"
        );
        let first_serial = reported(case, &issued, "Serial");

        // The export is what makes the certificate eligible for the renewal below.
        let (status, exported) = emulator.export(&arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a private certificate exports, got {status} {exported}"
        );

        let (status, response) = emulator
            .acm("RenewCertificate", &json!({ "CertificateArn": &arn }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: renewing an eligible certificate must succeed, got {status} \
             {response}"
        );
        complete_renewals_now(&emulator.engine);
        let renewal = describe(&emulator.router, &arn).await;
        assert_eq!(
            renewal["RenewalSummary"]["RenewalStatus"].as_str(),
            Some("SUCCESS"),
            "case {case:?}: the renewal must complete, got {renewal}"
        );
        let renewed_serial = reported(case, &renewal, "Serial");
        assert_ne!(
            renewed_serial, first_serial,
            "case {case:?}: the renewal reissues the certificate under its own serial"
        );

        // The row for the reissued serial names ACM, under an ARN of the CA's own form.
        let rows = audit_rows(&emulator, case, &ca_arn);
        let renewal_row = row_for(case, &rows, &renewed_serial, "reissued");
        assert_eq!(
            renewal_row[REQUESTED_BY].as_str(),
            Some(ACM_PRINCIPAL),
            "case {case:?}: the reissued certificate was asked for by {ACM_PRINCIPAL}, got \
             {renewal_row}"
        );
        let expected_arn = format!("{ca_arn}/certificate/{renewed_serial}");
        assert_eq!(
            renewal_row["certificateArn"].as_str(),
            Some(expected_arn.as_str()),
            "case {case:?}: expected the row to name {expected_arn}, got {renewal_row}"
        );

        // And the row for the serial the account's own request produced names nobody.
        let request_row = row_for(case, &rows, &first_serial, "requested");
        assert!(
            request_row.get(REQUESTED_BY).is_none(),
            "case {case:?}: a certificate the account asked for names no service, got \
             {request_row}"
        );

        requested.push(first_serial);
        renewed.push(renewed_serial);
    }

    // Over the whole report: the rows naming a principal are EXACTLY the reissued ones, so
    // the CA's own certificate and every requested certificate are attributed to nobody.
    let case = "the whole report";
    let rows = audit_rows(&emulator, case, &ca_arn);
    assert_eq!(
        rows.len(),
        1 + requested.len() + renewed.len(),
        "case {case:?}: the report states one row per use of the CA's key, got {rows:?}"
    );
    let named: Vec<(String, String)> = rows
        .iter()
        .filter_map(|row| {
            let principal = row[REQUESTED_BY].as_str()?;
            let serial = row["serial"].as_str()?;
            Some((undelimited(serial), principal.to_string()))
        })
        .collect();
    let mut stated: Vec<String> = named.iter().map(|(serial, _)| serial.clone()).collect();
    stated.sort();
    let mut expected: Vec<String> = renewed.iter().map(|serial| undelimited(serial)).collect();
    expected.sort();
    assert_eq!(
        stated, expected,
        "case {case:?}: expected only the reissued serials to name a requester, got \
         {named:?} out of {rows:?}"
    );
    assert!(
        named
            .iter()
            .all(|(_, principal)| principal == ACM_PRINCIPAL),
        "case {case:?}: every attributed row names {ACM_PRINCIPAL}, got {named:?}"
    );
}
