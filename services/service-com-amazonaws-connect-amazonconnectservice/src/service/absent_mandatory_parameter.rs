// SPDX-License-Identifier: CC0-1.0

//! The requests this service refuses for a parameter the addressed operation cannot act without
//! that the request BODY carries NO VALUE for.
//!
//! RULE: a parameter an operation cannot act without that the request carried no value for — a
//! member the body carries as JSON `null`, which is the absence of a value, or as a collection with
//! no entry, which names nothing for the operation to act on — is reported by the SERVICE, as the
//! modelled `InvalidRequestException` (HTTP 400) in the one sentence this service states for that
//! class: `Missing mandatory parameter <name>`, naming the first such parameter in the order the
//! operation judges them ([`crate::state::missing_mandatory_parameter`]). So a caller that supplied
//! no value for a parameter is told which one to supply, rather than that the resource it addressed
//! does not exist. The neighbouring classes stay where they are: a member the body OMITS ALTOGETHER
//! is a body the layer in FRONT of the operation could not read against the model, which it refuses
//! under its own shape and its own fixed sentence ([`crate::service::wire`]); a value of a class the
//! member's modelled type cannot be read from is that same layer's
//! ([`crate::service::unreadable_body`]); and a value that READS and then breaks a rule the model
//! declares — an identifier shorter than its `@length` minimum among them — is the constraint
//! refusal behind it.
//!
//! WHY it has to be answered here: a member carrying no value never reaches the operation's handler
//! as the absence it is. The codec reads `null` as the empty form of whatever the modelled type is
//! (`vendor/smithy-schema-server/src/json.rs`, whose map, list and structure reads each accept it
//! that way), so a handler is handed an empty value it cannot tell from one the caller really sent
//! — and for a `@required` member it is the codec, ahead of every handler, that owns what the
//! request carried. The framework's refusal seam behind it is handed the violations alone — no
//! request, no operation — so only a seam that is handed the REQUEST can tell these classes apart:
//! `Service::override_operation`, where the other half of this body handling already is.
//!
//! The parameters themselves are the operation's, not the model's: the name this sentence spells a
//! parameter by is the one that operation PUBLISHES for it, which is not always the member name
//! the model declares (see [`MANDATORY_BODY_PARAMETERS`]), and a parameter an operation cannot act
//! without is not always a member the model marks `@required`
//! (`crate::ops::start_contact_media_processing` judges its own, in the same sentence). What stays
//! the model's is which KEY the request carries a member under, read off that operation's own
//! generated input schema, so no wire name is written down twice.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use serde_json::{Map, Value};
use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Refused, Service};

// The modelled error this service states a parameter an operation cannot act without under, which
// every operation of this class declares — the shape `crate::state::missing_mandatory_parameter`
// builds, named where this service's other wire facts are.
use super::wire::INVALID_REQUEST_SHAPE;

/// One operation's mandatory parameters: the operation's name, its generated input schema, and
/// `(the member the model declares, the name this service's refusal spells it by)` for each
/// parameter, in the order the operation judges them.
type MandatoryParameters = (
    &'static str,
    &'static Schema,
    &'static [(&'static str, &'static str)],
);

/// The operations whose request BODY carries parameters they cannot act without
/// ([`MandatoryParameters`]).
///
/// The contact-attribute UPDATE is listed on its own recordings: a request carrying both
/// identifiers and an attribute map naming nothing is refused 400 for `ContactAttributes`, which is
/// how this operation names the `Attributes` member in that sentence — the same way the media
/// processing start names its `FailureMode` member `ProcessorFailureMode`
/// (`tests/all/mandatory_parameter_refusals.rs`). The two identifiers follow the order the model
/// declares them in, which no recording contradicts.
///
/// An operation NOT listed is one whose parameters stay with the layers in front of its handler,
/// so adding an operation to this service changes nothing about how it answers.
const MANDATORY_BODY_PARAMETERS: &[MandatoryParameters] = &[(
    "UpdateContactAttributes",
    crate::ops::types::UPDATE_CONTACT_ATTRIBUTES_INPUT_SCHEMA,
    &[
        ("InitialContactId", "InitialContactId"),
        ("InstanceId", "InstanceId"),
        ("Attributes", "ContactAttributes"),
    ],
)];

/// Whether this layer refuses `req`: the operation it addresses is one of the rows above and its
/// body carries no value for one of that operation's mandatory parameters.
pub(super) fn refuses(svc: &dyn Service, req: &RtRequest) -> bool {
    parameter_carrying_no_value(svc, req).is_some()
}

/// The name this service's refusal spells the FIRST mandatory parameter `req` CARRIED NO VALUE
/// for, or `None` when it carried a value for each — and for a request this layer says nothing
/// about: one addressing an operation no row names, one whose body is not a JSON object (which
/// names no member at all), and one whose body OMITS a mandatory parameter, which is the layer in
/// front of the operation refusing a body it could not read against the model rather than this
/// one.
fn parameter_carrying_no_value(svc: &dyn Service, req: &RtRequest) -> Option<&'static str> {
    let key = svc
        .definition()
        .wire_protocol(req)
        .protocol()
        .routing_key(req)
        .ok()?;
    let (_, input, parameters) = MANDATORY_BODY_PARAMETERS
        .iter()
        .find(|(named, _, _)| *named == key)?;
    let Ok(Value::Object(carried)) = serde_json::from_slice::<Value>(body_of(req)) else {
        return None;
    };
    parameters
        .iter()
        .find(|(member, _)| carried_with_no_value(input, &carried, member))
        .map(|(_, published)| *published)
}

/// The request's body bytes, or empty when the body is not buffered.
fn body_of(req: &RtRequest) -> &[u8] {
    req.body().bytes().unwrap_or_default()
}

/// Whether `carried` holds the member `member` of `input` AND what it holds for it is no value at
/// all — the member being looked up by the KEY the request would carry it under, which is that
/// member's `@jsonName` when the model gives one and its member name otherwise, the same lookup the
/// JSON codec performs.
///
/// Two JSON values hold nothing. `null` is the absence of a value, which is why the codec reads it
/// as the empty form of whatever the modelled type is
/// (`vendor/smithy-schema-server/src/json.rs`), and a COLLECTION WITH NO ENTRY names nothing: a map
/// carrying no pair supplies none of what the operation was to act on, so the parameter was not
/// supplied. Every other value is one the operation acts on, and a member the body does NOT carry
/// is a different refusal and not this layer's (see [`parameter_carrying_no_value`]).
///
/// A STRING holding nothing is deliberately not one of them: the emptiness of the identifiers this
/// operation takes is a bound the MODEL declares for them (`@length` min 1), so it is refused where
/// every other modelled bound of this service is, naming the member and the requirement.
fn carried_with_no_value(input: &Schema, carried: &Map<String, Value>, member: &str) -> bool {
    wire_name(input, member)
        .and_then(|key| carried.get(key))
        .is_some_and(holds_nothing)
}

/// Whether `held` holds nothing at all: `null`, or a collection naming no entry.
fn holds_nothing(held: &Value) -> bool {
    match held {
        Value::Null => true,
        Value::Object(members) => members.is_empty(),
        Value::Array(entries) => entries.is_empty(),
        Value::Bool(_) | Value::Number(_) | Value::String(_) => false,
    }
}

/// The key a request carries `member` of `input` under, or `None` for a name this operation's
/// input declares no member for.
fn wire_name<'schema>(input: &'schema Schema, member: &str) -> Option<&'schema str> {
    input
        .members()
        .iter()
        .copied()
        .find(|declared| declared.member_name() == Some(member))
        .and_then(|declared| {
            declared
                .json_name()
                .map(|name| name.value())
                .or_else(|| declared.member_name())
        })
}

/// The operation this service serves for a request carrying no value for a mandatory parameter.
///
/// An [`ErasedOperation`] rather than a response built in `Service::override_operation`, for the
/// reason the sibling layer's is ([`crate::service::unreadable_body`]): that seam hands the router
/// a BORROWED operation, and the refusal is re-derived from the same request, so one value serves
/// every such request.
pub(super) struct AbsentMandatoryParameter;

/// The one value of [`AbsentMandatoryParameter`] this service hands back.
pub(super) static ABSENT_MANDATORY_PARAMETER: AbsentMandatoryParameter = AbsentMandatoryParameter;

impl ErasedOperation for AbsentMandatoryParameter {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The same decision `Service::override_operation` made, re-derived from the same request.
        // Were a value carried after all, the request is served exactly as the generated routing
        // table would serve it rather than refused in words nothing decided.
        match parameter_carrying_no_value(svc, req) {
            Some(parameter) => Box::pin(std::future::ready(refusal(svc, req, parameter))),
            None => super::wire::layer().run(svc, req, ctx),
        }
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names", so a request this
        // layer refuses is authenticated exactly as the operation it addressed is: a parameter
        // carrying no value is no reason to answer an unsigned caller.
        None
    }
}

/// This service's refusal of a request that carried no value for `parameter`: the modelled
/// `InvalidRequestException` and its one sentence for that class
/// ([`crate::state::missing_mandatory_parameter`]), in the document the addressed operation's own
/// plane answers with ([`crate::service::wire::SHAPE_IN_THE_HEADER_ALONE_OPERATIONS`]).
///
/// The status and the envelope stay with the framework's refusal channel, which owns them: a
/// refused request is a 400 rendered in the envelope of the protocol `req` is served in. The
/// violation list is empty because no value of the request was refused — what the body held for
/// that parameter was no value at all — and the sentence names the parameter either way.
fn refusal(svc: &dyn Service, req: &RtRequest, parameter: &str) -> RtResponse {
    let stated = crate::state::missing_mandatory_parameter(parameter);
    super::wire::as_the_shape_in_the_header_alone(::service_common::front_door::worded_rejection(
        svc,
        req,
        Vec::new(),
        Refused {
            code: INVALID_REQUEST_SHAPE.to_string(),
            message: stated.message.unwrap_or_default(),
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a parameter is this layer's refusal only where the body CARRIES it under the key the
    /// model binds it to and what it carries holds nothing — a JSON `null`, or a collection with no
    /// entry. A key the body omits is the layer in front of the operation refusing a body it could
    /// not read, and a string, however short, is a value.
    ///
    /// The rows span the members of the one operation listed, each in turn carried, omitted and
    /// carried as `null`, the map with no entry, the empty identifier, a body naming no member at
    /// all, and a key the input declares no member for.
    #[test]
    fn a_parameter_carries_no_value_only_where_what_the_body_holds_for_it_holds_nothing() {
        let input = crate::ops::types::UPDATE_CONTACT_ATTRIBUTES_INPUT_SCHEMA;
        // (case, the body, the member asked about, whether the body carries no value for it)
        let rows: [(&str, &str, &str, bool); 11] = [
            (
                "the attribute map, carried",
                r#"{"InstanceId":"i-1","InitialContactId":"c-1","Attributes":{"a":"b"}}"#,
                "Attributes",
                false,
            ),
            (
                "the attribute map, left out",
                r#"{"InstanceId":"i-1","InitialContactId":"c-1"}"#,
                "Attributes",
                false,
            ),
            (
                "the attribute map, carried as null",
                r#"{"InstanceId":"i-1","InitialContactId":"c-1","Attributes":null}"#,
                "Attributes",
                true,
            ),
            (
                "the attribute map, carried empty",
                r#"{"Attributes":{}}"#,
                "Attributes",
                true,
            ),
            (
                "the instance, carried as null",
                r#"{"InstanceId":null,"InitialContactId":"c-1","Attributes":{"a":"b"}}"#,
                "InstanceId",
                true,
            ),
            (
                "the contact, carried as null",
                r#"{"InstanceId":"i-1","InitialContactId":null,"Attributes":{"a":"b"}}"#,
                "InitialContactId",
                true,
            ),
            (
                "the instance, left out",
                r#"{"InitialContactId":"c-1","Attributes":{"a":"b"}}"#,
                "InstanceId",
                false,
            ),
            (
                "the contact, left out",
                r#"{"InstanceId":"i-1","Attributes":{"a":"b"}}"#,
                "InitialContactId",
                false,
            ),
            (
                "the instance, carried empty",
                r#"{"InstanceId":"","InitialContactId":"c-1","Attributes":{"a":"b"}}"#,
                "InstanceId",
                false,
            ),
            ("a body carrying nothing", r#"{}"#, "InstanceId", false),
            (
                "a key the input declares no member for",
                r#"{"Attribute":null}"#,
                "Attributes",
                false,
            ),
        ];
        for (case, body, member, expected) in rows {
            let Ok(Value::Object(carried)) = serde_json::from_str::<Value>(body) else {
                panic!("case {case:?}: the row's body is a JSON object");
            };
            let actual = carried_with_no_value(input, &carried, member);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected carrying-no-value={expected}, got {actual}"
            );
        }
    }

    /// RULE: every parameter of a listed operation is a member that operation's own input declares,
    /// so no row can name a member the model does not carry.
    #[test]
    fn every_mandatory_parameter_is_a_member_of_its_operations_input() {
        for (operation, input, parameters) in MANDATORY_BODY_PARAMETERS {
            for (member, published) in *parameters {
                assert!(
                    wire_name(input, member).is_some(),
                    "case {operation:?}/{member:?}: expected a member of the operation's input"
                );
                assert!(
                    !published.is_empty(),
                    "case {operation:?}/{member:?}: expected a published parameter name"
                );
            }
        }
    }
}
