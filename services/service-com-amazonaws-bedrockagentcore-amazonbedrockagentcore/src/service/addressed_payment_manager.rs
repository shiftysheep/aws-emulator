// SPDX-License-Identifier: CC0-1.0

//! The payment MANAGER a call of the payments plane addresses, resolved AHEAD of the
//! constraint walk that judges the request's own members.
//!
//! # The rule
//!
//! AWS decides a request in this order: who may reach the resource it addresses, and only
//! then what the request says. So a call naming a payment manager the account does not hold
//! is refused `AccessDeniedException` (`@httpError` 403) in this plane's one sentence
//! ([`crate::state::PAYMENT_MANAGER_NOT_FOUND_MESSAGE`]) whatever else the request carries —
//! a connector id outside its `@pattern`, a `chain` outside its enumerated set, a client
//! token outside its own pattern, a header past its `@length` — and a caller probing its
//! access is told that it has none rather than told its input is malformed. A request whose
//! manager the account DOES hold is served exactly as before, its members judged by the walk
//! and its answer computed by the handler.
//!
//! # Why a layer in front of the walk
//!
//! The framework's centralized request walk refuses every modelled constraint BEFORE any
//! handler runs, so a handler cannot take a decision that precedes it: the resolution each
//! payments handler already performs ([`crate::state::payment_manager_resolved`]) is reached
//! only by a request the walk already served. The one seam a service has ahead of that walk
//! is its routing seam ([`crate::service::EmulatedService::override_operation`]), which is
//! where this layer lives — the sibling of this service's own deserialization layer
//! ([`super::unreadable_values`]), and the same place the identities surface decides who a
//! call speaks for ([`super::resource_credential_provider_name`]).
//!
//! # Which requests it covers
//!
//! Every operation of this service whose input declares a `paymentManagerArn` — the whole
//! payments plane, its creates, its reads, its listings and its deletes alike — read off each
//! operation's OWN input schema ([`addresses_a_payment_manager`]) rather than from a list of
//! operations written here, so an operation of this plane cannot be left behind this layer
//! by accident and no operation outside it is touched. Every one of them carries the member
//! in its request BODY (source: `smithy_query(query="operation",
//! operation="CreatePaymentInstrument,GetPaymentInstrumentBalance,CreatePaymentSession")`,
//! each a `POST /payments/<operation>` with no label and no query in its URI), which is why
//! the value is read from the body here.
//!
//! Two things are deliberately left to the layers behind this one: a body this service
//! cannot READ — no JSON object, or a value no modelled member can be read from, which
//! [`super::unreadable_values`] answers ahead of this — carries no manager to resolve at all,
//! and neither does a request that names none. And the component that owns payment managers
//! being out of reach is this emulator's fault rather than the request's, which each
//! handler's own modelled server error states.
//!
//! # The one requirement that PRECEDES the resolution
//!
//! The member that NAMES the resource is itself judged first: a call whose
//! `paymentManagerArn` is absent, or outside the `@pattern` and `@length` its own shape
//! declares, names no payment manager that any account could hold, so it is the 400 this
//! surface words for that member ([`super::validation`]) and not a decision about access.
//! RECORDED: the payments surface answers that sentence for such a call and the 403 below for
//! a call whose manager ARN is well formed and names a manager the account does not hold.
//! Those requirements are read off this service's own model
//! ([`ADDRESSED_MANAGER_REQUIREMENTS`]) rather than restated here, so this layer and the walk
//! behind it cannot hold one value to two different forms.
//!
//! So does a value the request carries OUTSIDE its body: a member bound to a HEADER is part of
//! the HTTP exchange rather than of what the call says, and a value past the `@length` its own
//! shape declares is answered with this surface's own sentence for that member ahead of
//! resolving anything ([`a_header_member_past_its_length`]) — apart from the one member this
//! plane carries for observability alone ([`OBSERVABILITY_MEMBERS`]). RECORDED: a payments
//! call carrying an over-long user id beside a manager the account does not hold is answered
//! that member's sentence, while the same call carrying an over-long agent name is answered
//! the denial. Every member a payments request carries in its body OTHER than the one naming
//! the manager is judged AFTER the resolution, which is the ordering this issue is about.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::Schema;
use ::regex::Regex;
use ::serde_json::Value;
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, OperationContext, Service,
};
use ::std::sync::LazyLock;

use crate::ops::types::{AccessDeniedException, SCHEMA_ACCESS_DENIED_EXCEPTION};

/// The member every operation of this plane names the manager it addresses in.
const PAYMENT_MANAGER_ARN_MEMBER: &str = "paymentManagerArn";

/// What the member that names the manager has to carry for the value to address a manager at
/// all: the `@pattern` and the `@length` bounds its own shape declares.
#[derive(Debug)]
struct AddressedManagerRequirements {
    /// The modelled `@pattern`, compiled once. Smithy pattern semantics are a find, which is
    /// what [`Regex::is_match`] is.
    expression: Regex,
    /// The `@length` minimum in characters, `0` for a declaration that states none — the
    /// smallest length a Smithy `@length` can state.
    min_length: i64,
    /// The `@length` maximum in characters, and `None` for a declaration that states none.
    max_length: Option<i64>,
}

impl AddressedManagerRequirements {
    /// Whether `value` carries what the member declares, so it names a payment manager some
    /// account could hold.
    ///
    /// Asked through the one reading of that question this crate makes
    /// ([`super::map_entry_constraints::text_admits`]), so this layer and the constraint sets
    /// the handlers behind it apply cannot hold one value to two different forms.
    fn admits(&self, value: &str) -> bool {
        super::map_entry_constraints::text_admits(
            value,
            self.min_length,
            self.max_length,
            &self.expression,
        )
    }
}

/// What that member declares, read off this service's own model ([`super::element_constraint_sets`])
/// once: the model is a compile-time constant, so the answer cannot change while the process
/// runs.
///
/// `None` for a model that declares the member no `@pattern`, or one this crate's regex engine
/// cannot compile — in which case nothing is held back from the resolution below, which is the
/// behaviour of every other member of this plane.
static ADDRESSED_MANAGER_REQUIREMENTS: LazyLock<Option<AddressedManagerRequirements>> =
    LazyLock::new(|| {
        let modelled = &*super::element_constraint_sets::MODELLED_PATHS;
        let expression = modelled
            .declared_trait(
                PAYMENT_MANAGER_ARN_MEMBER,
                super::element_constraint_sets::PATTERN_TRAIT,
            )
            .and_then(Value::as_str)
            .and_then(|pattern| Regex::new(pattern).ok())?;
        let length = modelled.declared_trait(
            PAYMENT_MANAGER_ARN_MEMBER,
            super::element_constraint_sets::LENGTH_TRAIT,
        );
        Some(AddressedManagerRequirements {
            expression,
            min_length: length
                .and_then(|length| length.get("min"))
                .and_then(Value::as_i64)
                .unwrap_or(0),
            max_length: length
                .and_then(|length| length.get("max"))
                .and_then(Value::as_i64),
        })
    });

/// The modelled error such a call earns, and the status its `@httpError` gives it: restated
/// here because this layer serializes the error itself rather than returning it through an
/// operation's error channel.
const ACCESS_DENIED_STATUS: u16 = 403;

/// Whether the operation `req` names addresses a payment manager at all: its input declares
/// the member above, and the request carries that member in its BODY.
///
/// Read off the operation's own input schema, so the set of covered operations is the model's
/// and not a list in this file. A request naming no operation this service serves addresses
/// nothing either — the router's own routing failure to answer.
fn addresses_a_payment_manager<'r>(
    definition: &dyn ErasedServiceDefinition,
    req: &'r RtRequest,
) -> Option<(&'r str, &'static Schema)> {
    let key = definition.protocol().routing_key(req).ok()?;
    let input = super::unreadable_values::input_schema(key)?;
    declares_a_payment_manager(input).then_some((key, input))
}

/// Whether an operation's input declares the member in its BODY: a member carried in the URI,
/// in a query parameter or in a header holds no value there, so a body reader would find none.
fn declares_a_payment_manager(input: &Schema) -> bool {
    ::service_common::json_wire_values::member_by_wire_name(input, PAYMENT_MANAGER_ARN_MEMBER)
        .is_some_and(|member| {
            member.http_label().is_none()
                && member.http_query().is_none()
                && member.http_header().is_none()
        })
}

/// The payment manager `req` addresses, as its body spells it, and `None` for a request that
/// addresses none.
///
/// A member the body does not carry, one carrying `null`, one carrying a value of another
/// JSON class and a body that is no JSON object at all all name no manager: what is wrong
/// with each of those is the request's own form, which the layers behind this one report. So
/// does a value outside what the member's own shape declares, which names no manager any
/// account could hold ([`ADDRESSED_MANAGER_REQUIREMENTS`]).
fn addressed_manager(body: &[u8]) -> Option<String> {
    let Ok(Value::Object(members)) = ::serde_json::from_slice::<Value>(body) else {
        return None;
    };
    members
        .get(PAYMENT_MANAGER_ARN_MEMBER)
        .and_then(Value::as_str)
        .filter(|named| {
            ADDRESSED_MANAGER_REQUIREMENTS
                .as_ref()
                .is_none_or(|declared| declared.admits(named))
        })
        .map(ToString::to_string)
}

/// The members this plane carries for OBSERVABILITY alone, which are judged AFTER the
/// resource the call addresses rather than before it.
///
/// `agentName` is the one such member of this surface: the model documents it as "the agent
/// name associated with this request, used for observability" (source:
/// `smithy_query(query="doc", shape="CreatePaymentInstrumentRequest", member="agentName")`) —
/// it names nothing the call is addressed to and nothing it acts on, so a value past its bound
/// is reported once the call has got past the resource it addresses. Its sibling `userId`
/// names the USER the call is made for, which is part of who the call speaks for, and is
/// judged ahead of the resolution with the manager's own ARN.
///
/// RECORDED: a payments call carrying an over-long user id beside a manager the account does
/// not hold is answered that member's sentence, and the same call carrying an over-long agent
/// name is answered the denial.
const OBSERVABILITY_MEMBERS: [&str; 1] = ["agentName"];

/// Whether a member of `input` the request carries in a HEADER holds a value outside the
/// `@length` its own shape declares.
///
/// Such a member is part of the HTTP exchange rather than of what the call says, and the
/// surface states its own sentence for one past its bound ([`super::validation`]) ahead of
/// resolving anything — apart from the members this plane carries for observability alone
/// ([`OBSERVABILITY_MEMBERS`]). Which members those are, and the bound each declares, are read
/// off the operation's own input schema and this service's own model, so nothing about one
/// surface's bounds is written here.
fn a_header_member_past_its_length(
    operation: &str,
    input: &Schema,
    req: &RtRequest,
) -> bool {
    input.members().iter().any(|member| {
        let Some((name, declared)) = member.http_header().zip(member.member_name()) else {
            return false;
        };
        if OBSERVABILITY_MEMBERS.contains(&declared) {
            return false;
        }
        let Some(carried) = req.headers().get(name.value()) else {
            return false;
        };
        let length = i64::try_from(carried.chars().count()).unwrap_or(i64::MAX);
        super::element_constraint_sets::MODELLED_PATHS
            .declared_trait_under(
                operation,
                declared,
                super::element_constraint_sets::LENGTH_TRAIT,
            )
            .is_some_and(|bounds| {
                bounds
                    .get("min")
                    .and_then(Value::as_i64)
                    .is_some_and(|min| length < min)
                    || bounds
                        .get("max")
                        .and_then(Value::as_i64)
                        .is_some_and(|max| length > max)
            })
    })
}

/// The payment manager `req` addresses and the operation it asked for, for a request whose
/// manager the account holds NONE of — the one request this layer answers.
///
/// `None` is "nothing for THIS layer to refuse", which covers a request that addresses a
/// manager the account HOLDS, one that addresses none at all, one carrying a header value
/// outside its own declared bound, an operation outside this plane, and the component that
/// owns managers being out of reach (see the module docs).
fn unresolved_manager<'r, Eng: Send + Sync + 'static>(
    engine: &Eng,
    definition: &dyn ErasedServiceDefinition,
    req: &'r RtRequest,
) -> Option<(&'r str, String)> {
    let (operation, input) = addresses_a_payment_manager(definition, req)?;
    if a_header_member_past_its_length(operation, input, req) {
        return None;
    }
    let addressed = addressed_manager(req.body().bytes().unwrap_or_default())?;
    match crate::state::payment_manager_availability(engine, &addressed) {
        crate::state::PaymentManagerAvailability::Unknown => Some((operation, addressed)),
        crate::state::PaymentManagerAvailability::Held
        | crate::state::PaymentManagerAvailability::StoreUnavailable => None,
    }
}

/// The sentence refusing `req`, and `None` for a request this layer does not answer
/// ([`unresolved_manager`]).
///
/// IAM decides ahead of the service, so the call's own access decision is taken FIRST — the
/// same decision on the same resource the handler behind this layer takes
/// ([`crate::state::authorize`]) — and a caller whose policies do not allow the action is told
/// that rather than told about the manager it named. A caller IAM permits is answered the
/// plane's own denial of a manager the account holds none of. Both are this plane's modelled
/// `AccessDeniedException` at 403; only the sentence differs, which is what the caller has to
/// act on.
fn sentence<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    definition: &dyn ErasedServiceDefinition,
    req: &RtRequest,
) -> Option<String> {
    let (operation, addressed) = unresolved_manager(engine, definition, req)?;
    match crate::state::authorize(engine, ctx, operation, &addressed) {
        Err(denied) => denied
            .message
            .or_else(|| Some(crate::state::PAYMENT_MANAGER_NOT_FOUND_MESSAGE.to_string())),
        Ok(()) => Some(crate::state::PAYMENT_MANAGER_NOT_FOUND_MESSAGE.to_string()),
    }
}

/// The layer itself: the one operation this service serves a payments call that addresses a
/// manager the account does not hold.
///
/// Holds the SAME shared engine every operation of this service was constructed from, because
/// the resolution reads the store of the component that owns payment managers and a decision
/// taken ahead of the walk has no handler to read it in.
pub(crate) struct AddressedPaymentManager<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> AddressedPaymentManager<Eng> {
    /// Build the layer from the shared engine.
    pub(crate) fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: Send + Sync + 'static> AddressedPaymentManager<Eng> {
    /// Whether this layer refuses `req`, which is the one question the routing seam asks it.
    ///
    /// Decided from the request and the store alone, because that seam carries no operation
    /// context: WHICH of the two refusals above it answers is decided in [`Self::run`], where
    /// the caller the access decision is about is reachable. Both are the same modelled error
    /// at the same status, so the seam's answer does not depend on that.
    ///
    /// The cost is that a payments call is read twice — once here and once in [`Self::run`] —
    /// because the seam hands the router a BORROWED operation and carries nothing from the
    /// decision into it. It is the same re-read the sibling deserialization layer pays
    /// ([`super::unreadable_values`]), and `services/common/src/validation.rs` records the
    /// core seam that would remove it.
    pub(crate) fn refuses(&self, definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> bool {
        unresolved_manager(&*self.engine, definition, req).is_some()
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for AddressedPaymentManager<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        let definition = svc.definition();
        // The same decision the routing seam made, re-derived from the same request: this
        // layer is reached only when it answered `Some`. Were it somehow not, the request is
        // served exactly as the generated routing table would serve it rather than refused in
        // words nothing decided.
        let Some(message) = sentence(&*self.engine, ctx, definition, req) else {
            return match definition
                .protocol()
                .routing_key(req)
                .ok()
                .and_then(|key| definition.routing_table().get(key))
            {
                Some(operation) => operation.run(svc, req, ctx),
                None => Box::pin(std::future::ready(definition.routing_error_response(req))),
            };
        };
        // The MODELLED error of every operation of this plane, serialized through the same
        // protocol an operation's own error channel is serialized through, so the refusal a
        // caller reads here is the one its handler answers — the same status, the same error
        // shape on `x-amzn-errortype` and in the body's discriminator, and the same sentence.
        let refused = definition
            .wire_protocol(req)
            .protocol()
            .serialize_error(
                &AccessDeniedException {
                    message: Some(message.clone()),
                },
                &SCHEMA_ACCESS_DENIED_EXCEPTION,
                AccessDeniedException::shape_name(),
                ACCESS_DENIED_STATUS,
            )
            // The protocol writes one string member into its own envelope, so this cannot
            // fail; a codec that somehow could not is answered in the envelope the framework
            // renders a malformed request in.
            .unwrap_or_else(|error| definition.framework_error_response(error, req));
        Box::pin(std::future::ready(refused))
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names", so a request this
        // layer refuses is authenticated exactly as the operation it addressed is.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a request addresses a payment manager exactly where its body carries, for that
    /// member, a value the member's own declared `@pattern` and `@length` admit — whatever
    /// else the request carries.
    ///
    /// The rows differ along what the rule generalises over: the operation of the plane the
    /// body belongs to, the other member of the same request that is at fault, the JSON class
    /// the body carries for the member, and HOW a value falls outside what the member admits.
    #[test]
    fn only_a_named_manager_is_an_addressed_one() {
        const MANAGER: &str =
            "arn:aws:bedrock-agentcore:us-west-2:000000000000:payment-manager/one-0123456789";
        // (case, the body as it arrived, the manager it addresses)
        let rows: Vec<(&str, String, Option<&str>)> = vec![
            (
                "a create beside a connector id outside its own pattern",
                format!(r#"{{"paymentManagerArn":"{MANAGER}","paymentConnectorId":"c"}}"#),
                Some(MANAGER),
            ),
            (
                "a balance read beside a chain outside its enumerated set",
                format!(r#"{{"paymentManagerArn":"{MANAGER}","chain":"NOT_A_CHAIN"}}"#),
                Some(MANAGER),
            ),
            (
                "a session create beside a client token outside its own pattern",
                format!(r#"{{"paymentManagerArn":"{MANAGER}","clientToken":"-"}}"#),
                Some(MANAGER),
            ),
            (
                "a manager in another partition and region, which some account still holds",
                r#"{"paymentManagerArn":"arn:aws-us-gov:bedrock-agentcore:us-gov-west-1:000000000000:payment-manager/ghost-9z8y7x6w5v"}"#
                    .to_string(),
                Some(
                    "arn:aws-us-gov:bedrock-agentcore:us-gov-west-1:000000000000:payment-manager/ghost-9z8y7x6w5v",
                ),
            ),
            (
                "a manager outside the member's own pattern addresses none",
                r#"{"paymentManagerArn":"not-an-arn"}"#.to_string(),
                None,
            ),
            (
                "an ARN of another resource type addresses none",
                r#"{"paymentManagerArn":"arn:aws:bedrock-agentcore:us-west-2:000000000000:memory/one-0123456789"}"#
                    .to_string(),
                None,
            ),
            (
                "no such member",
                r#"{"clientToken":"-"}"#.to_string(),
                None,
            ),
            (
                "a null manager",
                r#"{"paymentManagerArn":null}"#.to_string(),
                None,
            ),
            (
                "an empty manager",
                r#"{"paymentManagerArn":""}"#.to_string(),
                None,
            ),
            (
                "a manager of another JSON class",
                r#"{"paymentManagerArn":7}"#.to_string(),
                None,
            ),
            ("a body that is no JSON object", "[]".to_string(), None),
            ("no body at all", String::new(), None),
        ];
        for (case, body, expected) in rows {
            let addressed = addressed_manager(body.as_bytes());
            assert_eq!(
                addressed.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {addressed:?}"
            );
        }
    }

    /// RULE: the operations this layer covers are the ones whose own input declares the
    /// member, which is the whole payments plane and nothing outside it.
    #[test]
    fn the_payments_plane_is_what_declares_the_member() {
        // (case, the input schema, whether it addresses a payment manager)
        let rows: [(&str, &Schema, bool); 8] = [
            (
                "the instrument create",
                crate::ops::types::CREATE_PAYMENT_INSTRUMENT_INPUT_SCHEMA,
                true,
            ),
            (
                "the instrument listing",
                crate::ops::types::LIST_PAYMENT_INSTRUMENTS_INPUT_SCHEMA,
                true,
            ),
            (
                "the balance read",
                crate::ops::types::GET_PAYMENT_INSTRUMENT_BALANCE_INPUT_SCHEMA,
                true,
            ),
            (
                "the session create",
                crate::ops::types::CREATE_PAYMENT_SESSION_INPUT_SCHEMA,
                true,
            ),
            (
                "the session delete",
                crate::ops::types::DELETE_PAYMENT_SESSION_INPUT_SCHEMA,
                true,
            ),
            (
                "the intent capture",
                crate::ops::types::CAPTURE_PAYMENT_INTENT_INPUT_SCHEMA,
                true,
            ),
            (
                "a memory-plane write",
                crate::ops::types::CREATE_EVENT_INPUT_SCHEMA,
                false,
            ),
            (
                "a browser-plane start",
                crate::ops::types::START_BROWSER_SESSION_INPUT_SCHEMA,
                false,
            ),
        ];
        for (case, input, expected) in rows {
            let declares = declares_a_payment_manager(input);
            assert_eq!(
                declares, expected,
                "case {case:?}: expected declares={expected}, got {declares}"
            );
        }
    }
}
