// SPDX-License-Identifier: CC0-1.0

//! The ARMOUR a generated client certificate is published in.
//!
//! RULE: `ClientCertificate$pemEncodedCertificate` is "the PEM-encoded public key of the
//! client certificate" (`smithy_query(query="shape",shape="ClientCertificate")`) — a property
//! of the API rather than of the host this emulator runs on — and API Gateway writes that
//! armour with CRLF SEPARATORS: every line of the block, the two encapsulation boundaries and
//! each base64 line between them, is separated by `\r\n`, so the text opens with
//! `-----BEGIN CERTIFICATE-----\r\n` and ends at `-----END CERTIFICATE-----` with nothing after
//! it. A client that loads the member into a trust store, pins it by digest, or splits it line
//! by line reads exactly those bytes, so the framing is part of the value and not an incidental
//! rendering.
//!
//! The rows differ along what the rule generalises over: which operation reports the member —
//! the generate that mints it, the single read, the account's collection and the patch that
//! changes the record's description — and which optional members the generate carried, since
//! the armour is the service's own whatever the request said. Several certificates are minted
//! per case as well, so the framing is not a property of one draw.

use serde_json::{json, Value};

use crate::client_certificates::{generated, list_certificates};
use crate::patch_updates::{patch, replace};
use crate::rest_api_lifecycle::{page_items, string_member, Gateway};

/// The PEM encapsulation boundaries an X.509 certificate is published between (RFC 7468
/// section 5).
const PEM_BEGIN: &str = "-----BEGIN CERTIFICATE-----";
const PEM_END: &str = "-----END CERTIFICATE-----";

/// The line ending every line of the published armour is separated by.
const PEM_LINE_ENDING: &str = "\r\n";

/// Assert `pem` is framed the way the rule states: one block, opened and closed by the
/// boundaries, every line separated by CRLF, no bare LF anywhere between them and no separator
/// past the end boundary.
fn assert_crlf_framed(case: &str, pem: &str) {
    assert!(
        pem.starts_with(&format!("{PEM_BEGIN}{PEM_LINE_ENDING}")),
        "case {case:?}: expected the armour to open with {PEM_BEGIN:?} and a CRLF, got {pem:?}"
    );
    assert!(
        pem.ends_with(PEM_END),
        "case {case:?}: expected the armour to end at {PEM_END:?} with no separator after it, \
         got {pem:?}"
    );
    assert_eq!(
        (pem.matches(PEM_BEGIN).count(), pem.matches(PEM_END).count()),
        (1, 1),
        "case {case:?}: expected a single certificate block, got {pem:?}"
    );
    // Every LF is the second half of a CRLF: no line of the block is separated by a bare one.
    assert_eq!(
        pem.matches('\n').count(),
        pem.matches(PEM_LINE_ENDING).count(),
        "case {case:?}: expected every line separated by a CRLF, got {pem:?}"
    );
    // And the lines the framing cuts the block into are the boundaries and base64 lines of at
    // most the 64 characters RFC 7468 section 2 allows, so the ending really separates lines.
    let lines: Vec<&str> = pem.trim_end_matches(PEM_LINE_ENDING).split(PEM_LINE_ENDING).collect();
    assert!(
        lines.len() > 2
            && lines
                .iter()
                .all(|line| !line.is_empty() && line.chars().count() <= 64),
        "case {case:?}: expected boundary and base64 lines of at most 64 characters, got {lines:?}"
    );
}

/// One row: a case name and the body `GenerateClientCertificate` is called with.
fn rows() -> Vec<(&'static str, Value)> {
    vec![
        ("a generate carrying nothing at all", json!({})),
        (
            "a generate carrying a description",
            json!({ "description": "the armour of a pinned backend certificate" }),
        ),
        (
            "a generate carrying tags as well",
            json!({ "description": "tagged", "tags": { "team": "payments" } }),
        ),
    ]
}

/// RULE: every operation that reports `pemEncodedCertificate` reports it in the CRLF-framed
/// armour this service writes.
#[tokio::test]
async fn every_reading_of_a_generated_certificate_is_crlf_framed() {
    for (case, request) in rows() {
        let gateway = Gateway::new();
        // Two certificates per row: the framing is the service's, not one draw's.
        let mut minted = Vec::new();
        for draw in 0..2 {
            let body = generated(&gateway, case, request.clone()).await;
            let case = format!("{case} (draw {draw}) as GenerateClientCertificate answered it");
            assert_crlf_framed(&case, &string_member(&body, "pemEncodedCertificate", &case));
            minted.push(string_member(&body, "clientCertificateId", &case));
        }

        for id in &minted {
            // The single read of the record.
            let read = gateway
                .call("GET", &format!("/clientcertificates/{id}"), None)
                .await;
            let case = format!("{case} as GetClientCertificate answered it");
            assert_eq!(
                read.status, 200,
                "case {case:?}: expected 200, got {} with {:?}",
                read.status, read.body
            );
            assert_crlf_framed(
                &case,
                &string_member(&read.body, "pemEncodedCertificate", &case),
            );

            // And the patch that changes the record's one writable member, which answers the
            // record it left behind.
            let patched = patch(
                &gateway,
                &format!("/clientcertificates/{id}"),
                vec![replace("/description", "renamed")],
            )
            .await;
            let case = format!("{case} as UpdateClientCertificate answered it");
            assert_eq!(
                patched.status, 200,
                "case {case:?}: expected 200, got {} with {:?}",
                patched.status, patched.body
            );
            assert_crlf_framed(
                &case,
                &string_member(&patched.body, "pemEncodedCertificate", &case),
            );
        }

        // The account's collection reports the same armour for every record it carries.
        let listed = list_certificates(&gateway, "").await;
        let case = format!("{case} as GetClientCertificates answered it");
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected 200, got {} with {:?}",
            listed.status, listed.body
        );
        let items = page_items(&listed.body, &case);
        assert_eq!(
            items.len(),
            minted.len(),
            "case {case:?}: expected the collection to carry every minted certificate, got {:?}",
            listed.body
        );
        for item in items {
            assert_crlf_framed(&case, &string_member(&item, "pemEncodedCertificate", &case));
        }
    }
}
