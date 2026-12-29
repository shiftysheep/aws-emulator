// SPDX-License-Identifier: CC0-1.0

//! The CREDENTIAL ADMISSION in front of every request this endpoint serves: whether the
//! credential the request presented resolves to a principal of this account at all.
//!
//! Three kinds of credential resolve to nobody, and each is refused for what the credential IS
//! rather than for what any document says about the identity behind it: an access key the
//! account holds whose stored `Status` it has moved off `Active`, a temporary credential
//! whose principal is gone — the role an `AssumeRole` session was assumed from, or the IAM
//! user a `GetSessionToken` or `GetFederationToken` session stands on, deleted since the mint —
//! and a credential another service vended for its OWN data plane, which no token service
//! issued and which therefore names no principal here at all
//! ([`::service_common::data_plane_session_credentials`]). None is a document, so no `Allow`
//! anywhere lifts the refusal: there is no principal to collect documents for and nothing to
//! authorize, which is why the request is refused ahead of every operation instead of being
//! answered with an authorization denial.
//!
//! The rule and the sentence are the tree's one copy
//! ([`::service_common::unusable_credential`], [`::service_common::authentication_refusal`]),
//! and whether a credential is one of those is the ONE answer the service that owns the
//! records gives ([`sts_store::credential_principal_is_withdrawn`], IAM's own
//! `access_key_is_usable`), so every service a dead credential is presented to refuses the
//! same ones.
//!
//! It is decided in the same two wrappers every request this service claims passes through
//! ([`super::QueryCompatibleErrors`] for the JSON request form,
//! [`super::query_protocol::QueryServedApi`] for the AWS Query one) and beside the endpoint's
//! other front-door refusal ([`super::region_admission`]), because it is a fact of the
//! CREDENTIAL the request presented and not of the operation it named.
//!
//! What is held to the rule is a CLIENT's request: the in-process hop one emulated service
//! makes into this one presents the emulator's own root credential rather than a caller's
//! (see [`super::region_admission::is_in_process_call`]).
//!
//! A READ throughout: the two stores are only consulted, so a refused request changes nothing
//! a later caller sees — and a key moved back to `Active`, or a principal created again under
//! the id the mint read, is accepted again on the very next request.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::OperationContext;

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;

/// The answer a request presenting a credential that resolves to no principal of this account
/// is given, or `None` when the credential it presented stands.
///
/// A READ of the account's access-key records and of the session registry, and of nothing
/// else: a refused request reaches no handler, so it holds no queue, sends nothing and counts
/// for nothing.
pub(super) fn refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    req: &RtRequest,
    ctx: &OperationContext<'_>,
    serving_signing_name: &str,
) -> Option<RtResponse> {
    if super::region_admission::is_in_process_call(ctx) {
        return None;
    }
    let access_key_id = ::engine::extract_akid(&ctx.parts().headers);
    if account_accepts(engine, &access_key_id, serving_signing_name) {
        return None;
    }
    Some(super::query_json::authentication_refusal(
        req,
        crate::state::unresolved_credential::UNRESOLVED_CREDENTIAL_CLASS,
        crate::state::unresolved_credential::UNRESOLVED_CREDENTIAL_QUERY_CODE,
    ))
}

/// Whether the account accepts the credential `access_key_id` names at all: its access-key
/// records do not withhold it, the principal a session of it stands on is still held, and it
/// is not a credential vended for another service's own data plane.
///
/// The three halves are the account's own answers, read from the services that OWN those
/// records — the identity service's `AccessKey$Status`, the session registry's record of
/// the identity each mint read, and the register the vending service wrote — so this endpoint
/// refuses exactly the credentials every other front door of this emulator refuses.
fn account_accepts<Eng: Send + Sync + 'static>(
    engine: &Eng,
    access_key_id: &str,
    serving_signing_name: &str,
) -> bool {
    iam_store::service_state(engine)
        .is_none_or(|iam| iam.lock().access_key_is_usable(access_key_id))
        && !sts_store::credential_principal_is_withdrawn(engine, access_key_id)
        && !::service_common::data_plane_session_credentials::vended_for_another_service(
            engine,
            access_key_id,
            serving_signing_name,
        )
}
