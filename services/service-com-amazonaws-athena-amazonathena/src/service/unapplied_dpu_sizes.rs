// SPDX-License-Identifier: CC0-1.0

//! The notebook DPU SIZES a QUERY SUBMISSION states, which that submission is not held to.
//!
//! # The rule
//!
//! `EngineConfiguration$CoordinatorDpuSize` and `EngineConfiguration$DefaultExecutorDpuSize`
//! size the units of compute a NOTEBOOK SESSION asks Athena for — "a coordinator is a special
//! executor that orchestrates processing work and manages other executors in a notebook
//! session", "an executor is the smallest unit of compute that a notebook session can request
//! from Athena" — and each targets a shape whose `@range` is a single point
//! (`smithy_query(query="shape",shape="CoordinatorDpuSize,DefaultExecutorDpuSize",model_path="services/service-com-amazonaws-athena-amazonathena/smithy-model/com-amazonaws-athena-amazonathena.json")`).
//!
//! The engine configuration a QUERY SUBMISSION carries is a different thing: it "includes the
//! minimum/maximum number of Data Processing Units (DPU) that queries should use when running
//! in provisioned capacity … Default value for min is 4 and for max is Minimum of 124 and
//! allocated DPUs", and the numbers a query is sized by travel in its CLASSIFICATIONS, "the
//! name of the Classifications should be `athena-query-engine-properties`, with the only
//! allowed properties as `max-dpu-count` and `min-dpu-count`"
//! (`smithy_query(query="doc",shape="EngineConfiguration")`). So the CEILING that single-point
//! range puts on a notebook's units of compute is not a requirement of a query submission, and
//! recorded behaviour shows it unapplied there: a submission carrying a coordinator size ABOVE
//! that point is SERVED — HTTP 200 with a `QueryExecutionId` — and the query it started is
//! read, polled and fetched by the calls keyed on that id.
//!
//! The FLOOR of the same range is applied: a size has to be a positive number of units
//! whatever asks for it, and a submission below the floor is refused with the clause the walk
//! raises for it. A session start keeps the whole range: it is the call those members size,
//! and this module is asked only about the query submission.
//!
//! # Why it cannot be done in the handler
//!
//! The walk that holds a request to the model's declared constraints is model-driven and runs
//! inside the framework's own deserialize -> validate -> handle -> serialize sequence, before
//! any handler is reached. The only layer that can admit such a value is one in FRONT of that
//! sequence, which is this service's `Service::override_operation` seam: a request the walk
//! refuses, and refuses for NOTHING BUT the sizes above, is read, handled and serialized by the
//! same three steps that sequence runs with the walk between the read and the handler left out
//! ([`service_common::past_the_walk`], the workspace's one way of doing it).
//!
//! Nothing else is relaxed by standing here: a submission that breaks any other modelled
//! requirement — the floor of that same range, the page size of a read, the character class of
//! a workgroup name, the range on `MaxConcurrentDpus`, an absent `QueryString` — keeps the
//! refusal the walk raises for it, and every request this module does not serve itself is
//! handed to the wrapper every other operation of this service is served behind
//! ([`super::input_validation::REFUSAL_BODY`]), so it is routed, audited and worded exactly as
//! before.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, Operation, OperationContext, Service,
};

/// The operation whose engine configuration states those sizes without being held to their
/// range: the query submission.
///
/// Named as the routing key the protocol resolves — the key the generated routing table is
/// keyed by — so the claim below names the operation the router would have routed to.
pub(crate) const SUBMITTING_OPERATION: &str =
    <crate::ops::start_query_execution::StartQueryExecution<()> as Operation>::NAME;

/// The member path a violation about the coordinator's size carries, as a violation's path
/// spells a nested member: the lowerCamel of each member joined by a dot
/// (`aws_smithy_schema_server::constraints::path::member`).
const COORDINATOR_DPU_SIZE_PATH: &str = "engineConfiguration.coordinatorDpuSize";

/// The member path a violation about the executor's default size carries; see
/// [`COORDINATOR_DPU_SIZE_PATH`].
const DEFAULT_EXECUTOR_DPU_SIZE_PATH: &str = "engineConfiguration.defaultExecutorDpuSize";

/// Whether `violation` is the CEILING of the notebook DPU-size range, measured at one of the
/// two members a query submission states it under.
///
/// The WHOLE member path, not its last segment, and that one bound: the floor of the same
/// range is a requirement this service applies — a size is a positive number of units whatever
/// asks for it — as is a bound on any other member and every other requirement of these two
/// (they are integers, so the walk measures nothing else on them).
fn is_unapplied_dpu_size(violation: &Violation) -> bool {
    matches!(violation.kind, ViolationKind::MaxValue(_))
        && matches!(
            violation.path.as_str(),
            COORDINATOR_DPU_SIZE_PATH | DEFAULT_EXECUTOR_DPU_SIZE_PATH
        )
}

/// Whether `req` is a request for [`SUBMITTING_OPERATION`], as `definition`'s own routing
/// resolves it.
///
/// The key is read with the protocol THIS REQUEST is served in, which is the protocol the
/// router itself routes a request with, so a call in either wire form of this service
/// ([`super::rpc_wire_form`]) is claimed alike.
pub(crate) fn claims(definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> bool {
    definition
        .wire_protocol(req)
        .protocol()
        .routing_key(req)
        .is_ok_and(|key| key == SUBMITTING_OPERATION)
}

/// The query submission, served in front of the framework's constraint walk for the one class
/// of violation above (see the module docs).
///
/// Holds its own instance of the operation, because serving past the walk needs the operation's
/// own input and output types; every other request it is handed is delegated to the wrapper the
/// routing table's operations are served behind, so nothing about the ordinary path changes.
pub(crate) struct ServedPastTheDpuSizeRange<Eng> {
    /// The operation this front stands in front of, built from the shared engine.
    operation: crate::ops::start_query_execution::StartQueryExecution<Eng>,
}

impl<Eng> ServedPastTheDpuSizeRange<Eng> {
    /// Build the front from the shared engine, the way every operation of this service is
    /// built.
    pub(crate) fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self {
            operation: crate::ops::start_query_execution::StartQueryExecution::new(engine),
        }
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for ServedPastTheDpuSizeRange<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            if serves_past_the_walk::<Eng>(svc, req) {
                // `None` is a body that does not read as this operation's input at all, which
                // the framework's own sequence answers in this service's envelope. What is
                // answered here passes through the same response-level restatement every other
                // answer of this service does ([`super::input_validation::stated_response`]).
                if let Some(served) = served(&self.operation, svc, req, ctx).await {
                    return super::input_validation::stated_response(served);
                }
            }
            // Every other request: the wrapper that serves the operation the routing table
            // names — the audited one — and completes the refusal body this service words.
            super::input_validation::REFUSAL_BODY.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: standing in front of an operation must
    /// not change which schemes sign its requests.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// Whether the walk refuses `req` and everything it found is the notebook DPU-size range
/// ([`is_unapplied_dpu_size`]) — the request the three steps below serve.
///
/// The violations come from the framework's OWN deserializer and constraint walk, through the
/// one shared judgement (`service_common::past_the_walk`), so this and the walk behind it
/// cannot find a different set; they are collected in the WIRE FORM the request arrived in
/// (`ErasedServiceDefinition::wire_protocol`), because that is the codec that reads its body.
///
/// The protocol is read, used and dropped inside this one call: a borrow of the definition is
/// not `Sync`, so holding one across the handler's await would make the future non-`Send`.
fn serves_past_the_walk<Eng: Send + Sync + 'static>(svc: &dyn Service, req: &RtRequest) -> bool {
    let definition = svc.definition();
    let wire = definition.wire_protocol(req);
    ::service_common::past_the_walk::only_unapplied_requirements::<
        crate::ops::start_query_execution::StartQueryExecution<Eng>,
    >(wire.protocol(), req, is_unapplied_dpu_size)
}

/// Serve `req` past that walk, in the wire form it arrived in: the same three steps the
/// framework's sequence runs with the walk between the read and the handler left out, so what
/// is answered — the minted `QueryExecutionId` inside a 200, and every modelled error of the
/// submission — is the handler's own.
///
/// A request in the RPC form is read and answered through that form's own process-wide codec
/// ([`super::rpc_wire_form::protocol`]), which is a borrow outliving the request as the step
/// across the await needs; one in the modelled form is read through the service's own
/// declared protocol, which the shared step reads and drops around that await itself.
async fn served<Eng: Send + Sync + 'static>(
    operation: &crate::ops::start_query_execution::StartQueryExecution<Eng>,
    svc: &dyn Service,
    req: &RtRequest,
    ctx: &OperationContext<'_>,
) -> Option<RtResponse> {
    if super::rpc_wire_form::names_the_rpc_form(req) {
        return ::service_common::past_the_walk::served_past_the_walk_through(
            super::rpc_wire_form::protocol(),
            operation,
            svc,
            req,
            ctx,
        )
        .await;
    }
    ::service_common::past_the_walk::served_past_the_walk(operation, svc, req, ctx).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A violation of `kind` at `path`, holding `value`.
    fn violation(path: &str, kind: ViolationKind, value: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    /// RULE: only the CEILING of the `@range` on the two notebook DPU-size members of a query
    /// submission's engine configuration goes unapplied. Its floor, another class on the same
    /// member, the same class on another member, and every other requirement of the request
    /// keep the refusal the walk raised for them.
    #[test]
    fn only_the_notebook_dpu_size_ceiling_goes_unapplied() {
        // (case, the violation, whether this service leaves it unapplied)
        let rows: Vec<(&str, Violation, bool)> = vec![
            (
                "a coordinator size above the modelled point",
                violation(
                    COORDINATOR_DPU_SIZE_PATH,
                    ViolationKind::MaxValue("1".to_string()),
                    "4",
                ),
                true,
            ),
            (
                "a coordinator size below the modelled point, which is the applied floor",
                violation(
                    COORDINATOR_DPU_SIZE_PATH,
                    ViolationKind::MinValue("1".to_string()),
                    "0",
                ),
                false,
            ),
            (
                "an executor size above the modelled point",
                violation(
                    DEFAULT_EXECUTOR_DPU_SIZE_PATH,
                    ViolationKind::MaxValue("1".to_string()),
                    "2",
                ),
                true,
            ),
            (
                "the concurrency the same configuration states, whose range is applied",
                violation(
                    "engineConfiguration.maxConcurrentDpus",
                    ViolationKind::MaxValue("5000".to_string()),
                    "5001",
                ),
                false,
            ),
            (
                "a page size of a read, bounded by a shape of its own",
                violation("maxResults", ViolationKind::MaxValue("50".to_string()), "51"),
                false,
            ),
            (
                "the length of a member of the same submission",
                violation(
                    "queryString",
                    ViolationKind::MinLength(1),
                    "",
                ),
                false,
            ),
            (
                "the character class of the workgroup the submission names",
                violation(
                    "workGroup",
                    ViolationKind::Pattern("^[a-zA-Z0-9._-]{1,128}$".to_string()),
                    "a workgroup",
                ),
                false,
            ),
            (
                // The notebook sizes a SESSION START states sit at a path of their own under
                // the same member name, and that call is the one those sizes size: nothing is
                // unapplied for it, and this predicate is asked only about the submission.
                "a coordinator size under a member path this submission does not carry",
                violation(
                    "configuration.engineConfiguration.coordinatorDpuSize",
                    ViolationKind::MaxValue("1".to_string()),
                    "4",
                ),
                false,
            ),
        ];
        for (case, refused, expected) in &rows {
            let actual = is_unapplied_dpu_size(refused);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected is_unapplied_dpu_size == {expected}, got {actual} for \
                 {refused:?}"
            );
        }
    }

    /// RULE: the operation this front stands in front of is the query submission, named as the
    /// routing key the table is keyed by.
    #[test]
    fn the_front_names_the_query_submission() {
        assert_eq!(
            SUBMITTING_OPERATION, "StartQueryExecution",
            "expected the query submission, got {SUBMITTING_OPERATION:?}"
        );
    }
}
