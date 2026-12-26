// SPDX-License-Identifier: CC0-1.0

//! `RevokeCertificate` against a certificate a PRIVATE certificate authority issued, end to
//! end over the wire: ACM's `POST /` with `X-Amz-Target: CertificateManager.<Op>` beside ACM
//! Private CA's own `ACMPrivateCA.<Op>`, both mounted on ONE engine exactly as `core/router`
//! assembles them.
//!
//! RULE under test: "Revokes a public ACM certificate" (`RevokeCertificate` doc) — the
//! certificates this operation applies to are the ones ACM's own public authority issued, so
//! a certificate whose `Type` is `PRIVATE` is refused with HTTP 400 `ValidationException` and
//! `Certificate <arn> is not a public certificate.`, whatever else is true of it. Having been
//! exported is what the operation requires of a certificate it DOES apply to, so an exported
//! private certificate — the one a caller is most likely to try to revoke, since its key is
//! outside ACM — is still refused on its type, nothing about it changes, and the export keeps
//! handing out the same material byte for byte. Revocation of such a certificate is the
//! issuing authority's own operation, which keeps the revocation list it would appear on.
//!
//! The rows span what the rule generalises over: the `KeyAlgorithm` the certificate's key
//! pair was minted under, the shape of the names it covers, whether it has been exported at
//! all, and the `RevocationReason` the refused call names.
//!
//! Nothing here asserts on the wall clock: the owed issuance is materialised by moving the
//! instant the emulator itself stored.

use serde_json::{json, Value};

use crate::certificate_lifecycle::{describe, error_code, error_message};
use crate::certificate_validation_state_machine::make_validation_due_now;
use crate::private_ca_certificate_issuance::Emulator;

/// The sentence ACM answers for a certificate that is not a public one: the fixed text with
/// the ARN the request named.
fn expected_not_public_message(arn: &str) -> String {
    format!("Certificate {arn} is not a public certificate.")
}

/// THE RULE: a certificate a private authority issued is refused on its type, and the refusal
/// leaves it exactly as it was.
#[tokio::test]
async fn revoking_a_private_certificate_is_refused_on_its_type() {
    // (case, the KeyAlgorithm, the names the certificate covers, whether it is exported
    // before the revoke, the RevocationReason the refused call names)
    let cases: &[(&str, &str, &[&str], bool, &str)] = &[
        (
            "an exported private certificate on RSA",
            "RSA_2048",
            &["exported.revoke.private.example.com"],
            true,
            "KEY_COMPROMISE",
        ),
        (
            "an exported private certificate covering a wildcard and its apex",
            "EC_prime256v1",
            &[
                "*.wild.revoke.private.example.com",
                "wild.revoke.private.example.com",
            ],
            true,
            "CESSATION_OF_OPERATION",
        ),
        (
            "a private certificate that was never exported",
            "EC_secp384r1",
            &["unexported.revoke.private.example.com"],
            false,
            "UNSPECIFIED",
        ),
    ];

    let emulator = Emulator::new();
    let (ca_arn, _ca_certificate) = emulator
        .active_root_ca("fixture", "revoke-ca.example.com", "GENERAL_PURPOSE")
        .await;

    for (case, key_algorithm, names, export_first, reason) in cases {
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
            (issued["Status"].as_str(), issued["Type"].as_str()),
            (Some("ISSUED"), Some("PRIVATE")),
            "case {case:?}: the fixture must be an issued private certificate, got {issued}"
        );

        // The export, where the row asks for one: the key is outside ACM from here on,
        // which is the one fact `RevokeCertificate` requires of a certificate it applies to.
        let exported_before: Option<Value> = if *export_first {
            let (status, exported) = emulator.export(&arn).await;
            assert_eq!(
                status, 200,
                "case {case:?}: a private certificate exports, got {status} {exported}"
            );
            Some(exported)
        } else {
            None
        };

        let before = describe(&emulator.router, &arn).await;
        let (status, response) = emulator
            .acm(
                "RevokeCertificate",
                &json!({ "CertificateArn": &arn, "RevocationReason": reason }),
            )
            .await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException for a private certificate, got \
             {status} {response}"
        );
        let expected_message = expected_not_public_message(&arn);
        assert_eq!(
            error_message(&response),
            expected_message,
            "case {case:?}: expected the sentence {expected_message:?}, got {response}"
        );

        // Nothing was revoked: the record is what it was, with neither member a revocation
        // writes, and the certificate is still the issued one.
        let after = describe(&emulator.router, &arn).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused revocation must leave the record alone, was {before} \
             and is now {after}"
        );
        assert_eq!(
            (
                after["Status"].as_str(),
                after["RevokedAt"].as_f64(),
                after["RevocationReason"].as_str(),
            ),
            (Some("ISSUED"), None, None),
            "case {case:?}: the certificate stays issued and unrevoked, got {after}"
        );

        // And the export still hands out the same material, byte for byte.
        let (status, exported_again) = emulator.export(&arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the certificate still exports after the refusal, got {status} \
             {exported_again}"
        );
        if let Some(exported_before) = exported_before {
            for member in ["Certificate", "CertificateChain"] {
                assert_eq!(
                    exported_again[member], exported_before[member],
                    "case {case:?}: the refused revocation changed the exported {member}, was \
                     {} and is now {}",
                    exported_before[member], exported_again[member]
                );
            }
        }
    }
}
