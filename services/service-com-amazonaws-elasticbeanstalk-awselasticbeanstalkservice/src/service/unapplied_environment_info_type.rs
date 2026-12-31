// SPDX-License-Identifier: CC0-1.0

//! The one modelled requirement this service does NOT apply to a request on the wire: the
//! value set of the enumerated type an environment-information request names the kind of
//! information in.
//!
//! # The rule
//!
//! The model declares that member as targeting an enumerated string type, and the
//! framework's constraint walk refuses every value outside that type's declared set before
//! any handler runs. Recorded behaviour shows the real service applying no such check on
//! this type: a request that names an environment nothing answers to is refused for the
//! ENVIRONMENT — `InvalidParameterValue`, in the shared not-found wording
//! ([`crate::state::missing_environment_message`]) — whatever the request said the kind of
//! information was, and a request that breaks the length bound of its `EnvironmentName`
//! beside such a value is refused for that bound ALONE, with the one clause and the count
//! of one in the envelope's prefix. So the value never earns a clause of its own, and it
//! never preempts the lookup.
//!
//! The requirement goes unapplied for the enumerated TYPE rather than for a member name or
//! an operation: a violation is recognised here by the value set it states, read off the
//! model-derived [`crate::ops::types::ENVIRONMENT_INFO_TYPE_VALUES`], so every member
//! targeting that type is treated alike in any operation and the rule cannot drift from
//! the model.
//!
//! # How a request is served past the walk
//!
//! Through the two steps `service_common` owns ([`::service_common::past_the_walk`]): the
//! judgement reads the violations from the framework's OWN deserializer and constraint
//! walk, so it cannot find a different set from the walk behind it, and a request every
//! one of whose violations is unapplied is served by the same three steps the framework's
//! sequence runs — read the input, call the handler, serialize what it answered — with the
//! walk between the read and the handler left out. A request that ALSO breaks a
//! requirement this service does apply is refused as it always was, with the unapplied
//! clauses dropped from the refusal
//! ([`crate::service::constraint_clauses`], which states the clauses), and a request that
//! breaks nothing is handed to the operation untouched.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Service, Violation, ViolationKind,
};

/// Whether `violation` states the one requirement this service does not apply: a value
/// outside the declared set of the enumerated type an environment-information request
/// names its kind of information in.
///
/// Recognised by the SET the violation states, compared as a set against the model-derived
/// value list, so neither the order the walk lists it in nor the member or operation the
/// value arrived on decides it.
pub(super) fn is_unapplied(violation: &Violation) -> bool {
    let ViolationKind::EnumValue(stated) = &violation.kind else {
        return false;
    };
    let mut stated: Vec<&str> = stated.iter().map(String::as_str).collect();
    stated.sort_unstable();
    let mut modelled: Vec<&str> = crate::ops::types::ENVIRONMENT_INFO_TYPE_VALUES.to_vec();
    modelled.sort_unstable();
    stated == modelled
}

/// One operation whose request may carry a value of that type, served past the walk when
/// the walk's whole objection to the request is that value.
///
/// Generic over the operation, because the three steps that serve a request past the walk
/// name its input shape and its handler. Only the operations whose input carries such a
/// member are filed through it ([`serve`]), so the generic body is compiled for those
/// alone; every other operation of this service is served through the clause-stating
/// wrapper directly.
struct ServedPastTheWalk<Op> {
    operation: Op,
    /// How a refused request's clauses are stated, bound to this operation's input schema
    /// — the same reading the rest of this service's operations are served through.
    served: super::constraint_clauses::ServedOperation,
}

impl<Op: Operation + ErasedOperation> ErasedOperation for ServedPastTheWalk<Op> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // Decided — and the borrow of the definition it is read through taken and
            // dropped — BEFORE the awaits below: `&dyn ErasedServiceDefinition` is not
            // `Sync`, so holding one across an await would make this future non-`Send`.
            let past_the_walk = {
                let definition = svc.definition();
                ::service_common::past_the_walk::only_unapplied_requirements::<Op>(
                    definition.protocol(),
                    req,
                    is_unapplied,
                )
            };
            if past_the_walk {
                if let Some(response) = ::service_common::past_the_walk::served_past_the_walk(
                    &self.operation,
                    svc,
                    req,
                    ctx,
                )
                .await
                {
                    return response;
                }
            }
            if let Some(response) = super::constraint_clauses::refusal(svc, req, &self.served) {
                return response;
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

/// Serve `operation` — already constructed, and already behind the audit recorder — past
/// the walk when the walk's whole objection to the request is that value.
///
/// What [`crate::service::management_events::audited_table`] wraps the two rows whose input
/// carries such a member in, so this layer is filed in one place: the audited call stays
/// INSIDE it, which is what keeps a record reporting the operation's own input and outcome.
pub(super) fn serving<O: Operation + ErasedOperation + 'static>(
    operation: O,
) -> impl ErasedOperation + 'static {
    ServedPastTheWalk {
        operation,
        served: super::constraint_clauses::ServedOperation::of::<O>(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_schema_server::constraints::path;

    /// A violation stating the enumerated type's set is the unapplied requirement whatever
    /// order the set arrives in and whichever member it is stated at; every other
    /// violation — another enum's set, a bound, an absent member — is not.
    #[test]
    fn only_that_types_value_set_is_unapplied() {
        let modelled: Vec<String> = crate::ops::types::ENVIRONMENT_INFO_TYPE_VALUES
            .iter()
            .map(|value| (*value).to_string())
            .collect();
        let reversed: Vec<String> = modelled.iter().rev().cloned().collect();
        // (case, violation, whether the requirement goes unapplied)
        let rows: Vec<(&str, Violation, bool)> = vec![
            (
                "the modelled set in the model's own order",
                Violation {
                    path: path::member("InfoType"),
                    kind: ViolationKind::EnumValue(modelled.clone()),
                    value: Some("logs".to_string()),
                    sensitive: false,
                },
                true,
            ),
            (
                "the same set stated in another order",
                Violation {
                    path: path::member("InfoType"),
                    kind: ViolationKind::EnumValue(reversed),
                    value: Some("summary".to_string()),
                    sensitive: false,
                },
                true,
            ),
            (
                "another enumerated type's set",
                Violation {
                    path: path::member("AttributeNames"),
                    kind: ViolationKind::EnumValue(vec![
                        "HealthStatus".to_string(),
                        "Color".to_string(),
                    ]),
                    value: Some("Nonsense".to_string()),
                    sensitive: false,
                },
                false,
            ),
            (
                "a subset of the modelled set",
                Violation {
                    path: path::member("InfoType"),
                    kind: ViolationKind::EnumValue(modelled[..1].to_vec()),
                    value: Some("logs".to_string()),
                    sensitive: false,
                },
                false,
            ),
            (
                "a length bound of the same operation's other member",
                Violation {
                    path: path::member("EnvironmentName"),
                    kind: ViolationKind::MinLength(4),
                    value: Some("eb3".to_string()),
                    sensitive: false,
                },
                false,
            ),
            (
                "an absent required member",
                Violation {
                    path: path::member("InfoType"),
                    kind: ViolationKind::MissingRequiredMember,
                    value: None,
                    sensitive: false,
                },
                false,
            ),
        ];

        for (case, violation, unapplied) in rows {
            assert_eq!(
                is_unapplied(&violation),
                unapplied,
                "case {case:?}: expected unapplied={unapplied}, got {:?}",
                violation.message()
            );
        }
    }
}
