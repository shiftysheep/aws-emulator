// SPDX-License-Identifier: CC0-1.0

//! What one AMI-minting `ClientToken` claimed, and how a replay of that token is judged.
//!
//! "Unique, case-sensitive identifier you provide to ensure idempotency of the request"
//! (`CopyImageRequest$ClientToken`, `@idempotencyToken`): a token names the ONE request it was
//! spent on, so a repeat of that request answers with the AMI the first call minted and copies
//! nothing. A call carrying that token with DIFFERENT parameters — another name, another
//! source, another destination — is not that request at all: EC2 refuses it HTTP 400
//! [`super::IDEMPOTENT_PARAMETER_MISMATCH`] rather than minting a SECOND image under a token
//! that already named one, which is what stops a retrying client ending up with two AMIs it
//! can only tell apart by listing them.
//!
//! The comparison is over the WHOLE request minus the two members that are not part of it —
//! the token itself, which is the same by definition, and `DryRun`, which asks about a request
//! rather than making one — digested ([`super::idempotent_request_digest`]), so one token's
//! claim is a fixed handful of bytes however large the request was. That is the same claim
//! shape the launch-template creates keep ([`super::LaunchTemplateClaim`]), so this service
//! judges every replayed token one way.

use crate::ops::types::CopyImageInput;
use crate::scaffolded::Scaffolded;

/// What one AMI-minting `ClientToken` was spent on: the `ImageId` the request it named minted,
/// and the digest of the parameters it was spent with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageClaim {
    /// The `ImageId` the request this token named minted, which a replay answers with.
    pub minted: String,
    /// [`super::idempotent_request_digest`] of the request it was spent on.
    pub parameters: u64,
}

/// The digest of the copy a `CopyImage` asks for.
#[must_use]
pub fn copy_image_digest(input: &CopyImageInput) -> u64 {
    let mut compared = input.clone();
    compared.client_token = None;
    compared.dry_run = None;
    super::idempotent_request_digest(&compared)
}

/// Refuse an AMI copy that reuses a `ClientToken` for a request that token did not name: HTTP
/// 400 [`super::IDEMPOTENT_PARAMETER_MISMATCH`], in the sentence EC2 words this class with for
/// the operations whose refusal names the TOKEN: the fixed `Wrong arguments for request with
/// token ` and the token the request itself carried, bounded the way every refusal of this
/// crate bounds a value the caller chose ([`super::echoed_resource_id`]).
///
/// A DIFFERENT sentence from the one a reused `CreateVolume` token draws
/// ([`super::IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE`]) and from the launch-template creates'
/// own: which one an operation answers is a fact of that operation, recorded by its caller.
#[must_use]
pub fn copy_image_idempotent_parameter_mismatch<E>(client_token: &str) -> Scaffolded<E> {
    Scaffolded::service_error(
        super::IDEMPOTENT_PARAMETER_MISMATCH,
        400,
        format!(
            "Wrong arguments for request with token {}",
            super::echoed_resource_id(client_token),
        ),
    )
}
