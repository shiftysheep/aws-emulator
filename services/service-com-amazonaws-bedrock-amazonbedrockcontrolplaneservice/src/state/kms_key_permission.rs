// SPDX-License-Identifier: CC0-1.0

//! Whether the CALLER may read the customer managed key an evaluation job names.
//!
//! An evaluation job encrypted under a customer managed key is submitted by a session that has
//! to be able to READ that key: Amazon Bedrock resolves the key the request names before it
//! accepts the job, and a session whose permissions do not reach the key is told so rather than
//! having a job created under a key it cannot see. The refusal is the modelled
//! `ValidationException` (`@httpError(400)`), answered before anything is minted.
//!
//! Whether the authorities in force reach the key is a decision only the service that OWNS keys
//! can make — the key's own key policy, the identity-based policies of the calling principal and
//! the grants on that key, together — so it is asked of that service, through its OWN
//! authorization decision
//! ([`kms_store::authorization::authorize_use`], the very decision each of its handlers takes for
//! the request it serves), rather than by a second reading of those documents kept here. The use
//! asked about is the one this service would make on the caller's behalf, so it is stated as
//! arriving THROUGH this service's regional endpoint ([`super::kms_grant::via_service`]), which is
//! what a key policy scoped to Amazon Bedrock's path to the key is written against.
//!
//! Only a DECIDED refusal refuses a submission: an emulator with no KMS mounted to ask, and an
//! identifier that resolves to no key of this endpoint, establish nothing and the job is accepted
//! — the same rule the rest of this service's cross-service decisions follow
//! ([`super::job_encryption_key`], [`super::model_source`]). Whether the key EXISTS is a separate
//! question, asked where the member's own pre-conditions are
//! ([`super::unresolvable_kms_key_id`]).
//!
//! LOCKING: this takes the KMS store's lock and no other, and nothing in KMS reaches into this
//! service's store, so the two can never be taken in opposite orders. Call it before taking this
//! service's own guard all the same, so one request holds one lock.

use ::service_com_amazonaws_kms_trentservice::state as kms_store;

/// What Amazon Bedrock answers a submission whose customer managed key the calling session may
/// not read.
///
/// The FIXED text of its error class: it names neither the key the request carried nor the
/// permission that was missing — `keyArn` is the member the service states, not a value — so one
/// sentence answers every way the authorities in force fail to reach the key. Held apart from the
/// sentence a job whose key can perform no cryptographic operation is refused with
/// ([`super::job_encryption_key::INACCESSIBLE_ENCRYPTION_KEY`]), because Amazon Bedrock words this
/// error class per operation and these are two different sentences of the service.
pub const NO_PERMISSION_TO_DESCRIBE_KEY: &str =
    "Session does not have permission to describe KMS keyArn.";

/// The KMS operation a session reading a key performs, as that service's model names it.
const DESCRIBE_KEY: &str = "DescribeKey";

/// Why the calling session may not read the customer managed key `kms_key_id` names, or `None`
/// when it may — which is also the answer for a request naming no key and for every answer that
/// establishes nothing (see the module docs).
///
/// `region` is the Region the call was signed for, which is where an identifier carrying no Region
/// of its own is looked for.
///
/// Call it with NO store of this service held.
#[must_use]
pub fn unreadable_kms_key<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kms_key_id: Option<&str>,
) -> Option<String> {
    let requested = kms_key_id.filter(|value| !value.is_empty())?;
    let state = kms_store::service_state(engine)?;
    // The principal the decision is about, resolved before the key store is locked: it reads the
    // STS and IAM stores, which are never reached while another service's guard is held.
    let caller = kms_store::authorization::caller(engine, ctx);
    let via_service = super::kms_grant::via_service(region);
    let store = state.lock();
    let kms_store::KeyRef::Found(key) = store.resolve(region, requested) else {
        // No key of this endpoint to decide anything about; whether the identifier names one at
        // all is the other question (see the module docs).
        return None;
    };
    kms_store::authorization::authorize_use(
        &caller,
        &store,
        region,
        key,
        kms_store::authorization::RequestedUse::through_service(DESCRIBE_KEY, &via_service),
        None,
        None,
    )
    .err()
    .map(|_| NO_PERMISSION_TO_DESCRIBE_KEY.to_string())
}
