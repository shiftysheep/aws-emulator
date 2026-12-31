// SPDX-License-Identifier: CC0-1.0

//! The ML-DSA key pair behind a KMS key whose `KeySpec` is one of the `ML_DSA_*` specs: the
//! module-lattice digital signature algorithm of FIPS 204, whose parameter set the spec's
//! own name gives.
//!
//! One concern of [`super`]'s store, in its own file: the helpers here are reached as
//! `crate::state::…` exactly as they were before, because the parent re-exports them.
//!
//! A KMS key of such a spec holds the key pair as the implementation's own key objects, so
//! the PRIVATE half cannot be handed out: the only way out of it is the public verification
//! key, which `GetPublicKey` answers wrapped in the X.509 `SubjectPublicKeyInfo` every
//! public key of this service is downloaded in. That is the same shape the key-encapsulation
//! half of this service keeps its pair in ([`super::ml_kem`]).
//!
//! The pair comes from the maintained `ml-dsa` implementation of FIPS 204, drawn from the
//! same OS CSPRNG every other key this service generates is drawn from: the 32-byte seed ξ
//! that standard's key generation takes is [`super::random_bytes`]'s, and the expansion of
//! it into a key pair is the implementation's. This file composes the KMS surface over that
//! implementation; it implements no lattice arithmetic of its own.

use super::*;

/// The lowest-strength ML-DSA key spec (`smithy_query(shape="KeySpec")`).
pub const KEY_SPEC_ML_DSA_44: &str = "ML_DSA_44";
/// See [`KEY_SPEC_ML_DSA_44`].
pub const KEY_SPEC_ML_DSA_65: &str = "ML_DSA_65";
/// See [`KEY_SPEC_ML_DSA_44`].
pub const KEY_SPEC_ML_DSA_87: &str = "ML_DSA_87";

/// How many bytes the seed ξ of FIPS 204's key generation is (Algorithm 1, "ML-DSA.KeyGen",
/// which draws a 32-byte random seed).
const SEED_LEN: usize = 32;

/// One ML-DSA key spec: the parameter set it names and the object identifier an X.509
/// `SubjectPublicKeyInfo` names that parameter set by.
struct MlDsaSpec {
    key_spec: &'static str,
    /// The NIST Computer Security Objects Register's `id-ml-dsa-44`, `-65` and `-87`, under
    /// the `2.16.840.1.101.3.4.3` signature-algorithm arc.
    object_identifier: &'static str,
}

/// Every `KeySpec` whose key material is an ML-DSA key pair. A spec missing from this table
/// is not one this service signs under.
const ML_DSA_SPECS: &[MlDsaSpec] = &[
    MlDsaSpec {
        key_spec: KEY_SPEC_ML_DSA_44,
        object_identifier: "2.16.840.1.101.3.4.3.17",
    },
    MlDsaSpec {
        key_spec: KEY_SPEC_ML_DSA_65,
        object_identifier: "2.16.840.1.101.3.4.3.18",
    },
    MlDsaSpec {
        key_spec: KEY_SPEC_ML_DSA_87,
        object_identifier: "2.16.840.1.101.3.4.3.19",
    },
];

/// The parameter set `key_spec` names, or `None` when it names no ML-DSA key pair.
fn ml_dsa_spec(key_spec: &str) -> Option<&'static MlDsaSpec> {
    ML_DSA_SPECS.iter().find(|spec| spec.key_spec == key_spec)
}

/// The signing key of one parameter set, as the implementation holds it.
///
/// One variant per parameter set because each is its own type: the sizes of a key of that
/// set are part of the type, which is what keeps a key of one set from being read as a key
/// of another. The PUBLIC verification key is derived from the signing key on demand rather
/// than stored beside it, so the two halves cannot drift apart.
enum ParameterSet {
    MlDsa44(::ml_dsa::SigningKey<::ml_dsa::MlDsa44>),
    MlDsa65(::ml_dsa::SigningKey<::ml_dsa::MlDsa65>),
    MlDsa87(::ml_dsa::SigningKey<::ml_dsa::MlDsa87>),
}

/// One ML-DSA key pair: the private signing key and the public verification key of the
/// parameter set the KMS key's spec names.
///
/// What may leave the struct is the PUBLIC half alone ([`Self::public_key_spki`]): the
/// private half of a KMS key "never leaves KMS unencrypted"
/// (`smithy_query(query="doc",shape="CreateKey")`), and no operation on a stored key reads
/// it out.
pub struct MlDsaKeyPair {
    /// The parameter set this pair belongs to, resolved once when the pair is generated, so
    /// neither the key spec it reports nor the identifier that follows from it can be absent
    /// later.
    spec: &'static MlDsaSpec,
    /// The pair itself, as the implementation holds it: the signing key, which the
    /// verification key is derived from.
    pair: ParameterSet,
}

/// The private half never appears: the key spec identifies the pair without disclosing
/// anything about its material.
impl std::fmt::Debug for MlDsaKeyPair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MlDsaKeyPair")
            .field("key_spec", &self.spec.key_spec)
            .field("signing_key", &"<redacted>")
            .finish()
    }
}

impl MlDsaKeyPair {
    /// A freshly generated key pair of the parameter set `key_spec` names, expanded from a
    /// seed drawn from the OS CSPRNG.
    ///
    /// `None` means `key_spec` names no ML-DSA key pair, or the platform refused to produce
    /// the seed — in which case the caller reports a server error rather than a key whose
    /// material nothing generated.
    pub fn generate(key_spec: &str) -> Option<Self> {
        let spec = ml_dsa_spec(key_spec)?;
        let seed = random_bytes(SEED_LEN)?;
        let seed = ::ml_dsa::Seed::try_from(seed.as_slice()).ok()?;
        let pair = match spec.key_spec {
            KEY_SPEC_ML_DSA_44 => {
                ParameterSet::MlDsa44(::ml_dsa::SigningKey::<::ml_dsa::MlDsa44>::from_seed(&seed))
            }
            KEY_SPEC_ML_DSA_65 => {
                ParameterSet::MlDsa65(::ml_dsa::SigningKey::<::ml_dsa::MlDsa65>::from_seed(&seed))
            }
            KEY_SPEC_ML_DSA_87 => {
                ParameterSet::MlDsa87(::ml_dsa::SigningKey::<::ml_dsa::MlDsa87>::from_seed(&seed))
            }
            // A row of the table above with no parameter set named here: there is no pair
            // to generate for it, rather than a pair of some other set under its name.
            _ => return None,
        };
        Some(Self { spec, pair })
    }

    /// The raw public VERIFICATION key, as FIPS 204 encodes it (Algorithm 22, `pkEncode`):
    /// 1312 bytes for ML-DSA-44, 1952 for ML-DSA-65 and 2592 for ML-DSA-87.
    ///
    /// It is DERIVED from the signing key this store holds, so it is the public half of the
    /// key that signs under this KMS key.
    fn verifying_key_bytes(&self) -> Vec<u8> {
        match &self.pair {
            ParameterSet::MlDsa44(signing_key) => {
                AsRef::<::ml_dsa::VerifyingKey<::ml_dsa::MlDsa44>>::as_ref(signing_key)
                    .encode()
                    .to_vec()
            }
            ParameterSet::MlDsa65(signing_key) => {
                AsRef::<::ml_dsa::VerifyingKey<::ml_dsa::MlDsa65>>::as_ref(signing_key)
                    .encode()
                    .to_vec()
            }
            ParameterSet::MlDsa87(signing_key) => {
                AsRef::<::ml_dsa::VerifyingKey<::ml_dsa::MlDsa87>>::as_ref(signing_key)
                    .encode()
                    .to_vec()
            }
        }
    }

    /// The PUBLIC half of this pair as a DER-encoded X.509 `SubjectPublicKeyInfo`, which is
    /// the encoding `PublicKeyType` carries — the same encoding every other public key of
    /// this service is downloaded in.
    ///
    /// The algorithm is named by the identifier registered for the pair's parameter set,
    /// with no parameters, and the key itself is the raw verification key, which is how an
    /// ML-DSA public key is carried in that structure. The structure comes from the one
    /// composer both post-quantum families share ([`public_key_spki_der`]): the
    /// implementation exports the key itself and no DER around it.
    ///
    /// `None` means the structure could not be encoded.
    pub fn public_key_spki(&self) -> Option<Vec<u8>> {
        public_key_spki_der(self.spec.object_identifier, &self.verifying_key_bytes())
    }

    /// A value identifying this pair to THIS store, derived from the PUBLIC half so the
    /// private key is never fed to anything but the signature scheme — what
    /// [`KeyMaterial::digest`] reports for key material of this kind.
    pub fn digest(&self) -> Option<String> {
        Some(sha256_hex(&[
            b"kms-key-material\0ml-dsa\0",
            self.spec.key_spec.as_bytes(),
            b"\0",
            &self.verifying_key_bytes(),
        ]))
    }
}
