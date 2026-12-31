// SPDX-License-Identifier: CC0-1.0

//! The value set of the SCHEMA TYPE a listing filters by: a requirement this model states
//! and the service does NOT apply on the wire.
//!
//! # The rule
//!
//! `ListSchemas` "filter[s] schemas by schema type"
//! (`smithy_query(query="operation",operation="ListSchemas")` on `schemaType`), and a value
//! for that filter outside the set this model publishes is SERVED rather than refused: the
//! recorded service answers 200 and reports the relations of the requested type, which for a
//! type none of the collaboration's relations has is the empty list its required output
//! member carries. The set of schema types the service recognises is ahead of the three this
//! snapshot of the model lists, so the published set is not what decides whether the filter
//! is admissible — and because it is a filter, a type nothing matches selects nothing, which
//! is what [`crate::ops::list_schemas`] answers.
//!
//! The requirement is unapplied for THIS member only. Every other enumerated member of this
//! model keeps the refusal the walk raises for it — recorded behaviour refuses a value
//! outside the set on the listing filters `status`, `memberStatus` and `type`, among others
//! — so the judgement below is keyed to the one input member of this model that targets the
//! schema type and to the value-set class of violation alone.
//!
//! # Why a seam in front of the request walk
//!
//! No handler can admit such a value: the walk that refuses it is model-driven and runs
//! inside the framework's own deserialize -> validate -> handle -> serialize sequence, before
//! any handler is reached. The only layer that can is one in FRONT of that sequence, which
//! this service already has — [`super::modelled_refusals::InModelledEnvelope`], the door it
//! takes its pre-handler decisions at — so a request the walk refuses for nothing but this
//! requirement is served past it, through the shared home for those steps
//! ([`::service_common::past_the_walk`]), and the handler reports the relations the filter
//! selects.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::constraints::path;
use ::aws_smithy_schema_server::{Violation, ViolationKind};
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, Operation, OperationContext, Service};

use super::modelled_refusals::{served_protocol, InModelledEnvelope};

/// The member a listing carries the schema-type filter in
/// (`ListSchemasInput$schemaType`, the one input member of this model that targets
/// `SchemaType`).
const SCHEMA_TYPE_FILTER_MEMBER: &str = "schemaType";

/// Whether `violation` is the one requirement this service does not apply: the value set of
/// the schema-type filter.
///
/// Keyed on the member path and the CLASS of violation alone, so every other requirement of
/// that member — and every other enumerated member of this model — keeps the refusal the walk
/// raises. The path is compared against the framework's own spelling of a member
/// ([`path::member`]) rather than against a second rendering of it written out here.
fn unapplied_value_set(violation: &Violation) -> bool {
    matches!(violation.kind, ViolationKind::EnumValue(_))
        && violation.path == path::member(SCHEMA_TYPE_FILTER_MEMBER)
}

/// The operation whose request may carry that filter, standing in FRONT of this service's
/// refusal envelope: a request the walk refuses for nothing but the unapplied value set
/// ([`unapplied_value_set`]) is read, handled and serialized by the same three steps the
/// framework's own sequence runs, so the handler reports what the filter selects; every other
/// request is handed to [`InModelledEnvelope`], which refuses it in this model's own
/// `ValidationException` or serves it through the generated sequence.
///
/// Only ONE operation is wrapped, so the judgement and those three steps are compiled for one
/// operation rather than for each of this service's hundred.
pub struct ServedPastTheWalk<O> {
    /// The operation itself, for the three steps this seam runs in front of the envelope.
    operation: O,
    /// This service's refusal envelope around the same operation, which is what every request
    /// not served past the walk goes through.
    inner: InModelledEnvelope,
}

impl<O> ServedPastTheWalk<O> {
    /// Stand in front of one already-wrapped operation, holding the operation itself for the
    /// steps this seam runs.
    ///
    /// `operation` and the one `inner` wraps are built from the SAME shared engine, which is
    /// the store: two instances of one operation read and write the same state.
    pub fn new(operation: O, inner: InModelledEnvelope) -> Self {
        Self { operation, inner }
    }
}

impl<O> ErasedOperation for ServedPastTheWalk<O>
where
    O: Operation + ErasedOperation,
{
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
            if serves_past_the_walk::<O>(svc, req) {
                // `None` is a body that does not read as this operation's input at all,
                // which the sequence behind this seam answers in this service's envelope.
                if let Some(served) = ::service_common::past_the_walk::served_past_the_walk(
                    &self.operation,
                    svc,
                    req,
                    ctx,
                )
                .await
                {
                    return served;
                }
            }
            self.inner.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: standing in front of an operation must
    /// not change which schemes sign its requests.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.inner.auth_schemes()
    }
}

/// Whether the walk refuses `req` and everything it refuses it for is the unapplied value set
/// — the request the three steps above serve.
///
/// The violations come from the framework's OWN deserializer and constraint walk, through the
/// one shared judgement (`service_common::past_the_walk`), so this and the walk behind it
/// cannot find a different set. The requirement this model's own expressions state and no
/// engine of this tree applies from their text ([`super::modelled_patterns`]) is asked for
/// too: a request outside THAT keeps the refusal this service states for it.
fn serves_past_the_walk<O: Operation>(svc: &dyn Service, req: &RtRequest) -> bool {
    let protocol = served_protocol(svc);
    ::service_common::past_the_walk::only_unapplied_requirements::<O>(
        protocol,
        req,
        unapplied_value_set,
    ) && ::service_common::unapplied_patterns::violations_outside_the_applied_class::<O>(
        protocol,
        req,
        super::modelled_patterns::applied_class,
        &[],
    )
    .is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation at `path` of class `kind`, as the walk builds one.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("VIEW".to_string()),
            sensitive: false,
        }
    }

    /// The value set the walk reports for a schema type (model shape `SchemaType`:
    /// `smithy_query(query="shape",shape="SchemaType")` reports TABLE, ID_MAPPING_TABLE and
    /// INTERMEDIATE_TABLE).
    fn published() -> ViolationKind {
        ViolationKind::EnumValue(
            ["TABLE", "ID_MAPPING_TABLE", "INTERMEDIATE_TABLE"]
                .iter()
                .map(|value| (*value).to_string())
                .collect(),
        )
    }

    /// RULE: only the value set of the schema-type FILTER goes unapplied; every other
    /// requirement of that member, and the value set of every other enumerated member of this
    /// model, keeps the walk's own refusal.
    #[test]
    fn only_the_schema_type_filters_value_set_is_unapplied() {
        let cases: Vec<(&str, Violation, bool)> = vec![
            (
                "a schema type outside the published set",
                violation("schemaType", published()),
                true,
            ),
            (
                "the collaboration status filter outside its set",
                violation("status", published()),
                false,
            ),
            (
                "a member status filter outside its set",
                violation("memberStatus", published()),
                false,
            ),
            (
                "a change request type outside its set",
                violation("type", published()),
                false,
            ),
            (
                "an analysis rule type inside a list, outside its set",
                violation("analysisRuleTypes.1.member", published()),
                false,
            ),
            (
                "the schema type past a length some other member declares",
                violation("schemaType", ViolationKind::MaxLength(64)),
                false,
            ),
            (
                "a collaboration identifier outside its declared pattern",
                violation(
                    "collaborationIdentifier",
                    ViolationKind::Pattern("^[0-9a-f]{8}$".to_string()),
                ),
                false,
            ),
            (
                "a page size above the declared maximum",
                violation("maxResults", ViolationKind::MaxValue("100".to_string())),
                false,
            ),
            (
                "a required member the request left out",
                violation("name", ViolationKind::MissingRequiredMember),
                false,
            ),
        ];

        for (case, violation, expected) in &cases {
            let actual = unapplied_value_set(violation);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected unapplied_value_set == {expected}, got {actual}"
            );
        }
    }
}
