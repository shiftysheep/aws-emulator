// SPDX-License-Identifier: CC0-1.0

//! WHO a fetch of a published egress URL speaks for when another emulated service made it as
//! its OWN SERVICE PRINCIPAL, and what an origin endpoint's resource policy says about such a
//! caller.
//!
//! One concern, split out of [`super`] so each part of this service's state module groups the
//! rules that belong together: [`super::policy_allows_anonymous`] decides the audience that
//! presents no identity at all, and this module decides the ONE other caller an endpoint's
//! resource policy can be written for — a request another service of this emulator is making as
//! its service principal, on behalf of one of its resources.
//!
//! # The rule this module implements
//!
//! A content delivery network reaching a private origin does not arrive as the customer's
//! principal. The fetch is signed by that service itself and arrives at the origin's service as
//! that service's SERVICE PRINCIPAL, with the global condition keys
//! [`SOURCE_ARN_CONDITION_KEY`] and [`SOURCE_ACCOUNT_CONDITION_KEY`] naming the resource the
//! fetch is being made for — which is exactly how a resource policy written for such an origin
//! scopes its grant (a `Principal` naming the service, the action the fetch needs, the
//! endpoint's own ARN as the `Resource`, and a condition pinning the source resource). A
//! service principal holds no identity-based policies, so the endpoint's attached document is
//! the only one in force: the fetch is served where a statement of it grants that principal the
//! action over the addressed endpoint under the keys the call carries, and refused otherwise.
//!
//! WHICH requests are in that class is not a client's choice. The CALLING service mints a
//! credential in the emulator's own credential store for the one call, signs that call with it,
//! and records under its access key id the principal it is calling as and the resource it is
//! calling for, for only as long as the call is in flight
//! ([`::service_common::service_principal_calls`], the one directory in the shared engine both
//! sides use) — so it is resolved here from the access key id the request PRESENTS, read
//! wherever SigV4 put it ([`::service_common::request_access_key_id`]), which is the key the
//! emulator's verifier checked the signature against. A request whose credential the directory
//! holds no live record of is no such call and is decided as every other fetch of a published
//! URL is.
//!
//! The decision itself is the tree's ONE evaluation of a policy document
//! ([`::service_common::iam_authorization::resource_decision`]), so this service cannot answer
//! differently about a document than any other service asked about the same one.
//!
//! LOCK ORDER: the resolution takes the shared directory's lock and no other, so a caller may
//! ask it while holding this service's own store guard.

/// The condition key naming the resource a cross-service call was made ON BEHALF OF — the
/// resource of the calling service the fetch is being made for, which is what a grant to a
/// service principal is scoped by.
const SOURCE_ARN_CONDITION_KEY: &str = "aws:SourceArn";

/// The condition key naming the account that resource belongs to.
const SOURCE_ACCOUNT_CONDITION_KEY: &str = "aws:SourceAccount";

/// Every condition key one such fetch carries a value for.
///
/// They are DECLARED on the request
/// ([`::service_common::iam_authorization::Request::with_published_keys`]) because the record
/// answers each of them exactly, so a statement asking whether one is PRESENT — rather than
/// what it equals — is decided rather than left undecided.
const PUBLISHED_CONDITION_KEYS: [&str; 2] =
    [SOURCE_ARN_CONDITION_KEY, SOURCE_ACCOUNT_CONDITION_KEY];

/// The cross-service call this request IS — one another emulated service is making as its own
/// service principal on behalf of one of its resources — or `None` for every other request.
///
/// `parts` is the request as it arrived, which is where the access key id is read from (see the
/// module docs). Only a call of the account this service serves answers at all.
pub fn service_principal_fetch<Eng: Send + Sync + 'static>(
    engine: &Eng,
    parts: &::http::request::Parts,
) -> Option<::service_common::service_principal_calls::ServicePrincipalCall> {
    let directory = (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(
            ::engine::InMemoryEngine::state::<
                ::service_common::service_principal_calls::ServicePrincipalCalls,
            >,
        )?;
    let access_key_id = ::service_common::request_access_key_id(parts);
    let held = directory.lock();
    held.call(
        &access_key_id,
        ::engine::emulator_account_id(),
        ::std::time::SystemTime::now(),
    )
    .cloned()
}

/// Whether `policy` — the resource policy attached to the resource `resource` names — grants
/// `action` to the service principal whose call `call` describes.
///
/// The endpoint's own document is the only one in force over such a caller, so the fetch needs
/// a grant there: an `Allow` naming that principal, covering the action and the addressed
/// endpoint, and holding under the source keys the call carries. An explicit `Deny` that
/// reaches it refuses it, as in IAM, which is what the one evaluation below already answers.
pub fn policy_allows_service_principal(
    policy: &str,
    action: &str,
    resource: &str,
    call: &::service_common::service_principal_calls::ServicePrincipalCall,
) -> bool {
    let principals = [call.principal.clone()];
    let context = [
        (
            SOURCE_ARN_CONDITION_KEY.to_string(),
            call.source_arn.clone(),
        ),
        (
            SOURCE_ACCOUNT_CONDITION_KEY.to_string(),
            call.source_account.clone(),
        ),
    ];
    ::service_common::iam_authorization::resource_decision(
        policy,
        &::service_common::iam_authorization::Request::new(action, resource, &principals)
            .with_context(&context)
            .with_published_keys(&PUBLISHED_CONDITION_KEYS),
    ) == ::service_common::iam_authorization::Decision::Allowed
}
