// SPDX-License-Identifier: CC0-1.0

//! The VALUE a refused constraint's clause quotes: the one the request carried, whole.
//!
//! An AWS constraint-validation message is built from the request —
//! `N validation error(s) detected: Value '<value>' at '<member path>' failed to satisfy
//! constraint: <requirement>` — and the text between the quotes is the only place a refused
//! request's own input is reported back, so a caller that parses it out again, to report which
//! target was refused or to log the rejected identifier, reads the bytes it sent. The
//! framework's constraint walk stores a RENDERING of that value on each violation instead:
//! past a ceiling of its own it keeps a prefix and appends a byte count, which is text no
//! request carried and no AWS clause states.
//!
//! Reading the value back takes the request, and the seam that words a refusal is handed the
//! violations ALONE ([`super::stated_refusal`]) — so it is read back around the OPERATION,
//! through the fleet's own wrapper for exactly this
//! ([`::service_common::quoted_refusals::QuotedRefusals`], which re-reads the request through
//! the framework's OWN machinery — the protocol's deserializer and `constraints::validate` over
//! the built input — restores the clause whose stored text IS the framework's elision of a
//! value, and then words the refusal through this service's own refusal seam and the generated
//! envelope). So nothing about which requests are refused, with what status, under which code or
//! in what sentence is decided here; only the value half of a clause moves, and only where the
//! framework rendered one. A request that breaks no modelled constraint is handed to the layer
//! behind this one untouched.
//!
//! # What this plane states about that restoration
//!
//! Two readings, both about what is NOT restored:
//!
//! * a value the validating walk WITHHELD — a `@sensitive` member's, dropped as the violation
//!   was recorded — stays withheld, so only the framework's RENDERING of a disclosed value is
//!   undone and never a redaction. This model marks no member `@sensitive`, so the two modes
//!   answer this plane's requests alike today; the reading is stated so a model revision that
//!   marks one needs no second thought.
//! * the ceilings on what one clause may quote, and on what all the clauses of one message may
//!   quote together, are the shared walk's own stated constants rather than anything the
//!   request carries, so a refusal is never sized by a request — and this plane states none of
//!   its own, because every `@length`-bounded member this model declares is far inside them:
//!   the largest maximum it states is `TargetArn`'s 2048
//!   (`smithy_query(query="shape", shape="TargetArn")`), against a default ceiling of eight
//!   times that for ONE value, so a value refused for exceeding its own member's maximum is
//!   quoted in full.
//!
//! # Why the error shape is restated here
//!
//! A refusal that wrapper renders does not pass through the framework's own deserialize ->
//! validate -> handle -> serialize sequence, so it never reaches the layer that names a
//! boundary refusal under the error shape the served operation declares
//! ([`super::refusal_shape`], which reads that operation off the scope the fleet's
//! refusal-restating wrapper opens around the sequence). [`QuotedValues`] knows which operation
//! it is serving, so it states the same rule on the way out, through that module
//! ([`super::refusal_shape::answered_for`]) rather than through a second spelling of it. The
//! restatement rewrites only a body that still names the boundary shape, so the sequence path —
//! where the layer behind this one has already restated it — is answered exactly as before.

use std::collections::HashMap;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::service_common::quoted_refusals::QuotedRefusals;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, Operation, OperationContext, Service};

/// One modelled operation, served so that every clause of a constraint refusal quotes the value
/// the request carried, under the error shape that operation declares.
///
/// The operation behind it is held ERASED by the fleet's wrapper, and the only thing this type
/// adds is the one fact that wrapper cannot know: which operation it is serving.
pub(crate) struct QuotedValues {
    /// The fleet's clause-quoting wrapper, holding the layer this plane serves every operation
    /// through and the walk that reads this operation's input back.
    quoted: QuotedRefusals,
    /// The routing key the model names the served operation by, which decides the error shape a
    /// refusal rendered by that wrapper is named under.
    operation: &'static str,
}

impl ErasedOperation for QuotedValues {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let answered = self.quoted.run(svc, req, ctx).await;
            super::refusal_shape::answered_for(self.operation, answered)
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.quoted.auth_schemes()
    }
}

/// Every modelled operation of this plane, each wrapped as above and keyed by the routing key
/// the model names it by ([`Operation::NAME`], the key the generated routing table is keyed by
/// too).
///
/// An operation left out of this table keeps the framework's own rendering of a refused value —
/// the defect this layer removes — so the table is not left to review:
/// [`tests::every_modelled_operation_is_served_with_its_values_quoted`] drives every operation
/// this model binds and fails when one of them is missing.
pub(crate) fn quoted_operations<Eng: Send + Sync + 'static>(
) -> HashMap<&'static str, Box<dyn ErasedOperation>> {
    let mut quoted: HashMap<&'static str, Box<dyn ErasedOperation>> = HashMap::new();
    macro_rules! quote {
        ($($module:ident :: $operation:ident),+ $(,)?) => {
            $({
                type Served<E> = crate::ops::$module::$operation<E>;
                let name = <Served<Eng> as Operation>::NAME;
                quoted.insert(
                    name,
                    Box::new(QuotedValues {
                        // The layer BEHIND the clause-quoting wrapper is the fleet's
                        // refusal-restating one, which this plane already serves every
                        // operation through: it resolves the operation in the generated routing
                        // table and serves it, so there is no second instance of any operation
                        // and no second store. The mode is the one the module docs state: the
                        // clause the framework rendered from a value is restored, and a value
                        // that walk WITHHELD stays withheld.
                        quoted: QuotedRefusals::over_restoring_elided_values_keeping_withheld::<
                            Served<Eng>,
                        >(Box::new(super::refusal_shape::SERVED_OPERATION_LAYER)),
                        operation: name,
                    }) as Box<dyn ErasedOperation>,
                );
            })+
        };
    }
    quote!(
        describe_job_execution::DescribeJobExecution,
        get_pending_job_executions::GetPendingJobExecutions,
        start_command_execution::StartCommandExecution,
        start_next_pending_job_execution::StartNextPendingJobExecution,
        update_job_execution::UpdateJobExecution,
    );
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every operation this model binds (`smithy_query(query="digest")`), each of which is
    /// served through the wrapper above.
    const MODELLED_OPERATIONS: &[&str] = &[
        "DescribeJobExecution",
        "GetPendingJobExecutions",
        "StartCommandExecution",
        "StartNextPendingJobExecution",
        "UpdateJobExecution",
    ];

    /// RULE: every operation the model binds is served with the values its request carried
    /// quoted, so no operation's refusal is left stating the framework's own rendering. Each
    /// name is cross-checked against the generated routing table, so a name this list spells
    /// wrongly fails here rather than silently covering nothing.
    #[test]
    fn every_modelled_operation_is_served_with_its_values_quoted() {
        let engine = ::std::sync::Arc::new(::engine::InMemoryEngine::new());
        let service = crate::EmulatedService::new(engine);
        let quoted = quoted_operations::<::engine::InMemoryEngine>();
        for operation in MODELLED_OPERATIONS {
            assert!(
                service
                    .definition()
                    .routing_table()
                    .get(operation)
                    .is_some(),
                "case {operation:?}: the model must bind the operation this list names"
            );
            assert!(
                quoted.contains_key(operation),
                "case {operation:?}: expected the operation served with its values quoted"
            );
        }
        assert_eq!(
            quoted.len(),
            MODELLED_OPERATIONS.len(),
            "expected exactly the modelled operations, got {:?}",
            quoted.keys().collect::<Vec<_>>()
        );
    }
}
