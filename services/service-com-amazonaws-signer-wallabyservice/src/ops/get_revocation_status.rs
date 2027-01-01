// SPDX-License-Identifier: CC0-1.0

//! @op GetRevocationStatus
//!
//! Implemented: reports which of the entities a signature depends on — the
//! signing-profile version, the signing job and the certificates — this
//! endpoint holds a revocation for that leaves a signature made at the
//! request's `signatureTimestamp` untrusted. Every answer is read out of the
//! records `RevokeSigningProfile` and `RevokeSignature` wrote (see
//! [`crate::state`]), and each revoked entity is reported by the identifier the
//! REQUEST carried for it.
//!
//! A profile's revocation names the instant it becomes effective, so it covers
//! the signatures its versions produced at or after that instant; a signature's
//! own revocation names no such instant, so a revoked signing job's signature is
//! untrusted whenever it was made. A CERTIFICATE is covered by the revocation of
//! the signing profile version it is the signing material of: that material is
//! what the version's signatures were made under, so the record that ends trust in
//! them ends trust in the certificate they were made with, from the same instant.
//! Which certificate a request's hash identifies is decided by the certificate's
//! own material, held by the service that holds the certificate
//! ([`crate::state::signing_certificates`]), so a hash naming a certificate no
//! revoked version signs with — or none the account holds at all — is answered as
//! a certificate that is simply not revoked.
//!
//! A revocation check is a security decision, so IAM decides the call before
//! anything is read: the action is `signer:GetRevocationStatus` and the resource
//! is the signing profile the request's `profileVersionArn` belongs to (see
//! [`crate::state::authorization`]), and a caller whose identity-based policies
//! refuse it is answered the modelled `AccessDeniedException` rather than a
//! revocation list. The one thing decided ahead of that is a constraint the
//! route's published contract declares (below), because the framework refuses
//! such a constraint before a handler of the route runs at all.
//!
//! `certificateHashes` is `@required` and bound to the query string, where a list
//! carrying no entries and an absent one are the same request, so a request that
//! supplies nothing for it is refused the way this service words that refusal
//! ([`crate::service::missing_list_member_constraint`]) rather than as a value
//! that was null.
//!
//! A `platformId` outside the character class the route's published contract
//! declares for it, and a `certificateHashes` entry outside the length that
//! contract declares for an ENTRY, are refused for those constraints
//! ([`crate::state::omitted_published_constraint_refusal`]) before anything else
//! this handler decides: a constraint the contract declares is refused by the
//! framework's boundary walk before any handler of the route runs, and this
//! service's own copy of the operation declares neither of them, so both checks
//! are taken at that same point here — ahead of the rules below and ahead of the
//! IAM decision, so the catalog only ever decides about ids that are platform ids,
//! the identifier band below only ever decides about entries the route takes, and
//! either endpoint of the route refuses one request for the same member. A request
//! that violates one of them BESIDE a constraint this copy of the model DOES carry
//! is refused by that walk before this handler runs at all, so those same clauses
//! are stated beside the walk's own at the boundary itself, in the model's member
//! order (`crate::service`'s gate over this operation).
//!
//! Every other value this read cannot act on is refused for the VALUE it
//! carried, named by the member that carried it
//! ([`crate::state::invalid_member_message`]): an id the published catalog holds
//! no platform for, and a `profileVersionArn` or `jobArn` that is not an ARN of
//! the kind of resource its member names. The two members the request asks ABOUT
//! are judged on their own values too — a `signatureTimestamp` the service's
//! present time has not reached names no signature that can exist, and a
//! `certificateHashes` entry that is no certificate identifier names no
//! certificate ([`crate::state::certificate_hashes_refusal`]) — so a request
//! whose identifiers are malformed is told so rather than told that nothing it
//! named is revoked.
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `GetRevocationStatus::new(engine)` and drives it through the centralized request walk:
//! deserialize → validate → `handle` → serialize. You write ONLY the `handle` body.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request — so
//! engine access is guaranteed by the time any request runs. Reach the store through
//! [`crate::state::service_state`] and read and write it through the guard it hands back:
//!
//! ```ignore
//!     let state = crate::state::service_state(&*self.engine)
//!         .ok_or(/* a modelled server error */)?;
//!     state.lock().your_field = /* ... */;
//! ```
//!
//! `ctx` ([`smithy_server_runtime::OperationContext`]) carries request metadata only —
//! headers, URI, method, and anything middleware placed in `ctx.parts().extensions`.
//! The engine is NOT reached through `ctx`.
//!
//! @generated by the emulator core scaffold op-stub generator.
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `GetRevocationStatus`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-signer-wallabyservice/smithy-model/com-amazonaws-signer-wallabyservice.json")
//! ```
//!
//! Retrieves the revocation status of one or more of the signing profile, signing job, and
//! signing certificate.
//!
//! ## Input
//!
//! * `certificateHashes` (CertificateHashes) **required** — A list of composite signed hashes
//!   that identify certificates. A certificate identifier consists of a subject certificate
//!   TBS hash (signed by the parent CA) combined with a parent CA TBS hash (signed by the
//!   parent CA’s CA). Root certificates are defined as their own CA. The following example
//!   shows how to calculate a hash for this parameter using OpenSSL commands: openssl
//!   asn1parse -in childCert.pem -strparse 4 -out childCert.tbs openssl sha384 <
//!   childCert.tbs -binary > childCertTbsHash openssl asn1parse -in parentCert.pem -strparse
//!   4 -out parentCert.tbs openssl sha384 < parentCert.tbs -binary > parentCertTbsHash xxd -p
//!   childCertTbsHash > certificateHash.hex xxd -p parentCertTbsHash >> …
//! * `jobArn` (Arn, len 20..2048) **required** — The ARN of a signing job.
//! * `platformId` (PlatformId) **required** — The ID of a signing platform.
//! * `profileVersionArn` (Arn, len 20..2048) **required** — The version of a signing profile.
//! * `signatureTimestamp` (Timestamp) **required** — The timestamp of the signature that
//!   validates the profile or job.
//!
//! ## Output
//!
//! * `revokedEntities` (RevokedEntities) — A list of revoked entities (including zero or more
//!   of the signing profile ARN, signing job ARN, and certificate hashes) supplied as input
//!   to the API.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — You do not have sufficient access to perform this
//!   action.
//! * `InternalServiceErrorException` (HTTP 500) — An internal error occurred.
//! * `TooManyRequestsException` (HTTP 429) — The allowed number of job-signing requests has
//!   been exceeded. This error supersedes the error ThrottlingException.
//! * `ValidationException` (HTTP 400) — You signing certificate could not be validated.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `GetRevocationStatusError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-signer-wallabyservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `GetRevocationStatusError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.signer#GetRevocationStatus")]
#[derive(Debug)]
pub enum GetRevocationStatusErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServiceErrorException(InternalServiceErrorException),
    TooManyRequestsException(TooManyRequestsException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::get_revocation_status::GetRevocationStatusError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type GetRevocationStatusError = crate::scaffolded::Scaffolded<GetRevocationStatusErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<GetRevocationStatusErrorModeled> for GetRevocationStatusError {
    fn from(modeled: GetRevocationStatusErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `GetRevocationStatus` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct GetRevocationStatus<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> GetRevocationStatus<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for GetRevocationStatus<Eng>
{
    type Input = GetRevocationStatusInput;
    type Output = GetRevocationStatusOutput;
    type Error = GetRevocationStatusError;

    const NAME: &'static str = "GetRevocationStatus";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_REVOCATION_STATUS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_REVOCATION_STATUS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // FIRST, before anything this handler decides: a constraint the ROUTE's
        // published contract declares on a member is refused by the framework's
        // boundary walk, which runs before any handler of that route — so it
        // preempts every rule a handler takes, this operation's own rules and its
        // IAM decision alike. Two of this route's constraints are ones this
        // service's own copy of the operation declares NEITHER of — the character
        // class of `platformId` (`@pattern` on the data plane's copy,
        // [`crate::state::REVOCATION_PLATFORM_ID_PATTERN`]) and the length of a
        // `certificateHashes` ENTRY (`@length` on the element of that copy's list,
        // [`crate::state::REVOCATION_CERTIFICATE_HASH_MIN_LENGTH`]) — so the checks
        // the framework would have taken are taken here, at the same point in the
        // order and in the one envelope that walk would have stated them in: a
        // value outside the class is not a platform id at all and names no
        // platform, an entry outside that length is not an entry this route takes,
        // and one request is refused for the same member at either endpoint of the
        // route.
        //
        // This is the request whose OTHER published constraints that walk admitted.
        // One that violates these BESIDE a constraint this copy of the model does
        // carry never reaches this handler — the walk refuses it first — so its
        // clauses are stated beside the walk's own, at the boundary itself
        // (`crate::service`'s gate), out of the same violations this call states
        // ([`crate::state::omitted_published_constraint_violations`]). Either way
        // the clause, the member it names and its place in the model's member order
        // are the same, which is what makes the two endpoints of the route answer
        // one request alike.
        if let Some(message) = crate::state::omitted_published_constraint_refusal(
            PLATFORM_ID_QUERY,
            &input.platform_id,
            CERTIFICATE_HASHES_QUERY,
            &input.certificate_hashes,
        ) {
            return Err(validation(message));
        }

        // Signer is regional: the profile version and the signing job a request
        // names are the ones held by the region whose endpoint it was signed for,
        // and no other region's.
        let region = crate::state::request_region(ctx.parts());

        // IAM decides the call before this service looks at what the request
        // names: the action is `signer:GetRevocationStatus`, and the resource is
        // the signing profile the request's `profileVersionArn` belongs to — a
        // profile VERSION is not a resource IAM addresses on its own. A value
        // that is no version ARN of this service addresses no profile, so it is
        // judged against the all-resources form and then refused for the value
        // it carried below. The only thing decided ahead of it is the published
        // constraint above, which the boundary walk refuses before a handler of
        // this route runs at all.
        let authorized_resource = crate::state::authorization::profile_of_version_arn(
            &input.profile_version_arn,
        )
        .unwrap_or_else(|| crate::state::authorization::ANY_RESOURCE.to_string());
        crate::authorize!(
            GetRevocationStatusErrorModeled,
            &*self.engine,
            ctx,
            Self::NAME,
            &authorized_resource
        )?;

        // Every value this read is held to is judged before anything it might
        // name is resolved, in the order the model declares the members —
        // `signatureTimestamp`, `platformId`, the two ARNs, then
        // `certificateHashes` — so a request that miswrites two of them is
        // refused for the first one the model declares. Ahead of all of them sit
        // the constraints the route's published contract declares — the
        // `platformId` character class, the length of a `certificateHashes` ENTRY,
        // the two ARN lengths and the required query parameters — the ones this
        // service's own copy of the model carries refused by the framework's
        // boundary walk before this handler runs, and the two it omits taken at the
        // top of this handler, where that walk would have taken them.
        //
        // `signatureTimestamp` names when the artifact WAS signed, so an instant
        // the service's present time has not reached names no signature that can
        // exist; the rule is one-sided, since nothing here expires a signature
        // made long ago.
        if let Some(message) = crate::state::future_signature_timestamp_refusal(
            &input.signature_timestamp,
            ::std::time::SystemTime::now(),
        ) {
            return Err(validation(message));
        }

        // `certificateHashes` is `@required`, and what it requires is a
        // certificate to check — so a request that supplies the parameter but no
        // element in it is refused for what it actually did (supplied nothing),
        // not for the absence of a member it did supply. The absent-parameter
        // form of the same request is worded identically by
        // `crate::service::missing_list_member_constraint`: on the query string
        // an empty list and an absent one are the same request.
        if input.certificate_hashes.is_empty() {
            return Err(validation(crate::service::missing_list_member_constraint(
                CERTIFICATE_HASHES_QUERY,
            )));
        }

        // `platformId` names the signing platform the signature was produced on,
        // and this service publishes the WHOLE set of platforms a signature can
        // be produced on, so an id inside the published character class but
        // outside that catalog names no platform at all. The ANSWER is a refusal
        // of the request's own value — the operations that RESOLVE a platform
        // report a missing resource for the same condition, and this read reports
        // nothing about resources — so it is worded by the member that carried it
        // (see this module's header).
        if crate::state::signing_platform(&input.platform_id).is_none() {
            return Err(validation(crate::state::invalid_member_message(
                PLATFORM_ID_QUERY,
                &input.platform_id,
            )));
        }

        // Both members name a resource of THIS service, and each names a resource
        // of ONE kind: `profileVersionArn` "The version of a signing profile" and
        // `jobArn` "The ARN of a signing job". So a value that is not an ARN of
        // the SHAPE its member names — the fields an ARN of this service carries
        // plus that kind's resource form — resolves to no resource this endpoint
        // could hold and is refused for the value it carried, named by the member
        // that carried it. Shape is all that is judged: the identifiers inside an
        // ARN the caller was handed are not held to the bounds the model places
        // on the members that carry a profile name or a version directly, so an
        // ARN-shaped value is answered rather than refused. The operation models
        // no not-found, so one naming a resource this endpoint holds none of —
        // another account's, another region's, a name or id nothing was created
        // under — is answered as a resource that is simply not revoked.
        if crate::state::profile_version_in_arn(&input.profile_version_arn).is_none() {
            return Err(validation(crate::state::invalid_member_message(
                PROFILE_VERSION_ARN_QUERY,
                &input.profile_version_arn,
            )));
        }
        if crate::state::job_region_and_id_in_arn(&input.job_arn).is_none() {
            return Err(validation(crate::state::invalid_member_message(
                JOB_ARN_QUERY,
                &input.job_arn,
            )));
        }

        // `certificateHashes` last, as the model declares the member last, and
        // only over entries the published length already admitted (above). An
        // entry IDENTIFIES a certificate — the subject certificate's TBS hash
        // followed by its parent CA's — so an entry that is not two hex digests
        // end to end identifies none, and the rule is applied to EVERY entry: a
        // batch whose last entry is malformed is refused for that entry rather
        // than answered as a signature nothing revoked. The number of entries is
        // capped too, so a caller learns the batch limit instead of having an
        // oversized batch silently answered.
        if let Some(message) = crate::state::certificate_hashes_refusal(&input.certificate_hashes)
        {
            return Err(validation(message));
        }

        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(
                GetRevocationStatusErrorModeled::InternalServiceErrorException(
                    InternalServiceErrorException {
                        message: Some("the signer revocation store is unavailable".to_string()),
                        // `code` unset, for the reason [`validation`] states.
                        code: None,
                    },
                )
                .into(),
            );
        };
        // A REPORT of what the store holds: the guard is taken for reading only
        // and nothing is written, so repeating the call answers the same list and
        // a later caller sees exactly what this one saw.
        //
        // "A list of revoked entities … supplied as input to the API": each one is
        // reported by the identifier the REQUEST carried for it, in the order the
        // input names them — the profile version, then the job, then the
        // certificate hashes. The answer is computed by the ONE reading of these
        // records every endpoint that serves this route shares
        // ([`crate::state::ComAmazonawsSignerWallabyserviceState::revoked_entities`]),
        // so Signer's data-plane endpoint reports the same revocations for the
        // same request.
        //
        // A certificate hash is answered on these same records: the certificate a
        // signature was made under is the signing material of the profile version
        // that made it, so a hash identifying the certificate of a version this
        // store revokes is reported alongside that version. WHICH certificate a
        // hash identifies is decided by the certificate's own material, which
        // belongs to the service that holds the certificate rather than to this
        // one ([`crate::state::signing_certificates`]).
        let signing_certificates =
            crate::state::signing_certificates::SigningCertificates::of_engine(&*self.engine);
        let revoked_entities = state.lock().revoked_entities(
            &region,
            &input.signature_timestamp,
            &input.profile_version_arn,
            &input.job_arn,
            &input.certificate_hashes,
            &signing_certificates,
        );

        // Always present, and empty when nothing the request named is revoked:
        // the member reports "zero or more" of the input entities, so a caller
        // reads the answer off the list itself.
        Ok(GetRevocationStatusOutput {
            revoked_entities: Some(revoked_entities),
        })
    }
}

/// The wire name of the `certificateHashes` input member, as `@httpQuery` binds
/// it (`smithy_query(query="operation",operation="GetRevocationStatus")`) — the
/// name a refusal of that member states.
///
/// `pub(crate)` because the published constraint on an ENTRY of this member is
/// judged at the request boundary as well as here — at the one point the
/// framework's walk judges the constraints this copy of the model carries
/// ([`crate::service`]) — and a member stated at two points has to be stated under
/// one name.
pub(crate) const CERTIFICATE_HASHES_QUERY: &str = "certificateHashes";

/// The wire name of the `platformId` input member, as `@httpQuery` binds it —
/// the name a refusal of that member states (`pub(crate)` for the reason
/// [`CERTIFICATE_HASHES_QUERY`] states).
pub(crate) const PLATFORM_ID_QUERY: &str = "platformId";

/// The wire name of the `profileVersionArn` input member, as `@httpQuery` binds
/// it — the name a refusal of that member states.
const PROFILE_VERSION_ARN_QUERY: &str = "profileVersionArn";

/// The wire name of the `jobArn` input member, as `@httpQuery` binds it — the
/// name a refusal of that member states.
const JOB_ARN_QUERY: &str = "jobArn";

/// The modelled 400 for a request this operation cannot act on: a
/// `signatureTimestamp` the present time has not reached, a `platformId` naming
/// no published signing platform, a member that is not an ARN of the resource it
/// names, or a `certificateHashes` carrying nothing, too many entries, or one
/// that identifies no certificate.
///
/// The body carries `message` and NOTHING else: a refusal this READ words itself states
/// what was wrong in that member, and the error's TYPE travels where the protocol puts it
/// — the `x-amzn-errortype` header and the envelope's `__type` — so the `code` member the
/// model also declares on the shape is left unset rather than filled with the shape's own
/// name, which would restate the type inside the body and show a client a member no answer
/// of this route carries. It is a rule of the ROUTE, not of this service: the data plane's
/// endpoint of `GET /revocations` words its own refusals the same way, so one request reads
/// alike at either of them, while every other operation of this service keeps the body its
/// own refusals carry. The authorization refusal is the one gate every operation here
/// shares (`crate::authorize!`), so it keeps that gate's body too.
fn validation(message: String) -> GetRevocationStatusError {
    GetRevocationStatusErrorModeled::ValidationException(ValidationException {
        message: Some(message),
        code: None,
    })
    .into()
}
