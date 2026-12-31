// SPDX-License-Identifier: CC0-1.0

//! The one half of a constraint refusal of this service that [`super::validation`] cannot
//! state: the VALUE a clause quotes.
//!
//! # The rule
//!
//! A value outside a constraint the model declares is refused before any handler runs, over
//! one clause per violation, each naming the value that was rejected, the member path it sat
//! at and the requirement it failed. The value is the only place the request's own input is
//! reported back, so a client comparing it against what it sent has to see its own input —
//! whatever that input was, and however long.
//!
//! Two kinds of value the framework's own walk has no text for:
//!
//! * a `@length` on a COLLECTION is checked ON THE MEMBER, before the walk descends into the
//!   elements, so the only rendering it has for the rejected value is a SUMMARY of its size —
//!   `<n> items` (`vendor/smithy-schema-server/src/constraints.rs`) — which is not a value any
//!   caller sent. AWS states the collection itself there, as its bracketed elements: `Value
//!   '[<element>, <element>, …]' at '<member>' failed to satisfy constraint: Member must have
//!   length less than or equal to <max>`.
//! * a value longer than that walk's own echo ceiling is stored on the violation ALREADY
//!   elided, as a short prefix followed by `... [<n> bytes]`, which is wire text AWS never
//!   emits: an AWS clause quotes the value the request carried in full.
//!
//! # Why a per-operation layer
//!
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is
//! handed the violations alone and never the request they were found in, so neither value
//! can be recovered there. [`QuotingSubmittedValues`] is where it is: a per-operation
//! wrapper, which has the request and can re-read it.
//!
//! Nothing is re-implemented and no check is repeated in other words: the violations and
//! the submitted values come from the tree's shared collecting walk
//! (`service_common::validation::refusing_violations_with_echoes_over_rendering_up_to`,
//! which runs the protocol's own deserializer and the framework's own `constraints::validate`
//! and owns every bound on what one clause may quote), the restoring rules are
//! `service_common::validation_message::quoting_the_submitted_collection` and
//! `::quoting_the_whole_submitted_value`, the whole message is the one
//! [`super::validation::refused`] words for every other refusal of this service, and the
//! status and the wire envelope come from the framework's own refusal channel. A refusal with
//! no such clause is left to that channel untouched, so a request this layer changes nothing
//! about is answered exactly as before.
//!
//! The RULE and every rendering are therefore shared; what is local is the few lines of
//! wrapper that reach them, as they are in the sibling services that have their own clause
//! renderings to apply (`service-com-amazonaws-cloudhsmv2-baldrapiservice`,
//! `service-com-amazonaws-directoryservicedata-directoryservicedata`,
//! `service-com-amazonaws-route53domains-route53domains-v20140515` and
//! `service-com-amazonaws-cognitoidentity-awscognitoidentityservice` each carry one). The
//! tree's turnkey wrapper (`service_common::submitted_collections::StatedClauseTable` over
//! `QuotingSubmittedCollections`) states each clause with the FRAMEWORK's own wording,
//! which would drop the three restatements [`super::validation`] owns — the published
//! `@pattern` expression, the wider expression a resource-id member publishes and the values
//! an enumerated type is listed with — from any refusal that also carries one of
//! them, and it walks the request under the shared walk's own position ceiling rather than
//! one computed from this model's declared list maxima ([`MAX_ECHOED_POSITIONS`]). Both are
//! why this service words the whole refusal through its own seam instead.
//!
//! # Which clauses quote their value, and which state the requirement alone
//!
//! A clause quotes the COLLECTION the request carried wherever the walk can render it: a list
//! of scalars as its bracketed elements, a list of STRUCTURES as the structures their shape
//! prints (`<Shape>(<member>=<value>, …)` over the members the request set). What the walk
//! renders as nothing, and what a clause therefore states the requirement alone for, is a
//! value the model marks `@sensitive` — and with it every collection holding one (`TagList`
//! of `Tag`, whose `key` and `value` are `@sensitive`, and `TagKeyList` of `TagKey`) — so the
//! one place such a value could still be disclosed states none. A map renders as nothing too.
//!
//! Every OTHER clause quotes the whole value the request carried wherever the framework
//! elided it, which is a property of the value's LENGTH and not of the member: a member the
//! model declares longer than that walk's ceiling has such a value, whichever member it is. A
//! violation whose value that walk WITHHELD — a `@sensitive` member's, dropped as the
//! violation was recorded — is never restored, in either rendering.
//!
//! Both are the fail-safe direction: the clause still names the member, the requirement
//! and the bound that was broken.

use ::std::sync::Arc;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::service_common::validation::refusing_violations_with_echoes_over_rendering_up_to_withholding_sensitive;
use ::service_common::validation_message::{
    quoting_the_submitted_collection, quoting_the_whole_submitted_value,
};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, OperationRoutingTable, Refusal,
    Service, Violation,
};

/// The largest `@length` maximum a list a clause quotes declares: `RoleArnList` is
/// `@length(0, 250)` and `ManagedPolicyList` `@length(0, 50)`
/// (`smithy_query(query="shape", shape="RoleArnList,ManagedPolicyList")`).
const LARGEST_QUOTED_LIST_MAXIMUM: usize = 250;

/// The largest `@length` maximum an ELEMENT of such a list declares: `RoleArn` is
/// `@length(1, 1011)` (`smithy_query(query="shape", shape="RoleArnList,RoleArn")`).
const LARGEST_QUOTED_ELEMENT: usize = 1_011;

/// The largest `@length` maximum a SCALAR member of this model declares:
/// `SourceData$x509CertificateData` is `@length(1, 204800)`
/// (`smithy_query(query="shape", shape="SourceData")`), the certificate bundle a trust
/// anchor holds, which is far above every other string this model bounds.
const LARGEST_QUOTED_SCALAR: usize = 204_800;

/// The member positions the collecting walk may visit while recording how a clause can
/// state its value.
///
/// A COLLECTION renders only when every one of its elements was walked, so a collection ONE
/// element past its declared maximum — the smallest one that breaks the bound at all — has to
/// be reachable within this count, past every other position the same request can fill. The
/// count is therefore the sum over every bounded collection the wrapped inputs declare
/// (`smithy_query(query="shape", shape="CreateProfileRequest,UpdateProfileRequest,CreateTrustAnchorRequest,UpdateTrustAnchorRequest,PutNotificationSettingsRequest,ResetNotificationSettingsRequest")`),
/// plus the scalar members such a request also carries.
///
/// Computed from the model's own declared maxima, so the ceiling is a model constant and no
/// response is sized by the request; the per-message byte bound stays the shared walk's, and
/// a value past [`MAX_QUOTED_VALUE`] keeps the framework's summary or elision.
const MAX_ECHOED_POSITIONS: usize = ROLE_ARNS_POSITIONS
    + MANAGED_POLICIES_POSITIONS
    + TAGS_POSITIONS
    + NOTIFICATIONS_POSITIONS
    + NOTIFICATION_KEYS_POSITIONS
    + SCALAR_POSITIONS;

/// What one collection past its maximum fills: its own position, and one per position each
/// of its elements fills — a scalar element one, a structure element its own plus one per
/// member its shape declares.
const fn collection_positions(maximum: usize, element_positions: usize) -> usize {
    1 + (maximum + 1) * element_positions
}

/// `roleArns`: `RoleArnList` is `@length(0, 250)` of the scalar `RoleArn`.
const ROLE_ARNS_POSITIONS: usize = collection_positions(LARGEST_QUOTED_LIST_MAXIMUM, 1);

/// `managedPolicyArns`: `ManagedPolicyList` is `@length(0, 50)` of a scalar.
const MANAGED_POLICIES_POSITIONS: usize = collection_positions(50, 1);

/// `tags`: `TagList` is `@length(0, 200)` of `Tag`, which declares two members.
const TAGS_POSITIONS: usize = collection_positions(200, 1 + 2);

/// `notificationSettings`: `NotificationSettings` is `@length(0, 50)` of
/// `NotificationSetting`, which declares four members.
const NOTIFICATIONS_POSITIONS: usize = collection_positions(50, 1 + 4);

/// `notificationSettingKeys`: `NotificationSettingKeys` is `@length(0, 50)` of
/// `NotificationSettingKey`, which declares two members.
const NOTIFICATION_KEYS_POSITIONS: usize = collection_positions(50, 1 + 2);

/// The scalar members one wrapped input can carry beside its collections:
/// `CreateProfileRequest` declares the most (nine), of which seven are scalars, and
/// `CreateTrustAnchorRequest` five; a round dozen covers either with room to spare.
const SCALAR_POSITIONS: usize = 12;

/// The largest value one clause of this service quotes.
///
/// A clause quotes the value that BROKE the requirement it states, so the ceiling is read
/// off the largest such value this model admits — which is the longer of
///
/// * a list one element past its declared maximum, rendered as its bracketed elements:
///   `[<element>, <element>, …]` over `LARGEST_QUOTED_LIST_MAXIMUM + 1` elements of
///   `LARGEST_QUOTED_ELEMENT` characters, each but the first behind a two-character
///   separator, inside two brackets;
/// * a scalar one character past its declared maximum.
///
/// Both are MODEL constants, so no response is sized by the request: a value past this
/// ceiling keeps the framework's own elision, and a collection past it the framework's own
/// count summary, which is the fail-safe direction.
pub const MAX_QUOTED_VALUE: usize = {
    let list = (LARGEST_QUOTED_LIST_MAXIMUM + 1) * (LARGEST_QUOTED_ELEMENT + 2) + 2;
    let scalar = LARGEST_QUOTED_SCALAR + 1;
    if list > scalar {
        list
    } else {
        scalar
    }
};

/// How ONE operation's own constraints refuse a request, paired with how a clause can
/// state each value it is about: the only thing about the wrapper below that is per
/// OPERATION, taken as a function pointer so the wrapper, its future and the whole clause
/// walk below are compiled ONCE for every operation this layer serves rather than once per
/// operation. An emulator links every operation of every service at once, so a body a
/// wrapper carries is paid for per wrapped operation in it.
type RefusingRequest = fn(
    &dyn ::smithy_server_runtime::ServerHttpProtocol,
    &RtRequest,
    usize,
    usize,
) -> Vec<(Violation, ::service_common::validation::SubmittedEcho)>;

/// One modelled operation, served so that a constraint clause states the value the request
/// carried.
///
/// It makes no routing decision and holds no state of its own: the operation it wraps is
/// the one the generated routing table names for the same key, built from the SAME shared
/// engine, and a request this wrapper does not refuse is handed to it untouched — so the
/// framework still owns the whole deserialize -> validate -> handle -> serialize sequence
/// and every status, shape and message it answers with. The wrapped operation is held
/// ERASED, beside the one function pointer that is per operation ([`RefusingRequest`]), so
/// this type is not generic and neither is anything it runs.
///
/// The cost is DELIBERATE: the request's body is read twice, here and in the operation's
/// own sequence, because the framework hands no already-built input to an operation. Only
/// the operations whose model declares a member whose value a clause has to restore pay it
/// ([`quoting_submitted_values`]).
struct QuotingSubmittedValues {
    operation: Box<dyn ErasedOperation>,
    refusing: RefusingRequest,
}

impl QuotingSubmittedValues {
    /// Wrap one operation, already constructed from the shared engine, with the refusal
    /// walk of its own input type.
    fn new<Op>(operation: Op) -> Self
    where
        Op: Operation + ErasedOperation + 'static,
    {
        Self {
            operation: Box::new(operation),
            refusing:
                refusing_violations_with_echoes_over_rendering_up_to_withholding_sensitive::<Op>,
        }
    }
}

impl ErasedOperation for QuotingSubmittedValues {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The whole refusal is decided — and the borrow of the definition it is
            // rendered through taken and dropped — BEFORE the await below:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding one across that
            // await would make this future non-`Send`.
            if let Some(refused) = quoting_refusal(self.refusing, svc, req) {
                return refused;
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not
    /// change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// The refusal `req` earns from the wrapped operation's own constraints — collected by
/// `refusing`, the one thing here that is per operation — when at least one of its clauses
/// states a value the framework had no text for; or `None`, which is every other request,
/// including one those constraints refuse only by clauses this changes nothing about, so
/// the framework's own channel answers it exactly as before.
fn quoting_refusal(
    refusing: RefusingRequest,
    svc: &dyn Service,
    req: &RtRequest,
) -> Option<RtResponse> {
    let refusing = refusing(
        svc.definition().protocol(),
        req,
        MAX_ECHOED_POSITIONS,
        MAX_QUOTED_VALUE,
    );
    let mut quoted_a_value = false;
    let mut violations: Vec<Violation> = Vec::with_capacity(refusing.len());
    for (violation, echo) in refusing {
        // A value the validating walk WITHHELD is not this layer's to put back: a
        // `@sensitive` member's value is withheld from every clause of this service, and
        // restoring it here would be the one place it could still be disclosed.
        let quoted = if violation.sensitive {
            violation.clone()
        } else {
            // The two restorations cannot both apply to one clause: a collection's count
            // summary is not an elision of the collection it counts, so each leaves the
            // other's clauses exactly as the framework wrote them.
            let collection = quoting_the_submitted_collection(violation.clone(), echo.clone());
            quoting_the_whole_submitted_value(collection, &echo)
        };
        quoted_a_value |= quoted.value != violation.value;
        violations.push(quoted);
    }
    if !quoted_a_value {
        return None;
    }
    // Every clause, the envelope over them and the error code are the ones this service
    // words every other refusal with, so the only difference from the refusal the
    // framework's own channel would have rendered is the value a clause quotes.
    let stated = super::validation::refused(&Refusal::Invalid(violations.clone()))?;
    Some(svc.definition().refusal_response(
        ::aws_smithy_schema_server::ProtocolError::Invalid(violations),
        Some(stated),
        req,
    ))
}

/// The modelled operations whose input declares a member whose value a clause has to
/// restore — a bounded list of scalars, or a scalar the model declares longer than the
/// framework's own echo ceiling — each served through the layer above and built from the
/// SAME shared engine, so a wrapped operation reads and writes the one store.
///
/// Keyed by the routing key the protocol resolves — the operation's own modelled name — so
/// a wrapped operation cannot land under a key the protocol never resolves. Every other
/// operation is absent from this table and resolves through the generated one untouched.
pub(super) fn quoting_submitted_values<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    table.add_operation(
        <crate::ops::create_profile::CreateProfile<Eng> as Operation>::NAME,
        Box::new(QuotingSubmittedValues::new(
            crate::ops::create_profile::CreateProfile::new(Arc::clone(engine)),
        )),
    );
    table.add_operation(
        <crate::ops::update_profile::UpdateProfile<Eng> as Operation>::NAME,
        Box::new(QuotingSubmittedValues::new(
            crate::ops::update_profile::UpdateProfile::new(Arc::clone(engine)),
        )),
    );
    table.add_operation(
        <crate::ops::create_trust_anchor::CreateTrustAnchor<Eng> as Operation>::NAME,
        Box::new(QuotingSubmittedValues::new(
            crate::ops::create_trust_anchor::CreateTrustAnchor::new(Arc::clone(engine)),
        )),
    );
    table.add_operation(
        <crate::ops::update_trust_anchor::UpdateTrustAnchor<Eng> as Operation>::NAME,
        Box::new(QuotingSubmittedValues::new(
            crate::ops::update_trust_anchor::UpdateTrustAnchor::new(Arc::clone(engine)),
        )),
    );
    table.add_operation(
        <crate::ops::put_notification_settings::PutNotificationSettings<Eng> as Operation>::NAME,
        Box::new(QuotingSubmittedValues::new(
            crate::ops::put_notification_settings::PutNotificationSettings::new(Arc::clone(engine)),
        )),
    );
    table.add_operation(
        <crate::ops::reset_notification_settings::ResetNotificationSettings<Eng> as Operation>::NAME,
        Box::new(QuotingSubmittedValues::new(
            crate::ops::reset_notification_settings::ResetNotificationSettings::new(Arc::clone(
                engine,
            )),
        )),
    );
    table
}
