// SPDX-License-Identifier: CC0-1.0

//! How this service STATES the refusal of a request whose input breaks a constraint the
//! model declares.
//!
//! [`crate::service`] owns the SEAMS — the per-operation layer that still holds the request
//! ([`super::refused_requests`]) and `Service::override_refusal` for a refusal that reaches
//! the centralized walk anyway — and this module owns the WORDING, so the two paths cannot
//! word one constraint differently. WHAT is enforced is always the model's: every violation
//! comes from the framework's own validating walk over the built input, which reads the
//! `@length`, `@range`, `@pattern`, `@enum` and `@uniqueItems` traits codegen captured off
//! this service's model. The envelope, the member paths and every requirement sentence are
//! the fleet's one home for them ([`::service_common::validation_message`]), so a clause this
//! service states cannot drift from another service's for the same constraint.
//!
//! Four things about such a report are this API's own, and each is one rule about every
//! member of every operation rather than a case about a named member:
//!
//! * the value a clause quotes is the value the REQUEST carried, whole. The framework's walk
//!   renders a value past its own echo ceiling as a prefix plus a marker naming the byte
//!   count — wire text AWS never emits — so the clause is restored from the request by the
//!   fleet's own collecting walk (reached through [`super::refused_requests`]);
//! * a clause about a COLLECTION member quotes the collection that member HELD, rendered the
//!   way a list renders (`[<element>, <element>, …]`, `[]` for an empty one). The framework
//!   checks a `@length` ON the member, before it descends into the elements, so the only
//!   rendering it has there is the SIZE it counted — `<n> items` — a cardinality no caller
//!   sent ([`quoting_collections`]);
//! * a constraint broken by a collection's ELEMENTS is stated once at the COLLECTION MEMBER
//!   — no element position and no `member` step — with the element shape's WHOLE declared
//!   constraint set nested inside `Member must satisfy constraint: [ … ]` and the collection
//!   quoted as the value. The set is read off the MODEL, because the refusal carries only
//!   the constraints that FAILED, so one request breaking two of an element's constraints is
//!   ONE validation error about one member. A violation on the collection member ITSELF, and
//!   one on a member INSIDE a structure element, keep their own clause and their own path;
//! * a `@pattern` requirement quotes the expression WITHOUT the whole-value `^` / `$` pair
//!   the model writes around it ([`::service_common::validation::unanchored`]). Only the
//!   RENDERING drops the pair: the check ran the model's pattern as written;
//! * where one member broke its `@pattern` AND another of its requirements, the expression is
//!   stated FIRST and the other requirement behind it, with the members themselves left where
//!   the walk found them ([`::service_common::validation_message::in_pattern_first_order`]).
//!   The framework's walk reports a `@length` bound before the expression, which is the one
//!   order no recorded refusal of this service shows;
//! * a clause about a value outside an ENUMERATED TYPE lists that type's admissible values in
//!   the order the front door's own table of them is walked rather than in the order the model
//!   declares them ([`super::enum_value_sets`]). Only the order inside the clause moves.
//!
//! One member is the exception to the first of those: a member the model marks `@sensitive`
//! carries a secret the caller sent, so its clause names the member and the requirement and
//! states NO value — neither the submitted bytes nor the collection holding them. The
//! validating walk drops that value as it records the violation and the collecting walk this
//! module is fed from keeps the drop ([`super::refused_requests`]), so nothing here puts it
//! back.
//!
//! Everything else keeps the framework's own clause, verbatim.

use std::collections::HashMap;

use ::aws_smithy_schema::Schema;
use ::service_common::validation::{
    InstantRendering, PrintedMembers, PrintedStructures, SubmittedEcho,
};
use ::service_common::validation_message::{
    aws_validation_refusal_over_elements_quoting, in_pattern_first_order,
    quoting_an_empty_submitted_collection, quoting_the_submitted_collection,
};
use ::smithy_server_runtime::{Refusal, Refused, Violation};

/// How this service prints a STRUCTURE inside the value a clause quotes: the shape's name
/// over EVERY member the shape declares, in declaration order, with one the request left
/// unset stated as the fleet's unset marker.
///
/// The form the validation layer in front of this service prints a modelled structure in:
/// the recorded refusal of a collection of structures states every member of each element,
/// an unset one included.
pub(super) const PRINTED_STRUCTURES: PrintedStructures =
    PrintedStructures::MembersPrinted(PRINTED_STRUCTURE_MEMBERS);

/// The members each STRUCTURE nested inside a quoted collection of this model is printed
/// with, in the order the model declares them.
///
/// Why the list is needed at all: codegen writes a structure reached as a struct MEMBER
/// against that MEMBER's schema, which names the member and carries nothing of its target
/// shape, so the members the target declares are out of the shared walk's reach there
/// (`::service_common::validation::PrintedStructures` states that limit). A structure reached
/// as a list ELEMENT is written against its own schema and therefore needs no row here.
///
/// Source: the model —
/// `smithy_query(query="shape", shape="EnvironmentPermissionsConfigRequest,
/// EnvironmentNetworkConfigRequest,EnvironmentBackendConfigRequest,DatabaseConfigRequest,
/// WafCloudWatchLogsDeliveryConfigRequest,WafS3DeliveryConfigRequest")` — read in
/// declaration order and spelled as a clause spells a member (lowerCamel). These are the
/// structures the structure-valued collections of this model's inputs reach that way:
/// `CreateApp$DefaultEnvironmentsConfiguration` (whose element declares three of them, one of
/// which nests the fourth) and `UpdateEnvironment$WafLogConfigs` (whose element declares the
/// other two). A shape not named here is printed over the members the request SET, which is
/// the shared walk's own fail-safe.
const PRINTED_STRUCTURE_MEMBERS: PrintedMembers = &[
    (
        "EnvironmentPermissionsConfigRequest",
        &["executionRoleArn", "permissionMode"],
    ),
    (
        "EnvironmentNetworkConfigRequest",
        &["buildNetworkConnectorArn", "computeNetworkConnectorArn"],
    ),
    ("EnvironmentBackendConfigRequest", &["auth", "database"]),
    (
        "DatabaseConfigRequest",
        &["maxBackendCapacityUnits", "backupRetentionDays"],
    ),
    (
        "WafCloudWatchLogsDeliveryConfigRequest",
        &["status", "samplingRate", "scope"],
    ),
    (
        "WafS3DeliveryConfigRequest",
        &["status", "samplingRate", "scope", "bucketArn"],
    ),
];

/// How this service renders an INSTANT inside the value a clause quotes: the wire form the
/// model spells it in, which is the framework's own rendering.
///
/// No collection this model declares carries a timestamp member, so no recorded clause of
/// this service shows the other form; the framework's rendering is therefore kept rather
/// than a second one chosen.
pub(super) const PRINTED_INSTANTS: InstantRendering =
    ::service_common::validation::modelled_instant;

/// The largest single value one clause of this service may quote, stated from this MODEL
/// rather than taken from the fleet's default (16 KiB).
///
/// An AWS constraint clause quotes the value the request carried, whole, however long that
/// value was, so the ceiling has to cover a value one past the largest `@length` maximum this
/// model declares: 32768, on `AuthConfigDocument`
/// (`smithy_query(query="shape", shape="AuthConfigDocument")`), the backend's authentication
/// settings. 1 KiB of headroom past that bound keeps such a value quotable in full. It is a
/// MODEL constant, so no response is sized by the request; past it the framework's own
/// elision stands, which is the fail-safe direction.
pub(super) const MAX_QUOTED_VALUE: usize = 32 * 1024 + 1024;

/// How this service renders a FLOATING-POINT value inside the value a clause quotes: the
/// fleet's printed form.
///
/// No member of this model is floating point — every numeric member it declares is an integer
/// (`smithy_query(query="shape", shape="SamplingPercentage,MaxResults")`) — so no clause of
/// this service reaches it; the fleet's own rendering is named rather than a second one
/// written here.
pub(super) const PRINTED_FLOATS: ::service_common::validation::FloatRendering =
    ::service_common::validation_message::float_value_text;

/// The member POSITIONS the collecting walk may visit while composing the collections a
/// clause of this service quotes.
///
/// A collection renders only when every one of its children was walked, so the ceiling is
/// read off the MODEL: the largest collection this model declares in an input is
/// `CacheTagList` (`@length` 1..128, `smithy_query(query="shape", shape="CacheTagList")`) and
/// the largest one holding STRUCTURES is `IntegrationEnvironmentVariableInputList` (`@length`
/// ..50 of a four-member element,
/// `smithy_query(query="shape", shape="IntegrationEnvironmentVariableInputList")`), so a
/// request refused by either bound carries at most a couple of hundred positions in that
/// member. 1024 covers both with room for the rest of the request, and is a model constant
/// rather than a request-sized one: a caller sending more than it covers gets the framework's
/// own count summary back, which is the fail-safe direction.
pub(super) const RENDERED_POSITIONS: usize = 1024;

/// This service's wording for `violations`, or `None` when there is nothing to word.
///
/// `input_schemas` are the operation input shapes the element constraint sets are read off —
/// the one input shape of the operation the request named, from the layer that knows it — and
/// `lists` every collection that REQUEST carried, keyed by the member path the walk reports
/// that collection at and already rendered
/// (`::service_common::validation::refusing_violations_with_rendered_collections_over`). The
/// request-less seam passes neither, which leaves every clause the framework's own: a
/// collection it cannot quote is stated without its value half rather than with a value the
/// caller never sent.
pub(super) fn stated(
    violations: &[Violation],
    input_schemas: &[&'static Schema],
    lists: &HashMap<String, String>,
) -> Option<Refused> {
    if violations.is_empty() {
        return None;
    }
    let quoted = quoting_collections(violations, lists);
    // An enumerated type's value set is listed in the order the table of its admissible
    // values is walked; every other violation comes back exactly as the walk recorded it.
    let listed: Vec<Violation> = quoted
        .iter()
        .map(super::enum_value_sets::as_this_service_states_it)
        .collect();
    // One member that broke its expression AND another of its requirements states the
    // expression first; the members themselves keep the order the walk found them in.
    let stated: Vec<Violation> = in_pattern_first_order(&listed)
        .into_iter()
        .cloned()
        .collect();
    aws_validation_refusal_over_elements_quoting(
        &Refusal::Invalid(stated),
        input_schemas,
        ::service_common::validation::unanchored,
        |collection| lists.get(collection).cloned(),
    )
}

/// This service's wording for a refusal that reached the seam holding the violations ALONE —
/// `Service::override_refusal` — or `None` for anything that is not a constraint refusal.
///
/// The same body, asked without the request: the clauses, the envelope, the member paths and
/// the `@pattern` rendering are the ones [`stated`] gives them, so a refusal reads the same
/// whichever seam answered it, and the one thing only the request can supply — the collection
/// a clause quotes — is left out rather than guessed.
pub(super) fn stated_without_the_request(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        // An authentication refusal is not an input-constraint failure: it keeps the
        // framework's own wording.
        return None;
    };
    stated(violations, &[], &HashMap::new())
}

/// `violations` with every clause about a COLLECTION member quoting the collection the
/// request carried, where the framework's walk stored its own summary of that collection's
/// SIZE in place of a value.
///
/// Both restorings are the fleet's own, called rather than restated:
///
/// * a collection the collecting walk rendered is quoted from that rendering
///   ([`quoting_the_submitted_collection`]); a collection it could not render in full
///   contributes no entry, so the framework's summary stands, which is the fail-safe
///   direction;
/// * EMPTY is the one collection the summary alone determines — `0 items` is `[]` — so it is
///   stated with no request at all ([`quoting_an_empty_submitted_collection`]), which is what
///   lets a refusal reaching the request-less seam state it too.
///
/// Nothing else about a clause is touched: a violation whose stored value is already the
/// caller's own bytes is returned exactly as the walk recorded it.
fn quoting_collections(
    violations: &[Violation],
    lists: &HashMap<String, String>,
) -> Vec<Violation> {
    violations
        .iter()
        .cloned()
        .map(|violation| {
            let quoted = match lists.get(&violation.path) {
                Some(rendered) => {
                    quoting_the_submitted_collection(violation, SubmittedEcho::Rendered(rendered.clone()))
                }
                None => violation,
            };
            quoting_an_empty_submitted_collection(quoted)
        })
        .collect()
}
