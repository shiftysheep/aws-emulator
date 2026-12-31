// SPDX-License-Identifier: CC0-1.0

//! The `ClientCertificate` records of the account: the MATERIAL one carries, the window it
//! is valid for, the order the collection is listed in, and the reference a `Stage` holds
//! on one.
//!
//! A client certificate is "a client certificate used to configure client-side SSL
//! authentication while sending requests to the integration endpoint"
//! (`smithy_query(query="shape", shape="ClientCertificate")`), and API Gateway is what
//! GENERATES it: the caller supplies no key material, so the certificate a record reports
//! is issued here and the private half is the service's — it is never stored and no
//! operation of this service reports it.
//!
//! A child module of [`super`] rather than more of that file: the record's material and
//! its validity window are one concern, and keeping them together leaves the state module
//! itself to the records of the other resources.

use super::{ComAmazonawsApigatewayBackplanecontrolserviceState, StageEntry};

/// How long a generated client certificate is valid for.
///
/// API Gateway's own documentation for the certificates it generates: "The generated
/// certificates are valid for 365 days" — so the record's `expirationDate` is its
/// `createdDate` plus this span, and the issued material bears the same window.
pub const CLIENT_CERTIFICATE_VALIDITY: ::std::time::Duration =
    ::std::time::Duration::from_secs(365 * 24 * 60 * 60);

/// The most client certificates this emulator stores for one account, at API Gateway's
/// published per-account-per-Region quota for client certificates (60), which is what
/// `GenerateClientCertificate` answers its modelled `LimitExceededException` past.
pub const MAX_CLIENT_CERTIFICATES: usize = 60;

/// When a client certificate created at `created_date` expires: that instant plus
/// [`CLIENT_CERTIFICATE_VALIDITY`], at the whole-second resolution this surface reports a
/// timestamp in (see [`super::now`]).
pub fn client_certificate_expiration(
    created_date: ::aws_smithy_types::DateTime,
) -> ::aws_smithy_types::DateTime {
    let validity = i64::try_from(CLIENT_CERTIFICATE_VALIDITY.as_secs()).unwrap_or(0);
    ::aws_smithy_types::DateTime::from_secs(created_date.secs().saturating_add(validity))
}

/// The key pair one generated client certificate certifies: a 2048-bit RSA pair, the key
/// family and size API Gateway issues a client certificate over — so a client that reads the
/// certificate's algorithm, or embeds it in a backend configuration, sees the kind of
/// certificate the service issues rather than whatever a generator's default happens to be.
///
/// Minted through the provider this tree already generates key material with and handed to
/// the certificate generator as the PKCS#8 it reads a key from, so the certificate certifies
/// THIS pair rather than one the generator minted for itself.
///
/// CPU work whose cost the CALLER places: searching for RSA primes takes orders of magnitude
/// longer than generating an elliptic-curve key, so it is called BEFORE the store is locked
/// and from the blocking pool rather than from an async worker
/// (`crate::ops::generate_client_certificate`) — no other request of this service waits on the
/// store while a pair is minted, and nothing on the runtime waits on the prime search.
///
/// `None` when no pair could be minted or the generator cannot read it, which leaves the
/// certificate unissued rather than issued over a key that is not this record's.
pub fn mint_client_certificate_key_pair() -> Option<::rcgen::KeyPair> {
    let pair =
        ::aws_lc_rs::signature::RsaKeyPair::generate(::aws_lc_rs::rsa::KeySize::Rsa2048).ok()?;
    let pkcs8: ::aws_lc_rs::encoding::Pkcs8V1Der =
        ::aws_lc_rs::encoding::AsDer::as_der(&pair).ok()?;
    let pkcs8_pem = encode_pem(PRIVATE_KEY_PEM_TAG, pkcs8.as_ref());
    ::rcgen::KeyPair::from_pkcs8_pem_and_sign_algo(&pkcs8_pem, &::rcgen::PKCS_RSA_SHA256).ok()
}

/// The certificate `GenerateClientCertificate` issues for the record `client_certificate_id`
/// over `key_pair`, PEM-encoded, valid over the record's own window.
///
/// A REAL self-signed X.509 certificate, issued through the maintained generator this tree
/// already uses for certificate material, so what the member carries is a certificate a
/// client can parse and present rather than text in the shape of one. It certifies the pair
/// [`mint_client_certificate_key_pair`] minted and is signed with it, which is what makes the
/// certificate's algorithm `sha256WithRSAEncryption` over a 2048-bit RSA key. The record is
/// named in the subject's common name — an integration endpoint identifies the caller by the
/// certificate's subject — and no subject alternative name is set, because the certificate
/// authenticates an API Gateway stage rather than a host. Its serial number is drawn for it
/// ([`drawn_serial_number`]), so no two issued certificates share one.
///
/// It is issued as what it IS: an END-ENTITY certificate whose declared purpose is CLIENT
/// authentication. The member is "the PEM-encoded public key of the client certificate, which
/// can be used to configure certificate authentication in the integration endpoint", so the
/// backend installs this certificate and then admits a TLS handshake that presents the
/// matching key — and a server configured for client authentication rejects a presented
/// certificate whose extensions do not permit that use. The certificate therefore carries the
/// extensions that say exactly that and no more: it certifies no other certificate
/// (`basicConstraints` CA:FALSE, RFC 5280 section 4.2.1.9), its key is constrained to the uses
/// a client certificate is presented under ([`CLIENT_CERTIFICATE_KEY_USAGES`], section
/// 4.2.1.3) and TLS client authentication is the purpose it declares (`extendedKeyUsage`
/// `id-kp-clientAuth`, section 4.2.1.12).
///
/// The validity the material bears is the RECORD's own window: `not_before` is the instant
/// `created_date` names and `not_after` the instant `expiration_date` names, to the second,
/// rather than a bound rounded to the day either falls on. The two timestamps the same
/// response reports are what a client installing the certificate reads its lifetime from, so
/// a certificate whose `notBefore` sat earlier than its `createdDate` would be valid before
/// the record it belongs to existed.
///
/// The DER the generator produced is wrapped in the PEM container itself
/// ([`CERTIFICATE_PEM_TAG`], [`PEM_LINE_ENDING`]) rather than through the generator's own
/// convenience encoder, which picks its line ending from the host it was compiled for: what
/// `ClientCertificate$pemEncodedCertificate` carries is a property of the API, not of the
/// machine the emulator runs on — the armour is framed with the one ending the service writes.
///
/// The private half is generated here and dropped: API Gateway keeps it ("the generated
/// certificate's private key is managed by API Gateway"), and the `ClientCertificate` shape
/// declares no member for it, so nothing this service stores or reports can present it.
///
/// `None` when the material does not issue, which a caller is told about rather than being
/// handed a record with no certificate in it.
pub fn mint_client_certificate_pem(
    key_pair: &::rcgen::KeyPair,
    client_certificate_id: &str,
    created_date: ::aws_smithy_types::DateTime,
    expiration_date: ::aws_smithy_types::DateTime,
) -> Option<String> {
    let not_before = certificate_instant(created_date)?;
    let not_after = certificate_instant(expiration_date)?;
    let mut params = ::rcgen::CertificateParams::new(Vec::<String>::new()).ok()?;
    let mut subject = ::rcgen::DistinguishedName::new();
    subject.push(::rcgen::DnType::CommonName, client_certificate_id);
    params.distinguished_name = subject;
    params.not_before = not_before;
    params.not_after = not_after;
    params.serial_number = Some(drawn_serial_number());
    // What the certificate is FOR, stated in the certificate (see the doc comment above): an
    // end entity that certifies nothing else, a key restricted to the uses a presented client
    // certificate is put to, and TLS client authentication as its extended purpose.
    params.is_ca = ::rcgen::IsCa::ExplicitNoCa;
    params.key_usages = CLIENT_CERTIFICATE_KEY_USAGES.to_vec();
    params.extended_key_usages = vec![::rcgen::ExtendedKeyUsagePurpose::ClientAuth];
    let issued = params.self_signed(key_pair).ok()?;
    Some(published_pem(&encode_pem(
        CERTIFICATE_PEM_TAG,
        issued.der().as_ref(),
    )))
}

/// The armour of a PUBLISHED certificate, as the surface carries it: the encapsulation
/// boundaries and the base64 lines between them, SEPARATED by [`PEM_LINE_ENDING`] and ending
/// AT the end boundary.
///
/// The ending is a line SEPARATOR here and not a line terminator: the document a reported
/// `ClientCertificate$pemEncodedCertificate` carries ends with the last character of
/// `-----END CERTIFICATE-----` and nothing after it, so a client that compares the member byte
/// for byte, digests it to pin the certificate, or concatenates it into a truststore bundle
/// reads exactly the bytes the service hands out. The coder for the format writes a terminator
/// after every line including the last (RFC 7468 section 2 has the boundary followed by a line
/// break), so that ONE terminator is taken off the published document here — the one place the
/// material is produced. Exactly one: a coder that wrote another would leave a blank line in
/// the block rather than have it silently absorbed.
fn published_pem(encoded: &str) -> String {
    encoded
        .strip_suffix(PEM_LINE_ENDING_TEXT)
        .unwrap_or(encoded)
        .to_string()
}

/// What the key of a generated client certificate may be used for, as its `keyUsage`
/// extension states it (RFC 5280 section 4.2.1.3).
///
/// The two bits a certificate presented in a TLS client handshake is put to: the client SIGNS
/// the handshake transcript with the private half (`digitalSignature`), and the key is used to
/// establish the session key where the negotiated suite transports it under the certified
/// public key (`keyEncipherment`). Nothing else is asserted — the certificate signs no
/// certificate and no revocation list, which is what [`::rcgen::IsCa::ExplicitNoCa`] beside it
/// says of the same certificate.
const CLIENT_CERTIFICATE_KEY_USAGES: &[::rcgen::KeyUsagePurpose] = &[
    ::rcgen::KeyUsagePurpose::DigitalSignature,
    ::rcgen::KeyUsagePurpose::KeyEncipherment,
];

/// How many octets the serial number of a generated certificate carries: the most an X.509
/// serial number may be — "conforming CAs MUST NOT use serialNumber values longer than 20
/// octets" (RFC 5280 section 4.1.2.2).
const CERTIFICATE_SERIAL_OCTETS: usize = 20;

/// The serial number one issued certificate is identified by, drawn independently.
///
/// "The serial number MUST be a unique positive integer assigned by the CA to each
/// certificate" (RFC 5280 section 4.1.2.2), so it is DRAWN for the certificate the way this
/// control plane draws an identifier it assigns ([`super::drawn_id`]) rather than left to the
/// generator's default, which derives one from the key being certified — two certificates
/// over one key would then carry one serial, and the serial is what a backend's revocation
/// list and audit trail name a certificate by.
///
/// POSITIVE and at the full width: the leading bit is cleared, because the value is written
/// as a two's-complement integer, and the leading octet is made non-zero so the integer is
/// not a shorter one with a padding octet in front of it.
fn drawn_serial_number() -> ::rcgen::SerialNumber {
    use ::rand::Rng as _;

    let mut octets = [0_u8; CERTIFICATE_SERIAL_OCTETS];
    ::rand::rng().fill(&mut octets[..]);
    octets[0] = (octets[0] | 0x01) & 0x7f;
    ::rcgen::SerialNumber::from_slice(&octets)
}

/// `der` in the PEM container under `tag`: the encapsulation boundaries, the base64 body
/// between them and [`PEM_LINE_ENDING`] after every line, written by the maintained coder for
/// the format.
fn encode_pem(tag: &str, der: &[u8]) -> String {
    ::pem::encode_config(
        &::pem::Pem::new(tag, der.to_vec()),
        ::pem::EncodeConfig::new().set_line_ending(PEM_LINE_ENDING),
    )
}

/// The PEM label a certificate is encapsulated under, which is what makes the text open with
/// `-----BEGIN CERTIFICATE-----` and close with the matching end line.
const CERTIFICATE_PEM_TAG: &str = "CERTIFICATE";

/// The PEM label a PKCS#8 `PrivateKeyInfo` is encapsulated under (RFC 7468 section 10), which
/// is the framing the certificate generator reads a key pair from. It frames the key this
/// process holds for one signature and never leaves it: no operation of this service reports
/// a private key.
const PRIVATE_KEY_PEM_TAG: &str = "PRIVATE KEY";

/// The line ending a generated certificate's PEM is written with: `CRLF`, the ending that
/// SEPARATES the lines of a reported `ClientCertificate$pemEncodedCertificate` — the two
/// encapsulation boundaries and every base64 line between them — so the text begins with
/// `-----BEGIN CERTIFICATE-----\r\n` and ends at the end boundary ([`published_pem`]), the form
/// API Gateway publishes a generated client certificate's material in (RFC 7468 section 2
/// admits either ending, and this is the one the service writes). A client that parses the
/// member byte for byte, or digests it to pin the certificate, reads the same bytes the service
/// hands out rather than an armour of the host this emulator was compiled for.
const PEM_LINE_ENDING: ::pem::LineEnding = ::pem::LineEnding::CRLF;

/// [`PEM_LINE_ENDING`] as the text it writes, which is what separates the lines of the
/// published document and what [`published_pem`] takes off its end.
const PEM_LINE_ENDING_TEXT: &str = "\r\n";

/// What `GenerateClientCertificate` answers when [`mint_client_certificate_pem`] issues no
/// material.
///
/// Its own refusal rather than [`super::state_unavailable`]'s, which states a condition
/// that is not this one: the store is reachable, the generator is what did not produce a
/// certificate. Like that sibling it is the scaffold channel's non-retryable signal rather
/// than a 5xx server fault — this operation models no server error, and nothing a caller
/// could change about the request would make the next attempt issue one.
pub fn client_certificate_not_issued<E>() -> crate::scaffolded::Scaffolded<E> {
    crate::scaffolded::Scaffolded::NotImplemented(crate::scaffolded::NotImplemented {
        message: "this emulator could not generate a client certificate's material"
            .to_string(),
    })
}

/// `at` as the date-time the certificate generator states a validity bound in — the same
/// instant, at the whole-second resolution this surface reports a timestamp in (see
/// [`super::now`]), so a bound the material bears is the one the record reports and not the
/// start of the day it falls on.
///
/// `None` for an instant outside the range that type represents, which leaves the
/// certificate unissued rather than issued over a window that is not the record's.
fn certificate_instant(at: ::aws_smithy_types::DateTime) -> Option<::time::OffsetDateTime> {
    ::time::OffsetDateTime::from_unix_timestamp(at.secs()).ok()
}

/// The `BadRequestException` message for a client certificate a `Stage` still names in its
/// `clientCertificateId`, which is what `DeleteClientCertificate` refuses while the
/// reference stands (see
/// [`ComAmazonawsApigatewayBackplanecontrolserviceState::stage_referencing_client_certificate`]).
///
/// API Gateway words this condition as ONE sentence whose fixed text states that the
/// certificate cannot be deleted and that a stage references it — `Cannot delete client
/// certificate. Certificate ID '`…`', is referenced in stage `…`.`, the comma and the
/// closing period included — with the certificate's own id and the NAME of the referencing
/// stage as its only variable parts. The error class is the one this surface answers a
/// delete blocked by a stored reference with, as `DeleteVpcLink` and `DeleteStage` answer
/// their own standing references.
pub fn client_certificate_in_use(client_certificate_id: &str, stage_name: &str) -> String {
    format!(
        "Cannot delete client certificate. Certificate ID '{client_certificate_id}', is \
         referenced in stage {stage_name}."
    )
}

impl ComAmazonawsApigatewayBackplanecontrolserviceState {
    /// The ids of every stored client certificate in creation order, the stable sequence
    /// [`super::page_of`] cuts a `GetClientCertificates` page out of.
    ///
    /// The rank is fixed when each certificate is generated, with the certificate's own id
    /// breaking a tie, so nothing a caller can change moves a certificate in the
    /// collection: describing one, or patching its description, leaves it where it was, and
    /// the `position` cursor a page handed back keeps naming the same point in the sequence.
    pub fn client_certificate_ids_in_creation_order(&self) -> Vec<String> {
        let mut ordered: Vec<&super::ClientCertificateEntry> =
            self.client_certificates.values().collect();
        // Compared by reference rather than through a cloned sort key: the order is the
        // same, and the ids are cloned once, for the answer.
        ordered.sort_by(|left, right| {
            (left.sequence, left.id.as_str()).cmp(&(right.sequence, right.id.as_str()))
        });
        ordered
            .into_iter()
            .map(|certificate| certificate.id.clone())
            .collect()
    }

    /// The NAME of the stage that still presents the client certificate
    /// `client_certificate_id`, or `None` when no stage does.
    ///
    /// A `Stage` names "the identifier of a client certificate for an API stage"
    /// (`Stage$clientCertificateId`), so a stage carrying that identifier is a REFERENCE to
    /// the certificate — the same kind of reference
    /// [`ComAmazonawsApigatewayBackplanecontrolserviceState::integration_referencing_vpc_link`]
    /// finds for a VPC link. A client certificate belongs to the ACCOUNT rather than to one
    /// API, so the walk covers every stored API; both walks are in key order, so a refusal
    /// NAMES the same stage on every call for one set of records.
    pub fn stage_referencing_client_certificate(
        &self,
        client_certificate_id: &str,
    ) -> Option<String> {
        self.rest_apis.values().find_map(|api| {
            api.stages
                .values()
                .find(|stage: &&StageEntry| {
                    stage.client_certificate_id.as_deref() == Some(client_certificate_id)
                })
                .map(|stage| stage.stage_name.clone())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use ::x509_cert::der::Decode as _;

    /// The certificate inside one PEM block, parsed by a real X.509 reader — what a client
    /// that installs the member on its backend reads out of it.
    fn parsed(pem: &str) -> ::x509_cert::Certificate {
        let block = ::pem::parse(pem).expect("the member is one PEM block");
        ::x509_cert::Certificate::from_der(block.contents()).expect("an X.509 certificate")
    }

    /// RULE: the certificate a record carries bears the RECORD's own window — its `notBefore`
    /// is the instant that record's `createdDate` names and its `notAfter` the instant its
    /// `expirationDate` names, to the second — and names the record in its subject.
    #[test]
    fn the_issued_material_bears_the_records_own_window_to_the_second() {
        // One pair for the whole table: what the window is stamped with is independent of the
        // key the certificate certifies, and minting an RSA pair is the expensive step.
        let key_pair = mint_client_certificate_key_pair().expect("a key pair");

        // Rows differ along WHERE in the day the record was created and how the bound is
        // encoded: midnight exactly, one second past it, a second before midnight, the middle
        // of a day, and a window past 2049 — the year X.509 switches a validity bound from a
        // `UTCTime` to a `GeneralizedTime`, so both encodings are driven.
        let rows: &[(&str, i64)] = &[
            ("created at midnight exactly", 1_797_033_600),
            ("created one second past midnight", 1_797_033_601),
            ("created one second before midnight", 1_797_119_999),
            ("created in the middle of the day", 1_797_077_412),
            ("a window encoded past 2049", 2_524_608_000),
        ];
        for (case, created) in rows {
            let created_date = ::aws_smithy_types::DateTime::from_secs(*created);
            let expiration_date = client_certificate_expiration(created_date);
            let id = format!("cc{created}");
            let pem = mint_client_certificate_pem(&key_pair, &id, created_date, expiration_date)
                .unwrap_or_else(|| panic!("case {case}: the material must issue"));
            let certificate = parsed(&pem);
            let window = &certificate.tbs_certificate.validity;
            let bounds = (
                i64::try_from(window.not_before.to_unix_duration().as_secs()).unwrap_or(-1),
                i64::try_from(window.not_after.to_unix_duration().as_secs()).unwrap_or(-1),
            );
            assert_eq!(
                bounds,
                (created_date.secs(), expiration_date.secs()),
                "case {case}: expected the record's own window, got {bounds:?}"
            );
            assert!(
                certificate
                    .tbs_certificate
                    .subject
                    .to_string()
                    .contains(&id),
                "case {case}: expected the record named in the subject, got {:?}",
                certificate.tbs_certificate.subject.to_string()
            );
        }
    }

    /// The object identifiers of the extensions an issued client certificate states its own
    /// use in (RFC 5280 sections 4.2.1.3, 4.2.1.9 and 4.2.1.12), and of the purpose the
    /// extended one declares (section 4.2.1.12, `id-kp-clientAuth`).
    const KEY_USAGE_OID: &str = "2.5.29.15";
    const BASIC_CONSTRAINTS_OID: &str = "2.5.29.19";
    const EXTENDED_KEY_USAGE_OID: &str = "2.5.29.37";
    const CLIENT_AUTH_OID: &str = "1.3.6.1.5.5.7.3.2";

    /// The extension of `certificate` under `oid`, or `None` where it carries none.
    fn extension<'a>(
        certificate: &'a ::x509_cert::Certificate,
        oid: &str,
    ) -> Option<&'a ::x509_cert::ext::Extension> {
        certificate
            .tbs_certificate
            .extensions
            .as_ref()?
            .iter()
            .find(|extension| extension.extn_id.to_string() == oid)
    }

    /// RULE: a certificate issued to authenticate a CLIENT states that use in the certificate
    /// — it certifies nothing else (`basicConstraints` CA:FALSE), its key carries the usages a
    /// presented client certificate is put to, and TLS client authentication is the purpose its
    /// `extendedKeyUsage` declares — so a backend configured for client authentication admits
    /// the handshake that presents it.
    #[test]
    fn the_issued_material_states_the_client_authentication_it_is_issued_for() {
        let key_pair = mint_client_certificate_key_pair().expect("a key pair");
        let created_date = ::aws_smithy_types::DateTime::from_secs(1_797_077_412);
        let expiration_date = client_certificate_expiration(created_date);

        // Rows differ along the record the certificate is issued for — the shortest and the
        // longest id this control plane mints, and a second issue for the same record — because
        // what the certificate is FOR is the same for every record it is issued to.
        for (case, id) in [
            ("a record of the minted id width", "aa11bb"),
            ("another record", "zz99yy"),
            ("the same record issued again", "aa11bb"),
        ] {
            let pem = mint_client_certificate_pem(&key_pair, id, created_date, expiration_date)
                .unwrap_or_else(|| panic!("case {case}: the material must issue"));
            let certificate = parsed(&pem);

            let constraints = extension(&certificate, BASIC_CONSTRAINTS_OID)
                .unwrap_or_else(|| panic!("case {case}: expected a basicConstraints extension"));
            let constraints = ::x509_cert::ext::pkix::BasicConstraints::from_der(
                constraints.extn_value.as_bytes(),
            )
            .unwrap_or_else(|error| panic!("case {case}: expected basicConstraints, got {error}"));
            assert!(
                !constraints.ca,
                "case {case}: expected an end-entity certificate (CA:FALSE), got ca={}",
                constraints.ca
            );

            let usage = extension(&certificate, KEY_USAGE_OID)
                .unwrap_or_else(|| panic!("case {case}: expected a keyUsage extension"));
            let usage =
                ::x509_cert::ext::pkix::KeyUsage::from_der(usage.extn_value.as_bytes())
                    .unwrap_or_else(|error| {
                        panic!("case {case}: expected a keyUsage, got {error}")
                    });
            for (purpose, asserted) in [
                ("digitalSignature", usage.digital_signature()),
                ("keyEncipherment", usage.key_encipherment()),
            ] {
                assert!(
                    asserted,
                    "case {case}: expected the key usable for {purpose}, got {usage:?}"
                );
            }
            for (purpose, asserted) in [
                ("keyCertSign", usage.key_cert_sign()),
                ("cRLSign", usage.crl_sign()),
            ] {
                assert!(
                    !asserted,
                    "case {case}: expected a key asserting no {purpose}, got {usage:?}"
                );
            }

            let extended = extension(&certificate, EXTENDED_KEY_USAGE_OID).unwrap_or_else(|| {
                panic!("case {case}: expected an extendedKeyUsage extension")
            });
            let extended = ::x509_cert::ext::pkix::ExtendedKeyUsage::from_der(
                extended.extn_value.as_bytes(),
            )
            .unwrap_or_else(|error| {
                panic!("case {case}: expected an extendedKeyUsage, got {error}")
            });
            let purposes: Vec<String> = extended.0.iter().map(|oid| oid.to_string()).collect();
            assert_eq!(
                purposes,
                vec![CLIENT_AUTH_OID.to_string()],
                "case {case}: expected TLS client authentication as the only declared purpose, \
                 got {purposes:?}"
            );
        }
    }

    /// The PEM encapsulation boundaries a certificate's armour opens and closes with (RFC 7468
    /// section 5), and the line ending that SEPARATES the lines between them.
    const PEM_BEGIN_LINE: &str = "-----BEGIN CERTIFICATE-----";
    const PEM_END_LINE: &str = "-----END CERTIFICATE-----";
    const PUBLISHED_LINE_ENDING: &str = "\r\n";

    /// RULE: the PEM document a client certificate's material is published in separates its lines
    /// — the two encapsulation boundaries and each base64 line between them — with CRLF and ENDS
    /// at the end boundary, carrying no separator past it, whatever material the block carries;
    /// the framing is a property of the surface rather than of the certificate or of the host,
    /// and only the base64 body is per-certificate.
    ///
    /// Here at the MINT, which is where the ending is chosen ([`PEM_LINE_ENDING`]) and the only
    /// place the member is produced: the shape of the published block, line by line, is asserted
    /// over the wire by the suite that reads the member back out of every operation reporting it
    /// (`tests/all/client_certificate_pem_framing.rs`), so this case asserts the ending and that
    /// the block it frames still carries this record's certificate, and leaves the rest to it.
    #[test]
    fn the_published_armour_is_crlf_framed_whatever_it_carries() {
        // One pair for the whole table, for the reason the sibling table above gives.
        let key_pair = mint_client_certificate_key_pair().expect("a key pair");

        // Rows differ along what the armour WRAPS, the only per-certificate part of the document:
        // the width of the record named in the subject, which lengthens the encoded certificate
        // and so the number of base64 lines, and a window encoded past 2049 — the year X.509
        // switches a validity bound from a `UTCTime` to a `GeneralizedTime`, which changes the
        // length again.
        let rows: &[(&str, &str, i64)] = &[
            ("a record of the minted id width", "aa11bb", 1_797_077_412),
            ("a longer record name", "aa11bb-cc22dd-ee33ff-gg44hh", 1_797_077_412),
            ("a window encoded past 2049", "zz99yy", 2_524_608_000),
        ];
        for (case, id, created) in rows {
            let created_date = ::aws_smithy_types::DateTime::from_secs(*created);
            let expiration_date = client_certificate_expiration(created_date);
            let pem = mint_client_certificate_pem(&key_pair, id, created_date, expiration_date)
                .unwrap_or_else(|| panic!("case {case}: the material must issue"));
            assert!(
                pem.starts_with(&format!("{PEM_BEGIN_LINE}{PUBLISHED_LINE_ENDING}")),
                "case {case}: expected the armour to open with {PEM_BEGIN_LINE:?} and a CRLF, \
                 got {pem:?}"
            );
            // Every LF of the document is the second half of a CRLF: no line of the block — and
            // the block is several, since the base64 body is wrapped — is separated by a bare
            // one.
            assert_eq!(
                pem.matches('\n').count(),
                pem.matches(PUBLISHED_LINE_ENDING).count(),
                "case {case}: expected every line separated by a CRLF, got {pem:?}"
            );
            // And the document ends AT the end boundary: the separator stands between lines, so
            // there is none past the last one.
            assert!(
                pem.ends_with(PEM_END_LINE),
                "case {case}: expected the armour to end at {PEM_END_LINE:?} with no separator \
                 after it, got {pem:?}"
            );
            // The framing is only framing: what sits between the boundaries is this record's own
            // certificate, which a real X.509 reader parses back out of the block.
            let certificate = parsed(&pem);
            assert!(
                certificate
                    .tbs_certificate
                    .subject
                    .to_string()
                    .contains(*id),
                "case {case}: expected the wrapped certificate to name the record, got {:?}",
                certificate.tbs_certificate.subject.to_string()
            );
        }
    }

    /// RULE: a certificate is minted PER record, so two records never carry one document —
    /// each bears its own serial number and its own subject.
    #[test]
    fn every_record_carries_its_own_certificate() {
        let key_pair = mint_client_certificate_key_pair().expect("a key pair");
        let created_date = ::aws_smithy_types::DateTime::from_secs(1_797_077_412);
        let expiration_date = client_certificate_expiration(created_date);

        let mut serials: Vec<String> = Vec::new();
        // Rows differ along the record the certificate is issued for, including the SAME id
        // asked for twice: a second issue is a second certificate, not a reissue of the
        // first.
        for (case, id) in [
            ("one record", "aa11bb"),
            ("another record", "cc22dd"),
            ("the first record again", "aa11bb"),
        ] {
            let pem = mint_client_certificate_pem(&key_pair, id, created_date, expiration_date)
                .unwrap_or_else(|| panic!("case {case}: the material must issue"));
            let certificate = parsed(&pem);
            let serial = certificate.tbs_certificate.serial_number.to_string();
            assert!(
                !serials.contains(&serial),
                "case {case}: expected a serial of its own, got {serial:?} twice in {serials:?}"
            );
            serials.push(serial);
        }
    }
}
