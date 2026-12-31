// SPDX-License-Identifier: CC0-1.0

//! WHICH key specs name a key pair this service generates, and which name one no
//! library reachable from here produces.
//!
//! One concern of [`super`]'s store, in its own file: the helpers here are reached as
//! `crate::state::…` exactly as they were before, because the parent re-exports them.

use super::*;

/// Whether a key pair of `key_spec` is one this service hands a CALLER a fresh copy of,
/// BOTH HALVES in the clear ([`generate_key_pair`] is that generator, and
/// [`MlKemKeyPair::generate`] the one for a key-encapsulation pair).
///
/// A spec whose key pair no library in this workspace produces both halves of in the
/// encodings a data key pair is reported in names a pair nothing here can hand out: an
/// operation that would hand a CALLER one says the capability is not written yet rather
/// than answering bytes that are not a key pair of it. The `ML_DSA_*` specs are that case —
/// the signature scheme's own key objects are what a KMS key of such a spec holds
/// ([`MlDsaKeyPair`], whose PUBLIC half alone leaves it), and no PKCS#8 private half is
/// exported from them.
///
/// A KMS KEY of any asymmetric spec holds real key material whatever this answers: which
/// material a key is minted with is [`mint_material`], and the public half it publishes is
/// [`Cmk::public_key`].
///
/// `false` for a spec that names no key pair at all — a symmetric or HMAC spec, or a
/// value that is not a key spec of this service — since there is no pair to generate
/// for one either.
pub fn generates_key_pair(key_spec: &str) -> bool {
    match key_spec_profile(key_spec).map(|profile| profile.material) {
        Some(MaterialKind::KeyPair) => key_pair_kind(key_spec).is_some(),
        Some(MaterialKind::MlKemKeyPair) => true,
        Some(MaterialKind::MlDsaKeyPair | MaterialKind::Aes256 | MaterialKind::Hmac(_)) | None => {
            false
        }
    }
}
