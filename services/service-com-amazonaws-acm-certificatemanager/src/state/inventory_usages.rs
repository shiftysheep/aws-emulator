// SPDX-License-Identifier: CC0-1.0

//! The certificates the organization's Certificate inventory holds, and what was OBSERVED
//! about each of them: how one is addressed, and the places it was seen in use.
//!
//! The inventory is "the set of certificates observed in the organization's accounts"
//! (`GetInventoryConfiguration` doc), so it is not a store of its own: the certificates it
//! holds are the ones this emulator's accounts hold
//! ([`ComAmazonawsAcmCertificatemanagerState::certificates`]), and the usages it reports are
//! the references the services that own the REFERENCING resources recorded in the shared
//! certificate association directory
//! ([`::service_common::acm_certificate_associations`]) — the same record
//! `DescribeCertificate` reports as `InUseBy`. Nothing here invents a usage: a certificate
//! has a usage exactly when some other service's resource is holding a reference to it.
//!
//! A certificate is addressed in the inventory by its CONTENT, not by its ARN: the
//! identifier is "an opaque identifier for a certificate in the inventory, 1 to 64 lowercase
//! letters and digits" (`ContentHashIdentifier` doc) — one certificate, whichever account
//! holds it and however many ACM resources were stored from it, is one row of the inventory.
//! [`inventory_identifier`] is that identifier: the SHA-256 digest of the certificate's own
//! DER bytes in lowercase hex, which is a function of the material and of nothing else, so
//! two reads of one certificate address the same row and a re-import under a new ARN does
//! not make a second one.

use super::*;

use crate::ops::types::{InventoryUsage, UsageTarget};

/// The `ResourceNotFoundException` message an inventory read answers when the inventory
/// holds no certificate with the identifier the request named: "It also returns
/// ResourceNotFoundException when the inventory has no certificate with the identifier"
/// (`ListInventoryUsages` doc).
///
/// One sentence in the form every lookup of this service renders
/// ([`certificate_not_found_message`]), with the identifier the request carried as its one
/// variable part — the caller's own value, which is what says WHICH row was not found.
pub fn inventory_certificate_not_found_message(certificate_identifier: &str) -> String {
    format!("Could not find certificate {certificate_identifier} in the inventory.")
}

/// The `ValidationException` message a read of the organization's Certificate inventory
/// refuses a continuation token it cannot resume from with — whatever was wrong with it: a
/// token this service never issued, one it cannot decode, one naming no position in the
/// inventory, or one issued for a different certificate ("a NextToken from a request for a
/// different certificate returns ValidationException", `ListInventoryUsages` doc).
///
/// Two parts. `member` is the input member that carried the token, reported as its
/// JSON-pointer path — a value taken from the request shape, so a token presented in another
/// member names THAT member instead. The sentence after it is fixed for the whole class and
/// carries nothing of the request: no token, id, length or limit, because the token is opaque
/// and a caller cannot repair it — the only remedy is to restart the walk.
///
/// The inventory reads take their continuation token as a plain `String` bounded 1..2048
/// (`smithy_query(query="operation", operation="ListInventoryUsages")`) and report an
/// unusable input member by its path, while the certificate reads of this service bound the
/// same member as the `NextToken` shape (1..10000, with the latin-1 `@pattern`) and state
/// their own sentences for the class ([`INVALID_NEXT_TOKEN_MESSAGE`],
/// [`INVALID_NEXT_TOKEN_RECEIVED`], [`pagination_token_message`]).
pub fn malformed_continuation_token_message(member: &str) -> String {
    format!("/{member}: A continuation token is malformed")
}

/// The identifier the inventory addresses the certificate `certificate_body` holds by: the
/// lowercase hex SHA-256 digest of its DER bytes.
///
/// `None` for a PEM body this cannot read a certificate message out of, which is no
/// certificate to address.
///
/// The digest is taken over the DER the PEM frames — the certificate's own encoding, as it
/// was stored — rather than over the armor around it, so the identifier does not move with
/// the line breaks or the padding of the text a client happened to send.
pub fn inventory_identifier(certificate_body: &str) -> Option<String> {
    use sha2::Digest;

    let (_label, der) = ::x509_cert::der::pem::decode_vec(certificate_body.trim().as_bytes()).ok()?;
    let mut hasher = sha2::Sha256::new();
    hasher.update(&der);
    Some(hex::encode(hasher.finalize()))
}

impl ComAmazonawsAcmCertificatemanagerState {
    /// The stored certificate the inventory identifier `certificate_identifier` addresses,
    /// or `None` when the inventory holds no certificate with it.
    ///
    /// The records are walked in ARN order, so a certificate stored under several ARNs from
    /// the same material — a re-import, one resource per Region — resolves to one row
    /// deterministically, and a record holding no certificate material at all (a request
    /// still waiting on its validation) is in no inventory: nothing has been observed about
    /// a certificate that does not exist yet.
    pub fn certificate_in_inventory(&self, certificate_identifier: &str) -> Option<&Certificate> {
        self.certificates.values().find(|certificate| {
            certificate
                .certificate_body
                .as_deref()
                .and_then(inventory_identifier)
                .is_some_and(|identifier| identifier == certificate_identifier)
        })
    }
}

/// One place a certificate was observed in use, as a response carries it: the row it belongs
/// to, the target it was seen at, and when the service that owns the target last recorded
/// the reference.
///
/// The target's own ARN carries where it lives, so the Region and the account are read off
/// it rather than assumed: an ARN with an empty Region field names "a global resource, such
/// as an Amazon CloudFront distribution" (`InventoryUsage$Region` doc), which reports no
/// Region at all, and an account-less ARN names a resource of the account this emulator
/// answers for, which is the account that holds it.
///
/// `AgentReported` is absent: it is "detail about a usage that a provider reported. Absent
/// for a usage that AWS Certificate Manager (ACM) reports" (`InventoryUsage$AgentReported`
/// doc), and every usage here is one ACM observed itself.
pub fn inventory_usage(
    certificate_identifier: &str,
    target_arn: &str,
    observed_at: SystemTime,
) -> InventoryUsage {
    let fields = ::service_common::arn::parse(target_arn);
    InventoryUsage {
        certificate_identifier: certificate_identifier.to_string(),
        target: UsageTarget::Arn(target_arn.to_string()),
        last_observed_at: to_date_time(observed_at),
        account_id: Some(
            fields
                .map(|arn| arn.account)
                .filter(|account| !account.is_empty())
                .map_or_else(|| ::engine::EMULATOR_ACCOUNT_ID.to_string(), str::to_string),
        ),
        region: fields
            .map(|arn| arn.region)
            .filter(|region| !region.is_empty())
            .map(str::to_string),
        agent_reported: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a usage names where its target lives by reading the target's own ARN — the
    /// Region it carries, absent for a global resource, and the account it carries, which is
    /// this emulator's own account for a resource type whose ARNs name none.
    #[test]
    fn a_usage_reads_its_place_off_the_targets_own_arn() {
        // (case, the target, the account owed, the Region owed). The ARN forms come from the
        // resource types a certificate is presented by: a load balancer (account and Region),
        // an API Gateway custom domain name (an account-less form), an Amazon CloudFront
        // distribution (global, so no Region at all).
        let rows: &[(&str, &str, &str, Option<&str>)] = &[
            (
                "a regional resource of an account",
                "arn:aws:elasticloadbalancing:eu-west-1:123456789012:loadbalancer/app/web/51d",
                "123456789012",
                Some("eu-west-1"),
            ),
            (
                "an account-less regional resource",
                "arn:aws:apigateway:us-west-2::/domainnames/api.example.com",
                ::engine::EMULATOR_ACCOUNT_ID,
                Some("us-west-2"),
            ),
            (
                "a global resource",
                "arn:aws:cloudfront::123456789012:distribution/E2QWRUHAPOMQZL",
                "123456789012",
                None,
            ),
            (
                "a target that is no ARN at all",
                "not-an-arn",
                ::engine::EMULATOR_ACCOUNT_ID,
                None,
            ),
        ];

        let observed_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        for (case, target, account, region) in rows {
            let usage = inventory_usage("abc123", target, observed_at);
            let reported_target = match &usage.target {
                UsageTarget::Arn(arn) => arn.clone(),
                other => panic!("case {case:?}: expected the target named by ARN, got {other:?}"),
            };
            assert_eq!(
                (
                    reported_target.as_str(),
                    usage.certificate_identifier.as_str(),
                    usage.account_id.as_deref(),
                    usage.region.as_deref(),
                    usage.last_observed_at.secs(),
                ),
                (*target, "abc123", Some(*account), *region, 1_700_000_000),
                "case {case:?}: expected the usage to report its target's place, got {usage:?}"
            );
            assert!(
                usage.agent_reported.is_none(),
                "case {case:?}: a usage ACM observed itself carries no provider detail, got \
                 {usage:?}"
            );
        }
    }

    /// RULE: a read of the inventory reports a continuation token it cannot resume from by
    /// the JSON-pointer path of the input member the token arrived in, followed by the one
    /// fixed sentence for the class.
    #[test]
    fn a_malformed_continuation_token_is_reported_by_its_member_path() {
        // (the member, the message owed). The first is the member every inventory read
        // carries its continuation token in
        // (`smithy_query(query="operation", operation="ListInventoryUsages")`); the others
        // are differently named members, so the path is shown to be composed from the member
        // rather than fixed to one spelling. The sentences are spelled out rather than built,
        // so the text itself is part of the check.
        let rows: &[(&str, &str)] = &[
            ("NextToken", "/NextToken: A continuation token is malformed"),
            (
                "ContinuationToken",
                "/ContinuationToken: A continuation token is malformed",
            ),
            ("Marker", "/Marker: A continuation token is malformed"),
        ];
        for (member, owed) in rows {
            let message = malformed_continuation_token_message(member);
            assert_eq!(
                message, *owed,
                "case {member:?}: expected {owed:?}, got {message:?}"
            );
        }
    }

    /// RULE: the identifier a certificate is addressed by in the inventory is a function of
    /// its DER material alone, so the armor around it — the line breaks and the padding of
    /// the text a client sent — does not move it, and material that frames no certificate
    /// addresses nothing.
    #[test]
    fn the_identifier_is_the_digest_of_the_certificate_material() {
        // A certificate's PEM, written by the maintained generator this crate mints
        // certificates with rather than pasted here.
        let key = ::rcgen::KeyPair::generate().expect("a key pair");
        let params = ::rcgen::CertificateParams::new(vec!["identifier.example.com".to_string()])
            .expect("certificate parameters");
        let pem = params.self_signed(&key).expect("a certificate").pem();

        let identifier =
            inventory_identifier(&pem).expect("a PEM certificate has an inventory identifier");
        assert_eq!(
            identifier.len(),
            64,
            "case \"the identifier's form\": expected a 64-character digest, got {identifier:?}"
        );
        assert!(
            identifier
                .chars()
                .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit()),
            "case \"the identifier's form\": expected lowercase letters and digits, got \
             {identifier:?}"
        );

        // (case, the same material as a client might have sent it)
        let same: &[(&str, String)] = &[
            ("trailing whitespace", format!("{pem}\n\n   ")),
            ("leading whitespace", format!("\n  {pem}")),
            ("carriage returns", pem.replace('\n', "\r\n")),
        ];
        for (case, body) in same {
            assert_eq!(
                inventory_identifier(body).as_deref(),
                Some(identifier.as_str()),
                "case {case:?}: expected the same identifier, got {:?}",
                inventory_identifier(body)
            );
        }

        // (case, material that addresses no certificate)
        let none: &[(&str, &str)] = &[
            ("empty material", ""),
            ("text that frames no PEM message", "not a certificate"),
            (
                "a PEM message whose payload is not base64",
                "-----BEGIN CERTIFICATE-----\n!!!\n-----END CERTIFICATE-----\n",
            ),
        ];
        for (case, body) in none {
            assert!(
                inventory_identifier(body).is_none(),
                "case {case:?}: expected no identifier, got {:?}",
                inventory_identifier(body)
            );
        }
    }
}
