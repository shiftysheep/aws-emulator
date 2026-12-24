// SPDX-License-Identifier: CC0-1.0

//! The SSL certificates the account holds: the record `ImportCertificate` persists,
//! `DescribeCertificates` reports and `DeleteCertificate` takes off the account, plus the
//! one reading of the X.509 material a certificate's own members are taken from.
//!
//! A certificate is "the SSL certificate that can be used to encrypt connections between
//! the endpoints and the replication instance" (`Certificate`), so it provisions nothing of
//! its own: the shape declares no status member, which means a certificate is complete from
//! the call that imported it and no reading of one is owed a transition.
//!
//! Every member a certificate reports beyond the ones the request carried is a FACT OF THE
//! MATERIAL — the window it is valid in, the algorithm it was signed with and the length of
//! the key it carries — so each is read off the encoded certificate itself
//! ([`certificate_material`]) rather than chosen here: two imports of the same material
//! report the same three members, and an import of different material reports that
//! material's own.

use std::time::SystemTime;

use ::x509_cert::der::{Decode, DecodePem};
use ::x509_cert::spki::{ObjectIdentifier, SubjectPublicKeyInfoOwned};

use crate::ops::types::{Certificate, Tag};

use super::tstamp;

/// The resource-type field a DMS certificate's ARN carries, which is the one the IAM
/// resource type for it publishes: `arn:aws:dms:<region>:<account>:cert:<resource id>`.
pub const CERTIFICATE_RESOURCE_TYPE: &str = "cert";

/// How many certificates this emulator holds at once.
///
/// The emulator keeps every certificate in memory for the life of the process and
/// `ImportCertificate` is the only operation that adds one, so the store keeps a ceiling on
/// itself and reports reaching it as the quota the operation models
/// (`ResourceQuotaExceededFault`).
pub const MAX_CERTIFICATES: usize = 100;

/// The filter names `DescribeCertificates$Filters` publishes: "Valid values are
/// certificate-arn and certificate-id."
pub const CERTIFICATE_FILTERS: &[&str] = &["certificate-arn", "certificate-id"];

/// The page size `DescribeCertificates` reports with when the request names no
/// `MaxRecords`: its own member doc publishes "Default: 10", which is a smaller default
/// than the one the other paginated DMS reports publish
/// ([`super::DEFAULT_MAX_RECORDS`]).
pub const DEFAULT_CERTIFICATE_MAX_RECORDS: i32 = 10;

/// What DMS says when the `Filters` a request carried match no certificate the account
/// holds. Fixed text, with no variable part: the request's filters are not quoted back,
/// which is how this service words the same verdict for every report that raises it.
pub const NO_CERTIFICATE_MATCHES_MESSAGE: &str =
    "No Certificates found matching provided filters";

/// What DMS answers an `ImportCertificate` whose `CertificateIdentifier` another
/// certificate of the account already holds.
///
/// A `CertificateIdentifier` is "a customer-assigned name for the certificate" and the
/// handle `DescribeCertificates`' `certificate-id` filter selects on, so it names ONE
/// certificate of the account and the second import is the resource conflict the operation
/// models (`ResourceAlreadyExistsFault`). The one variable part is the identifier the
/// request carried; nothing about the certificate already holding it appears in it.
pub fn certificate_identifier_in_use_message(identifier: &str) -> String {
    format!("Certificate with identifier {identifier} already exists.")
}

/// What DMS answers a `DeleteCertificate` whose `CertificateArn` names no certificate the
/// account holds, naming the ARN as the caller sent it.
///
/// Fixed text — "Certificate for " and " not found." — around one variable part, the
/// `CertificateArn` the request carried.
pub fn certificate_not_found_message(arn: &str) -> String {
    format!("Certificate for {arn} not found.")
}

/// What DMS answers a `DeleteCertificate` for a certificate an endpoint still names.
///
/// `Endpoint$CertificateArn` is "the Amazon Resource Name (ARN) used for SSL connection to
/// the endpoint", so an endpoint that names this certificate is USING it and the delete
/// would leave that endpoint pointing at material the account no longer holds. Fixed text —
/// "Certificate " and " is being used for one or more endpoints." — around the one variable
/// part, the certificate the request named, as the caller addressed it; WHICH endpoints are
/// using it, and how many, are not part of the sentence.
pub fn certificate_in_use_message(arn: &str) -> String {
    format!("Certificate {arn} is being used for one or more endpoints.")
}

/// What DMS answers an `ImportCertificate` that supplies neither form of the material.
///
/// The operation uploads a certificate, and the two members that can carry one are
/// `CertificatePem` ("the contents of a .pem file, which contains an X.509 certificate")
/// and `CertificateWallet` ("the location of an imported Oracle Wallet certificate for use
/// with SSL"), so a request supplying neither asks DMS to import nothing. The sentence is
/// fixed text with no variable part: neither member is quoted back.
pub const CERTIFICATE_MATERIAL_REQUIRED_MESSAGE: &str =
    "Please provide a value for either for CertificatePem or for CertificateWallet.";

/// The `CertificatePem` a request SUPPLIED, which is the member only as far as it carries
/// certificate text: a member holding nothing but whitespace supplies no value, the way this
/// service words every requirement over a parameter ("must be provided and must not be
/// blank"), so it is read as absent — by the precondition over the two forms of the
/// material, and by the record a successful import persists.
pub fn supplied_certificate_pem(pem: Option<String>) -> Option<String> {
    pem.filter(|pem| !pem.trim().is_empty())
}

/// The `CertificateWallet` a request SUPPLIED: the member only as far as it carries wallet
/// bytes, for the same reason [`supplied_certificate_pem`] reads a blank PEM as absent.
pub fn supplied_certificate_wallet(wallet: Option<Vec<u8>>) -> Option<Vec<u8>> {
    wallet.filter(|wallet| !wallet.is_empty())
}

/// What DMS answers an `ImportCertificate` that carries BOTH forms of the material: one
/// certificate is imported from one encoding of it, and the two members encode different
/// material.
pub const CERTIFICATE_MATERIAL_AMBIGUOUS_MESSAGE: &str =
    "CertificatePem and CertificateWallet cannot both be provided.";

/// What DMS answers a `CertificatePem` that is not an X.509 certificate at all, which is
/// the certificate the operation models as not valid (`InvalidCertificateFault`).
pub const INVALID_CERTIFICATE_PEM_MESSAGE: &str =
    "The certificate provided is not a PEM-encoded X.509 certificate.";

/// The page size `DescribeCertificates` uses for `max_records`, or the reason the request
/// is refused.
///
/// This report's own member doc publishes a default of its own ("Default: 10") and no
/// range, so the only value refused is one that could not page at all: a page holds at
/// least one record.
pub fn certificate_page_size(max_records: Option<i32>) -> Result<usize, String> {
    let requested = max_records.unwrap_or(DEFAULT_CERTIFICATE_MAX_RECORDS);
    usize::try_from(requested)
        .ok()
        .filter(|size| *size > 0)
        .ok_or_else(|| format!("MaxRecords {requested} must be at least 1"))
}

/// What a certificate's own encoded material says about it: the window it is valid in, the
/// algorithm it was signed with and the length of the key it carries.
///
/// Each member is `Option` because the material answers for it only as far as it is
/// encoded: a signature algorithm or a key the X.509 standards this reading covers do not
/// name is reported as ABSENT rather than under a value DMS did not read off the
/// certificate.
#[derive(Debug, Clone, Default)]
pub struct CertificateMaterial {
    /// "The beginning date that the certificate is valid" — the certificate's own
    /// `notBefore`.
    pub valid_from: Option<SystemTime>,
    /// "The final date that the certificate is valid" — the certificate's own `notAfter`.
    pub valid_to: Option<SystemTime>,
    /// "The signing algorithm for the certificate", in the `<digest>with<key family>`
    /// spelling AWS reports a certificate's signature algorithm in.
    pub signing_algorithm: Option<String>,
    /// "The key length of the cryptographic algorithm being used": the bit length of an
    /// RSA key's modulus, or the field size of the named curve an elliptic-curve key is on.
    pub key_length: Option<i32>,
}

/// What `pem` says about itself, or `None` when it is not a PEM-encoded X.509 certificate
/// at all — which is the one defect of the material this service refuses the import for.
///
/// The decoding is the X.509 crate's, not a reading of the text: every member below comes
/// out of the certificate's own DER.
pub fn certificate_material(pem: &str) -> Option<CertificateMaterial> {
    let certificate = ::x509_cert::Certificate::from_pem(pem.as_bytes()).ok()?;
    let tbs = &certificate.tbs_certificate;
    Some(CertificateMaterial {
        valid_from: Some(tbs.validity.not_before.to_system_time()),
        valid_to: Some(tbs.validity.not_after.to_system_time()),
        signing_algorithm: signing_algorithm(&certificate.signature_algorithm.oid),
        key_length: key_length(&tbs.subject_public_key_info),
    })
}

/// `Certificate$SigningAlgorithm`: "the signing algorithm for the certificate", in the
/// `<digest>with<key family>` spelling AWS reports a certificate's signature algorithm in —
/// the digest and the key family in capitals around a lowercase `with`, which is how an
/// X.509 signature algorithm is named.
///
/// `None` for a signature algorithm outside the digests and families below: an absent
/// member rather than a wrong one.
fn signing_algorithm(algorithm: &ObjectIdentifier) -> Option<String> {
    // RSA signatures: RFC 8017 appendix C (`1.2.840.113549.1.1.*`); ECDSA signatures:
    // RFC 5758 section 3.2 (`1.2.840.10045.4.*`).
    let (digest, family) = if *algorithm == oid::SHA1_WITH_RSA {
        ("SHA1", "RSA")
    } else if *algorithm == oid::SHA256_WITH_RSA {
        ("SHA256", "RSA")
    } else if *algorithm == oid::SHA384_WITH_RSA {
        ("SHA384", "RSA")
    } else if *algorithm == oid::SHA512_WITH_RSA {
        ("SHA512", "RSA")
    } else if *algorithm == oid::ECDSA_WITH_SHA1 {
        ("SHA1", "ECDSA")
    } else if *algorithm == oid::ECDSA_WITH_SHA256 {
        ("SHA256", "ECDSA")
    } else if *algorithm == oid::ECDSA_WITH_SHA384 {
        ("SHA384", "ECDSA")
    } else if *algorithm == oid::ECDSA_WITH_SHA512 {
        ("SHA512", "ECDSA")
    } else {
        return None;
    };
    Some(format!("{digest}with{family}"))
}

/// `Certificate$KeyLength`: "the key length of the cryptographic algorithm being used".
///
/// For an RSA key that is the bit length of the modulus the key carries; for an
/// elliptic-curve key it is the field size of the named curve its parameters name (RFC 5480
/// section 2.1.1.1), which is what the key's own length is on that curve. `None` for a key
/// of any other algorithm and for a curve outside the ones named below.
fn key_length(spki: &SubjectPublicKeyInfoOwned) -> Option<i32> {
    let bits = spki.subject_public_key.as_bytes()?;
    if spki.algorithm.oid == oid::RSA_ENCRYPTION {
        let key = ::pkcs1::RsaPublicKey::from_der(bits).ok()?;
        i32::try_from(integer_bits(key.modulus.as_bytes())).ok()
    } else if spki.algorithm.oid == oid::EC_PUBLIC_KEY {
        // The named curve the key's algorithm parameters carry (RFC 5480 section 2.1.1),
        // each with the size of its prime field.
        let curve = spki
            .algorithm
            .parameters
            .as_ref()?
            .decode_as::<ObjectIdentifier>()
            .ok()?;
        if curve == oid::PRIME256V1 {
            Some(256)
        } else if curve == oid::SECP384R1 {
            Some(384)
        } else if curve == oid::SECP521R1 {
            Some(521)
        } else {
            None
        }
    } else {
        None
    }
}

/// The bit length of a DER integer's big-endian bytes, which is what an RSA key's length
/// is: the leading zero bytes DER writes a positive integer with are not part of it.
fn integer_bits(integer: &[u8]) -> usize {
    let mut bytes = integer.iter().skip_while(|byte| **byte == 0);
    match bytes.next() {
        None => 0,
        Some(first) => 8 * bytes.count() + (8 - first.leading_zeros() as usize),
    }
}

/// The object identifiers the readings above compare against.
mod oid {
    use ::x509_cert::spki::ObjectIdentifier;

    /// RSA keys (RFC 8017 appendix C).
    pub const RSA_ENCRYPTION: ObjectIdentifier =
        ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.1");
    /// Elliptic-curve keys (RFC 5480 section 2.1.1).
    pub const EC_PUBLIC_KEY: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.2.1");
    /// The named curves (RFC 5480 section 2.1.1.1).
    pub const PRIME256V1: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.3.1.7");
    /// secp384r1.
    pub const SECP384R1: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.132.0.34");
    /// secp521r1.
    pub const SECP521R1: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.132.0.35");
    /// RSA signatures (RFC 8017 appendix C).
    pub const SHA1_WITH_RSA: ObjectIdentifier =
        ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.5");
    /// sha256WithRSAEncryption.
    pub const SHA256_WITH_RSA: ObjectIdentifier =
        ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.11");
    /// sha384WithRSAEncryption.
    pub const SHA384_WITH_RSA: ObjectIdentifier =
        ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.12");
    /// sha512WithRSAEncryption.
    pub const SHA512_WITH_RSA: ObjectIdentifier =
        ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.13");
    /// ECDSA signatures (RFC 5758 section 3.2).
    pub const ECDSA_WITH_SHA1: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.4.1");
    /// ecdsa-with-SHA256.
    pub const ECDSA_WITH_SHA256: ObjectIdentifier =
        ObjectIdentifier::new_unwrap("1.2.840.10045.4.3.2");
    /// ecdsa-with-SHA384.
    pub const ECDSA_WITH_SHA384: ObjectIdentifier =
        ObjectIdentifier::new_unwrap("1.2.840.10045.4.3.3");
    /// ecdsa-with-SHA512.
    pub const ECDSA_WITH_SHA512: ObjectIdentifier =
        ObjectIdentifier::new_unwrap("1.2.840.10045.4.3.4");
}

/// One imported certificate.
#[derive(Debug, Clone)]
pub struct CertificateRecord {
    /// The certificate's ARN, `arn:aws:dms:<region>:<account>:cert:<resource id>` — "the
    /// Amazon Resource Name (ARN) for the certificate".
    pub arn: String,
    /// "A customer-assigned name for the certificate", which is also the handle the
    /// `certificate-id` filter selects on, so at most one certificate of the account
    /// carries a given identifier.
    pub identifier: String,
    /// The PEM the import carried, stored exactly as it arrived: the certificate the
    /// client brought is the certificate DMS serves back.
    pub pem: Option<String>,
    /// The Oracle Wallet the import carried, when that is the form the material arrived
    /// in.
    pub wallet: Option<Vec<u8>>,
    /// "The owner of the certificate": the account the import was made in.
    pub owner: String,
    /// When the import minted it, which is what `CertificateCreationDate` reports.
    pub create_time: SystemTime,
    /// What the material itself says about its validity window, signature and key
    /// ([`certificate_material`]).
    pub material: CertificateMaterial,
    /// The key the certificate is encrypted with: the one the caller named, or the
    /// Region's default DMS key ([`super::default_kms_key_arn`]).
    pub kms_key_id: String,
    /// The certificate's tags, as the import supplied them.
    pub tags: Vec<Tag>,
    /// Bumped once per created resource, so a describe can scan in creation order.
    pub sequence: u64,
}

impl CertificateRecord {
    /// This record as the modelled `Certificate` shape — the ONE projection every
    /// operation that answers with a certificate goes through, so the import, the describe
    /// and the delete report the same member set for the same certificate.
    ///
    /// A member the material does not answer for is left absent rather than reported under
    /// a value nothing read off the certificate.
    pub fn to_shape(&self) -> Certificate {
        Certificate {
            certificate_identifier: Some(self.identifier.clone()),
            certificate_creation_date: Some(tstamp(self.create_time)),
            certificate_pem: self.pem.clone(),
            certificate_wallet: self.wallet.clone(),
            certificate_arn: Some(self.arn.clone()),
            certificate_owner: Some(self.owner.clone()),
            valid_from_date: self.material.valid_from.map(tstamp),
            valid_to_date: self.material.valid_to.map(tstamp),
            signing_algorithm: self.material.signing_algorithm.clone(),
            key_length: self.material.key_length,
            kms_key_id: Some(self.kms_key_id.clone()),
        }
    }
}
