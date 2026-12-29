// SPDX-License-Identifier: CC0-1.0

//! Requester attribution is recorded PER ISSUANCE, so a certificate renewed again and again
//! adds one attributed row per reissuance and never attributes the issuance the account
//! itself asked for.
//!
//! RULE under test: a private CA attributes a use of its key to an Amazon Web Services
//! service principal exactly when that service asked it for THAT certificate on its own
//! account; the attribution belongs to the one issuance it was recorded with and is never
//! extended to another use of the same key — not to the CA's own certificate, not to the
//! certificate the account's own `RequestCertificate` produced, and not retroactively when a
//! later managed renewal of that same certificate is attributed.
//!
//! Where [`super::private_ca_renewal_requester`] pins the attribution of ONE renewal, this
//! suite spans the dimension that one leaves open: the COUNT of successive managed renewals
//! of a single certificate. After `n` renewals the report states exactly `n` attributed rows
//! for that certificate — the `n` serials ACM reissued — while the serial the account's own
//! request produced stays unattributed however many times ACM reissues it. The report is read
//! through that suite's own helpers, so both read the column the same way.
//!
//! The attribution is also read twice: building the report is a report on the CA's key, so a
//! second build states the same rows as the first. The CA's own certificate — the one use of
//! its key nobody asked it for — is checked by name, through the template a root CA's own
//! certificate is issued under.
//!
//! Nothing here asserts on the wall clock: every owed transition is reached by moving the
//! instant the emulator itself stored.

use serde_json::{json, Value};

use crate::certificate_lifecycle::describe;
use crate::certificate_validation_state_machine::make_validation_due_now;
use crate::private_ca_certificate_issuance::{Emulator, ROOT_CA_TEMPLATE};
use crate::private_ca_certificate_renewal::{complete_renewals_now, renew};
use crate::private_ca_renewal_requester::{
    audit_rows, reported, row_for, undelimited, ACM_PRINCIPAL, REQUESTED_BY,
};

/// Renew the ACM certificate `arn` once and answer the serial the authority reissued it
/// under, failing the test unless the renewal completes successfully.
async fn renew_once(emulator: &Emulator, case: &str, arn: &str) -> String {
    let (status, response) = renew(emulator, arn).await;
    assert_eq!(
        status, 200,
        "case {case:?}: renewing an eligible certificate must succeed, got {status} {response}"
    );
    complete_renewals_now(&emulator.engine);
    let renewal = describe(&emulator.router, arn).await;
    assert_eq!(
        renewal["RenewalSummary"]["RenewalStatus"].as_str(),
        Some("SUCCESS"),
        "case {case:?}: the renewal must complete, got {renewal}"
    );
    reported(case, &renewal, "Serial")
}

/// THE RULE: every reissuance ACM asks the CA for is attributed to ACM, and nothing else the
/// CA's key signed is — however many times the same certificate is renewed.
#[tokio::test]
async fn each_reissuance_is_attributed_and_the_original_issuance_never_is() {
    // (case, how many times ACM renews the certificate, the name it covers)
    let cases: &[(&str, usize, &str)] = &[
        ("one renewal", 1, "once.renewed.private.example.com"),
        (
            "two successive renewals",
            2,
            "twice.renewed.private.example.com",
        ),
        (
            "three successive renewals",
            3,
            "thrice.renewed.private.example.com",
        ),
    ];

    let emulator = Emulator::new();
    let (ca_arn, _ca_certificate) = emulator
        .active_root_ca(
            "fixture",
            "renewal-attribution-ca.example.com",
            "GENERAL_PURPOSE",
        )
        .await;

    // Every serial the account's own requests produced, and every serial ACM's renewals
    // reissued, so the report can be judged as a whole once every case has run.
    let mut requested: Vec<String> = Vec::new();
    let mut reissued: Vec<String> = Vec::new();

    for (case, renewals, domain_name) in cases {
        let arn = emulator
            .request_certificate(
                case,
                &json!({
                    "DomainName": domain_name,
                    "CertificateAuthorityArn": &ca_arn,
                }),
            )
            .await;
        make_validation_due_now(&emulator.engine);

        let issued = describe(&emulator.router, &arn).await;
        assert_eq!(
            issued["Status"].as_str(),
            Some("ISSUED"),
            "case {case:?}: the private request must be issued first, got {issued}"
        );
        let first_serial = reported(case, &issued, "Serial");

        // The export is what makes the certificate eligible for the renewals below; it is
        // what the record keeps, so one export covers every one of them.
        let (status, exported) = emulator.export(&arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a private certificate exports, got {status} {exported}"
        );

        let mut case_reissued: Vec<String> = Vec::new();
        for round in 1..=*renewals {
            let serial = renew_once(&emulator, case, &arn).await;
            assert_ne!(
                serial, first_serial,
                "case {case:?}: renewal {round} must reissue under its own serial, not the one \
                 the request produced"
            );
            assert!(
                !case_reissued.contains(&serial),
                "case {case:?}: renewal {round} must reissue under a serial of its own, got \
                 {serial:?} among {case_reissued:?}"
            );
            case_reissued.push(serial);
        }

        // Each reissuance names ACM, under an ARN of the issuing CA's own form, and the
        // issuance the ACCOUNT asked for still names nobody after all of them.
        let rows = audit_rows(&emulator, case, &ca_arn);
        for serial in &case_reissued {
            let row = row_for(case, &rows, serial, "reissued");
            assert_eq!(
                row[REQUESTED_BY].as_str(),
                Some(ACM_PRINCIPAL),
                "case {case:?}: the reissued certificate was asked for by {ACM_PRINCIPAL}, got \
                 {row}"
            );
            let expected_arn = format!("{ca_arn}/certificate/{serial}");
            assert_eq!(
                row["certificateArn"].as_str(),
                Some(expected_arn.as_str()),
                "case {case:?}: expected the row to name {expected_arn}, got {row}"
            );
        }
        let request_row = row_for(case, &rows, &first_serial, "requested");
        assert!(
            request_row.get(REQUESTED_BY).is_none(),
            "case {case:?}: a certificate the account asked for names no service, however many \
             times it is renewed, got {request_row}"
        );

        requested.push(first_serial);
        reissued.extend(case_reissued);
    }

    // Over the whole report: the rows naming a principal are EXACTLY the reissued ones, so
    // the CA's own certificate and every requested certificate are attributed to nobody.
    let case = "the whole report";
    let rows = audit_rows(&emulator, case, &ca_arn);
    assert_eq!(
        rows.len(),
        1 + requested.len() + reissued.len(),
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
    let mut expected: Vec<String> = reissued.iter().map(|serial| undelimited(serial)).collect();
    expected.sort();
    assert_eq!(
        stated, expected,
        "case {case:?}: expected only the reissued serials to name a requester, got {named:?} \
         out of {rows:?}"
    );
    assert!(
        named.iter().all(|(_, principal)| principal == ACM_PRINCIPAL),
        "case {case:?}: every attributed row names {ACM_PRINCIPAL}, got {named:?}"
    );

    // The CA's OWN certificate is the one use of its key nobody asked it for, told apart from
    // the end-entity rows by the template a root CA's own certificate is issued under
    // ([`ROOT_CA_TEMPLATE`]): it names no service either, whatever ACM has reissued since.
    let own: Vec<&Value> = rows
        .iter()
        .filter(|row| row["templateArn"].as_str() == Some(ROOT_CA_TEMPLATE))
        .collect();
    assert_eq!(
        own.len(),
        1,
        "case {case:?}: the CA signed its own certificate once, got {own:?} out of {rows:?}"
    );
    assert!(
        own[0].get(REQUESTED_BY).is_none(),
        "case {case:?}: the CA's own certificate names no service, got {:?}",
        own[0]
    );

    // Reading the report is a report on what the CA's key has signed, so a second build
    // states the same rows: no attribution is added, moved or dropped by the read.
    let reread = audit_rows(&emulator, case, &ca_arn);
    assert_eq!(
        reread, rows,
        "case {case:?}: building the report again states the same rows, got {reread:?}"
    );
}
