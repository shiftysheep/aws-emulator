// SPDX-License-Identifier: CC0-1.0

//! The CERTIFICATE a stage presents to its integration endpoint when that certificate is one
//! Certificate Manager holds, rather than one this service generated.
//!
//! `Stage$clientCertificateId` is "the identifier of a client certificate for an API stage",
//! and a stage presents that certificate "while sending requests to the integration endpoint"
//! (`smithy_query(query="shape", shape="ClientCertificate")`). TWO kinds of certificate can
//! fill that role: one this service GENERATED for the account, addressed by the identifier
//! `GenerateClientCertificate` minted (see [`super::client_certificates`]), and one the
//! account brought into Certificate Manager, addressed by that certificate's own ARN. The
//! second kind is a certificate of ANOTHER service: nothing about it is held here, it is
//! listed by none of this service's client-certificate operations, and every one of those
//! operations answers its own missing-record refusal for the ARN.
//!
//! What this module is, therefore, is the two halves of that second kind:
//!
//! * the PRECONDITION — the certificate has to be one the account holds, and its X.509
//!   extensions have to permit the use a stage puts it to (TLS client authentication), both
//!   of which only the service that holds the certificate can settle, so they are ASKED there
//!   over the in-process transport ([`resolve_stage_certificate`]), exactly as the sibling
//!   [`super::acm_certificate_state`] asks about a custom domain name's certificate;
//! * the RECORD — a stage presenting such a certificate is a resource USING it, which the
//!   holder of the certificate reports (`CertificateDetail$InUseBy`) and protects a delete or
//!   a revoke against, and that holder cannot see this store, so the reference is written in
//!   the one shared directory ([`super::certificate_association_directory`]) keyed by the
//!   STAGE's own ARN ([`record_stage_certificate`], [`release_stage_certificate`]).
//!
//! A child module of [`super`] rather than more of that file: a stage's reference to another
//! service's certificate is one concern, and the generated client certificates of the account
//! are the neighbouring module's.

/// The ARN namespace of the service that HOLDS the certificates: the vendor field a
/// `clientCertificateId` naming one of them carries.
const ACM_VENDOR: &str = "acm";

/// The resource type such an ARN names
/// (`arn:aws:acm:<region>:<account>:certificate/<id>`), so a value naming some other
/// resource of that service is not a certificate at all.
const CERTIFICATE_RESOURCE_TYPE: &str = "certificate";

/// The ACM certificate `value` names, or `None` when it names none.
///
/// This is what tells the two kinds of `clientCertificateId` apart: a value that is a
/// well-formed ARN of the certificate holder naming a certificate is the ACM kind, and
/// EVERY other value — a generated identifier, a malformed ARN, an ARN of another service
/// or of another resource of that one — is resolved against the client certificates of this
/// account.
///
/// Read EXACTLY as the request spelled it, surrounding space included: the member stores the
/// value the caller sent, so a padded value that was read as an ARN here would be reported
/// back padded and would no longer name the certificate the reference was recorded under. A
/// value that is not an ARN as written therefore names no certificate of that service, and is
/// left to the refusal every other value naming no client certificate earns.
pub fn acm_certificate_arn(value: &str) -> Option<&str> {
    if !::service_common::arn::is_resource_arn_of(value, ACM_VENDOR) {
        return None;
    }
    let id = ::service_common::arn::resource_id_of_type(value, CERTIFICATE_RESOURCE_TYPE)?;
    (!id.is_empty()).then_some(value)
}

/// The `BadRequestException` message for a `clientCertificateId` naming a certificate the
/// holder of certificates has no record of.
///
/// A certificate that service answers nothing about is none of the calling account's — one
/// that was deleted, or one that never was — and a stage can only present a certificate of
/// its own account. FIXED TEXT: it carries no part of the request, not the ARN and not the
/// member that named it, which is what keeps it distinguishable from the refusal a value
/// naming no certificate of the ACCOUNT's own earns ([`super::NO_SUCH_CLIENT_CERTIFICATE`]).
pub const CERTIFICATE_NOT_OWNED: &str =
    "Certificate does not exist or is not owned by the caller's account.";

/// The object identifier of the `clientAuth` key purpose (RFC 5280 section 4.2.1.12) — TLS
/// client authentication, which is exactly what a stage presenting a client certificate to
/// its integration endpoint does with it.
const CLIENT_AUTH_OID: &str = "1.3.6.1.5.5.7.3.2";

/// The object identifier of `anyExtendedKeyUsage` (RFC 5280 section 4.2.1.12): a certificate
/// whose Extended Key Usage extension asserts it asserts EVERY key purpose, so it asserts
/// client authentication too.
const ANY_EXTENDED_KEY_USAGE_OID: &str = "2.5.29.37.0";

/// The `ExtendedKeyUsageName` the holder of certificates reports for a certificate that
/// carries NO Extended Key Usage extension at all
/// (`smithy_query(query="shape", shape="com.amazonaws.acm#ExtendedKeyUsageName")`, whose
/// `NONE` value names exactly that absence). Such a certificate asserts no purpose and is
/// restricted to none, which is the "not present" case the rule below admits.
const EXTENDED_KEY_USAGE_ABSENT: &str = "NONE";

/// The `KeyUsageName` that holder reports for a certificate carrying NO Key Usage extension
/// (`smithy_query(query="shape", shape="com.amazonaws.acm#KeyUsageName")`, whose `ANY` value
/// names that absence): its key is restricted to no purpose, so every purpose is open to it.
const KEY_USAGE_ABSENT: &str = "ANY";

/// The `KeyUsageName` values a certificate a stage presents may be used under, either of
/// which satisfies the rule: the handshake is signed with the key (`digitalSignature`) or
/// the session key is derived with it (`keyAgreement`).
const ADMITTED_KEY_USAGES: &[&str] = &["DIGITAL_SIGNATURE", "KEY_AGREEMENT"];

/// How a certificate whose Extended Key Usage extension does not permit client
/// authentication is refused: fixed text stating the purpose the extension must assert, and
/// then the purposes the certificate DOES assert, each as the `{name, identifier}` pair the
/// holder of certificates publishes a purpose as.
fn extended_key_usage_refusal(found: &[(String, String)]) -> String {
    let found = found
        .iter()
        .map(|(name, oid)| format!("{{Name: {name},OID: {oid}}}"))
        .collect::<Vec<String>>()
        .join(", ");
    format!(
        "ACM certificate Extended Key Usage must include clientAuth when present, but found \
         [{found}]."
    )
}

/// How a certificate whose Key Usage extension permits neither use a presented client
/// certificate is put to is refused: fixed text stating the two uses either of which
/// satisfies it, and then the uses the certificate's own extension asserts.
fn key_usage_refusal(found: &[String]) -> String {
    let found = found
        .iter()
        .map(|name| format!("{{Name: {name}}}"))
        .collect::<Vec<String>>()
        .join(", ");
    format!(
        "ACM certificate Key Usage must include digitalSignature or keyAgreement when \
         present, but found [{found}]."
    )
}

/// Resolve the ACM certificate `certificate_arn` a stage would present against the record
/// the service that HOLDS it keeps.
///
/// `Ok(())` for a certificate that account holds whose extensions permit a stage to present
/// it, and for one nothing could be established about — a hop that could not be made, a call
/// nothing served — which refuses nothing, the same reading of silence
/// [`super::acm_certificate_state`] takes. `Err` carries the sentence for the operation's
/// `BadRequestException`, so a stage is never recorded as presenting a certificate the
/// holder of certificates says nothing of.
///
/// What is weighed is WHETHER THE ACCOUNT HOLDS IT and WHAT ITS EXTENSIONS SAY, and not the
/// status the holder keeps it in: those are the conditions this surface's recorded refusals
/// state, and a stage presents the certificate to its own integration endpoint rather than
/// serving it from an endpoint API Gateway brings up, which is the precondition that makes an
/// unissued certificate unusable for a custom domain name
/// ([`super::acm_certificate_state::CERTIFICATE_NOT_ISSUED`]).
///
/// Call it with NO store of this service held: it is a call into another service.
pub async fn resolve_stage_certificate(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    certificate_arn: &str,
) -> Result<(), String> {
    // The certificate's OWN Region, so the question is asked where the certificate lives, and
    // the Region the caller addressed for a value whose ARN names none.
    let region =
        ::service_common::arn::region_of(certificate_arn, ACM_VENDOR).unwrap_or(request_region);
    let Some(client) = super::acm_certificate_state::acm(ctx, region) else {
        ::tracing::warn!(
            "neither the certificate nor the request names a Region label, so the certificate \
             manager cannot be asked"
        );
        return Ok(());
    };
    match client
        .describe_certificate()
        .certificate_arn(certificate_arn)
        .send()
        .await
    {
        Ok(answer) => match answer.certificate() {
            Some(certificate) => admitted(certificate),
            None => Ok(()),
        },
        Err(error) => {
            // A DEFINITE negative: the holder of certificates answered, with a client status,
            // that it holds no record of this one.
            if super::acm_certificate_state::holds_no_record(&error) {
                return Err(CERTIFICATE_NOT_OWNED.to_string());
            }
            // At `warn`: nothing is refused on an answer that establishes nothing, so an
            // emulator where the hop cannot be made admits a certificate AWS would refuse, and
            // that is worth seeing. The ARN is metadata of the request, not a secret.
            ::tracing::warn!(
                certificate = %certificate_arn,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the certificate manager did not report the certificate"
            );
            Ok(())
        }
    }
}

/// Whether the certificate the holder reported may be presented BY A STAGE, as its X.509
/// key-usage extensions state what it may be used for.
///
/// Both rules are "when present": an extension the certificate does not carry restricts its
/// key to nothing, so a certificate carrying neither extension is admitted, while one that
/// DOES declare its purposes has to declare the purpose a presented client certificate
/// serves — client authentication, either named outright or through `anyExtendedKeyUsage` —
/// and one that restricts its key has to permit the use the handshake makes of it.
fn admitted(certificate: &::aws_sdk_acm::types::CertificateDetail) -> Result<(), String> {
    let purposes: Vec<(String, String)> = certificate
        .extended_key_usages()
        .iter()
        .filter_map(|usage| {
            let name = usage.name()?.as_str().to_string();
            (name != EXTENDED_KEY_USAGE_ABSENT)
                .then(|| (name, usage.oid().unwrap_or_default().to_string()))
        })
        .collect();
    if !purposes.is_empty()
        && !purposes
            .iter()
            .any(|(_, oid)| oid == CLIENT_AUTH_OID || oid == ANY_EXTENDED_KEY_USAGE_OID)
    {
        return Err(extended_key_usage_refusal(&purposes));
    }
    let usages: Vec<String> = certificate
        .key_usages()
        .iter()
        .filter_map(|usage| {
            let name = usage.name()?.as_str().to_string();
            (name != KEY_USAGE_ABSENT).then_some(name)
        })
        .collect();
    if !usages.is_empty()
        && !usages
            .iter()
            .any(|name| ADMITTED_KEY_USAGES.contains(&name.as_str()))
    {
        return Err(key_usage_refusal(&usages));
    }
    Ok(())
}

/// How long a stage that stops presenting a certificate stays accounted for as using it: NO
/// time at all.
///
/// What a stage presents is the identifier its own record carries, and the call that changes
/// it — or that removes the stage — changes exactly that record inside the call. There is no
/// endpoint left presenting the certificate afterwards and no work outstanding, so the
/// directory follows the records this store holds, which is the reading the sibling services
/// that associate a certificate by configuration alone take as well.
const RELEASE_IS_IMMEDIATE: ::std::time::Duration = ::std::time::Duration::ZERO;

/// Record in the SHARED directory which ACM certificate the stage `stage_arn` now presents:
/// `certificate_arn` for a stage presenting one, and `None` for a stage presenting a
/// generated client certificate or none at all.
///
/// The entry is REPLACED, so a certificate the stage no longer names cannot survive the
/// call, and a stage presenting nothing holds no entry. Called by every operation that
/// writes a stage's `clientCertificateId`, with no store of this service held.
///
/// Answer nothing where the directory is unreachable: the record is an aid to the service
/// that holds the certificate, never part of this operation's own answer.
pub fn record_stage_certificate<Eng: Send + Sync + 'static>(
    engine: &Eng,
    stage_arn: &str,
    certificate_arn: Option<&str>,
) {
    let Some(directory) = super::certificate_association_directory(engine) else {
        return;
    };
    directory.lock().record_resource(
        stage_arn,
        certificate_arn,
        ::std::time::SystemTime::now(),
        RELEASE_IS_IMMEDIATE,
    );
}

/// Record that the stage `stage_arn` is GONE, so whatever it presented is no longer
/// presented by it: the removal took the record that named the certificate with it.
///
/// A no-op for a stage the directory holds nothing for, so a stage that presented no
/// certificate — and a second delete — is harmless.
pub fn release_stage_certificate<Eng: Send + Sync + 'static>(engine: &Eng, stage_arn: &str) {
    let Some(directory) = super::certificate_association_directory(engine) else {
        return;
    };
    directory.lock().release_resource(
        stage_arn,
        ::std::time::SystemTime::now(),
        RELEASE_IS_IMMEDIATE,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a `clientCertificateId` names an ACM certificate exactly when it is a
    /// well-formed ARN of that service naming a certificate; every other value is resolved
    /// against the account's own generated client certificates.
    #[test]
    fn only_a_certificate_arn_of_the_certificate_holder_names_one() {
        // Rows differ along the FORM of the value: the two resource spellings an ARN writes,
        // surrounding space, a generated identifier, a value that is no ARN, an ARN of
        // another service, another resource of the same service, and an ARN naming no
        // certificate id at all.
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "a certificate ARN",
                "arn:aws:acm:us-east-1:000000000000:certificate/abc-123",
                Some("arn:aws:acm:us-east-1:000000000000:certificate/abc-123"),
            ),
            (
                "the colon resource spelling",
                "arn:aws:acm:eu-west-1:000000000000:certificate:abc-123",
                Some("arn:aws:acm:eu-west-1:000000000000:certificate:abc-123"),
            ),
            (
                "a certificate ARN with surrounding space",
                "  arn:aws:acm:us-east-1:000000000000:certificate/abc-123 ",
                None,
            ),
            ("a generated identifier", "aa11bb", None),
            ("a value that is no ARN", "not-a-certificate", None),
            (
                "an ARN of another service",
                "arn:aws:iam::000000000000:certificate/abc-123",
                None,
            ),
            (
                "another resource of the same service",
                "arn:aws:acm:us-east-1:000000000000:certificate-authority/abc-123",
                None,
            ),
            (
                "an ARN naming no certificate",
                "arn:aws:acm:us-east-1:000000000000:certificate/",
                None,
            ),
        ];
        for (case, value, expected) in rows {
            let read = acm_certificate_arn(value);
            assert_eq!(
                read, *expected,
                "case {case}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: a refusal of a certificate's key usage names the purposes the certificate
    /// itself asserts, each as the pair the holder of certificates publishes it as, after
    /// the fixed sentence stating the rule.
    #[test]
    fn a_key_usage_refusal_names_the_usages_the_certificate_asserts() {
        let one = extended_key_usage_refusal(&[(
            "TLS_WEB_SERVER_AUTHENTICATION".to_string(),
            "1.3.6.1.5.5.7.3.1".to_string(),
        )]);
        assert_eq!(
            one,
            "ACM certificate Extended Key Usage must include clientAuth when present, but \
             found [{Name: TLS_WEB_SERVER_AUTHENTICATION,OID: 1.3.6.1.5.5.7.3.1}].",
            "case one asserted purpose: got {one}"
        );
        let two = extended_key_usage_refusal(&[
            (
                "CODE_SIGNING".to_string(),
                "1.3.6.1.5.5.7.3.3".to_string(),
            ),
            (
                "EMAIL_PROTECTION".to_string(),
                "1.3.6.1.5.5.7.3.4".to_string(),
            ),
        ]);
        assert_eq!(
            two,
            "ACM certificate Extended Key Usage must include clientAuth when present, but \
             found [{Name: CODE_SIGNING,OID: 1.3.6.1.5.5.7.3.3}, {Name: EMAIL_PROTECTION,OID: \
             1.3.6.1.5.5.7.3.4}].",
            "case two asserted purposes: got {two}"
        );
        let usage = key_usage_refusal(&["KEY_ENCIPHERMENT".to_string()]);
        assert_eq!(
            usage,
            "ACM certificate Key Usage must include digitalSignature or keyAgreement when \
             present, but found [{Name: KEY_ENCIPHERMENT}].",
            "case one asserted usage: got {usage}"
        );
    }
}
