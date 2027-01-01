// SPDX-License-Identifier: CC0-1.0

//! The modelled requirements this endpoint does NOT apply: the `@length` and `@range` bounds
//! its model declares for the VALUES a request carries.
//!
//! # The rule
//!
//! This endpoint admits a value outside the `@length` or `@range` bound its model declares
//! for it — a string shorter or longer than the declared length, a number below or above the
//! declared range — and serves the call. Recorded behaviour, across both halves of a request
//! and both classes of bound: a component type past its declared maximum and one submitted
//! empty are stored and echoed; a theme name past its declared maximum is stored by a create
//! and by an update, and read back by the following `GetTheme`; a page size outside the range
//! declared for a codegen-job listing is answered with the page; and a tag value under the
//! declared minimum is stored and reported by the following `ListTagsForResource`. So the
//! bounds those shapes publish are documentation bounds on this endpoint, not requirements of
//! a request.
//!
//! What this endpoint DOES hold a request to is unchanged, because none of it is such a bound:
//!
//! * a `@required` member the request leaves out, a value outside an enumerated type's value
//!   set, a value outside a declared `@pattern`, and a repeated element where the model
//!   declares uniqueness — each refused exactly as before;
//! * the bounds the layers in FRONT of this one publish for themselves, which are measured at
//!   the door and so are never reached here: the resource-tagging layer's own tag bounds
//!   ([`super::tagging_layer_bounds`]) and the app resolution of a codegen-job read
//!   ([`super::app_resolution`]);
//! * and this service's own entity rule — an entity name submitted EMPTY is refused with its
//!   own sentence ([`super::entity_names`]), so the `@length` MINIMUM of the `name` member a
//!   create or an update carries is the one bound of this class that stays applied, wherever
//!   the refusal is stated from.
//!
//! # Why a layer in front of the operation
//!
//! The walk that holds a request to the model's declared constraints is model-driven and runs
//! inside the framework's own deserialize -> validate -> handle -> serialize sequence, before
//! any handler is reached, so no handler can admit such a value. The layer that can is one in
//! FRONT of that sequence: a request the walk refuses, and refuses for NOTHING BUT bounds of
//! this class, is read, handled and serialized by the same three steps that sequence runs with
//! the walk between the read and the handler left out
//! ([`::service_common::past_the_walk`], the one home for those two steps). Every other
//! request — one breaking any other modelled requirement, and one breaking a bound of this
//! class BESIDE another requirement — is handed to the generated [`ErasedOperation::run`],
//! which owns the full sequence and every modelled refusal.
//!
//! The layer sits BEHIND the front door and in front of the operation
//! ([`super::request_validation::table`]), so every refusal the door itself states — the
//! body-shape document, the empty entity name, the tagging layer's parameters, the codegen-job
//! app resolution — is answered ahead of it and is unaffected.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, Operation, OperationContext, Service};

/// One modelled operation, served in front of the framework's constraint walk.
///
/// Wrap every operation this service serves: which members of a request carry a bound of this
/// class is read off each operation's own input schema by the framework's own walk, so one
/// wrapper covers every operation and nothing has to decide which ones to list.
pub(super) struct ServedPastValueBounds<O> {
    /// The operation this stands in front of, already built from the shared engine.
    operation: O,
}

/// `operation` served past the bounds this endpoint does not apply.
pub(super) fn past_the_value_bounds<O: Operation>(operation: O) -> ServedPastValueBounds<O> {
    ServedPastValueBounds { operation }
}

/// The wrapped operation's own modelled surface, delegated member for member: the layer stands
/// in front of one operation and is not an operation of its own, so its name, its schemas, its
/// success status and its handler are that operation's.
///
/// Stated because the shared front door keys an operation by [`Operation::NAME`] and reads each
/// violated member's binding off [`Operation::INPUT_SCHEMA`]
/// (`::service_common::front_door::FrontDoorTable::serve`), so what it is handed has to answer
/// for the operation behind this layer.
impl<O: Operation> Operation for ServedPastValueBounds<O> {
    type Input = O::Input;
    type Output = O::Output;
    type Error = O::Error;

    const NAME: &'static str = O::NAME;
    const INPUT_SCHEMA: &'static Schema = O::INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static Schema = O::OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = O::SUCCESS_STATUS;

    fn handle(
        &self,
        input: Self::Input,
        ctx: &OperationContext<'_>,
    ) -> impl std::future::Future<Output = Result<Self::Output, Self::Error>> + Send {
        self.operation.handle(input, ctx)
    }
}

impl<O: Operation + ErasedOperation> ErasedOperation for ServedPastValueBounds<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // Judged in one call that reads, uses and drops the protocol: `&dyn
            // ErasedServiceDefinition` is not `Sync`, so holding one across the await below
            // would make this future non-`Send`.
            if self.serves_past_the_walk(svc, req) {
                // `None` is a body that does not read as this operation's input at all,
                // which the framework's own sequence answers in this service's envelope.
                if let Some(served) =
                    ::service_common::past_the_walk::served_past_the_walk(&self.operation, svc, req, ctx)
                        .await
                {
                    return served;
                }
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: standing in front of an operation must
    /// not change which schemes sign its requests.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

impl<O: Operation> ServedPastValueBounds<O> {
    /// Whether the walk refuses `req` and everything it found is a bound this endpoint does
    /// not apply — the request the three steps above serve.
    ///
    /// The violations come from the framework's OWN deserializer and constraint walk, through
    /// the one shared judgement (`::service_common::past_the_walk`), so this and the walk
    /// behind it cannot find a different set.
    fn serves_past_the_walk(&self, svc: &dyn Service, req: &RtRequest) -> bool {
        let protocol = svc.definition().protocol();
        ::service_common::past_the_walk::only_unapplied_requirements::<O>(
            protocol,
            req,
            |violation| is_an_unapplied_value_bound(violation, O::INPUT_SCHEMA),
        )
    }
}

/// Whether `violation` is a bound this endpoint does not apply: a `@length` or a `@range`
/// broken by a value the request carried, at any member of any depth, in the body or outside
/// it.
///
/// `input_schema` is the serving operation's own, so the one exception — the `@length` MINIMUM
/// of the entity name a create or an update carries, which this service refuses in its own
/// sentence ([`super::entity_names`]) — is placed by the model rather than by a member name: a
/// `name` nested deeper inside the payload is some other shape's member and carries no such
/// rule.
pub(super) fn is_an_unapplied_value_bound(violation: &Violation, input_schema: &Schema) -> bool {
    matches!(
        violation.kind,
        ViolationKind::MinLength(_)
            | ViolationKind::MaxLength(_)
            | ViolationKind::MinValue(_)
            | ViolationKind::MaxValue(_)
    ) && !is_the_entity_name_minimum(violation, input_schema)
}

/// Whether `violation` is the one bound of this class that stays applied: the minimum length of
/// the entity name a create or an update carries.
fn is_the_entity_name_minimum(violation: &Violation, input_schema: &Schema) -> bool {
    matches!(violation.kind, ViolationKind::MinLength(_))
        && super::entity_names::names_the_entity(violation, input_schema)
}

#[cfg(test)]
mod tests {
    //! Which violations this layer is entered for, as a judgement over violations. That such a
    //! request is then SERVED — the create stored and echoed, the listing answered, the tag
    //! written — is held end to end by `tests/all/unapplied_value_bounds.rs`.

    use super::*;

    /// A violation of `kind` at `path`, as the framework's walk records one.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some(String::new()),
            sensitive: false,
        }
    }

    /// The input schema of one create of this service, which binds one member as the whole
    /// body and two as path labels.
    fn create_theme() -> &'static Schema {
        <crate::ops::create_theme::CreateTheme<engine::InMemoryEngine> as Operation>::INPUT_SCHEMA
    }

    /// The input schema of one listing, whose page size is bound to the query string.
    fn list_codegen_jobs() -> &'static Schema {
        <crate::ops::list_codegen_jobs::ListCodegenJobs<engine::InMemoryEngine> as Operation>::INPUT_SCHEMA
    }

    /// RULE: every `@length` and `@range` bound of a value a request carries goes unapplied,
    /// and every other modelled requirement stays applied — as does the minimum length of the
    /// entity name, which this service refuses in its own sentence.
    ///
    /// The rows differ along what the rule generalises over: the class of bound (a length
    /// minimum, a length maximum, a range minimum, a range maximum), the half of the request
    /// the value travelled in (a payload member, a member nested deeper, a path label, a query
    /// parameter, a map entry), and the classes that are not bounds at all.
    #[test]
    fn only_a_declared_length_or_range_of_a_value_goes_unapplied() {
        // (case, the input schema, the violation, whether the request is served past the walk)
        let rows: Vec<(&str, &'static Schema, Violation, bool)> = vec![
            (
                "a payload member past its declared maximum",
                create_theme(),
                violation("themeToCreate.name", ViolationKind::MaxLength(255)),
                true,
            ),
            (
                "the entity name under its declared minimum",
                create_theme(),
                violation("themeToCreate.name", ViolationKind::MinLength(1)),
                false,
            ),
            (
                "another payload member under its declared minimum",
                create_theme(),
                violation("themeToCreate.values.member.key", ViolationKind::MinLength(1)),
                true,
            ),
            (
                "a `name` nested deeper inside the payload, under its minimum",
                create_theme(),
                violation(
                    "themeToCreate.values.member.value.children.member.name",
                    ViolationKind::MinLength(1),
                ),
                true,
            ),
            (
                "a path label past its declared maximum",
                create_theme(),
                violation("appId", ViolationKind::MaxLength(20)),
                true,
            ),
            (
                "a query parameter below its declared range",
                list_codegen_jobs(),
                violation("maxResults", ViolationKind::MinValue("1".to_string())),
                true,
            ),
            (
                "a query parameter above its declared range",
                list_codegen_jobs(),
                violation("maxResults", ViolationKind::MaxValue("100".to_string())),
                true,
            ),
            (
                "a map entry's value under its declared minimum",
                create_theme(),
                violation("themeToCreate.tags.owner", ViolationKind::MinLength(1)),
                true,
            ),
            (
                "a required member left out",
                create_theme(),
                violation("themeToCreate.name", ViolationKind::MissingRequiredMember),
                false,
            ),
            (
                "a value outside a declared expression",
                create_theme(),
                violation("appId", ViolationKind::Pattern("^d[a-z0-9]+$".to_string())),
                false,
            ),
            (
                "a value outside an enumerated value set",
                create_theme(),
                violation(
                    "themeToCreate.values.member.value.value",
                    ViolationKind::EnumValue(vec!["DataStore".to_string()]),
                ),
                false,
            ),
            (
                "a repeated element where uniqueness is declared",
                create_theme(),
                violation("themeToCreate.values", ViolationKind::UniqueItems),
                false,
            ),
        ];

        for (case, schema, violation, expected) in rows {
            let actual = is_an_unapplied_value_bound(&violation, schema);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected unapplied={expected}, got {actual} for {violation:?}"
            );
        }
    }
}
