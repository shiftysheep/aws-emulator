// SPDX-License-Identifier: CC0-1.0

//! WHICH ARN member of this service is read as an ARN BEFORE the modelled constraints of
//! the request it sits in — and which is left to those constraints.
//!
//! # The rule
//!
//! WHICH stage judges the value first is a property of the OPERATION, not of the member's
//! name: an operation that reads its ARN before anything else of the request reads it
//! before the bounds too, so a value that is an ARN and is MALFORMED as the ARN that
//! operation addresses its resource by is the modelled `InvalidArn` whatever bound the
//! same value also falls outside of, and a value carrying no ARN at all is the ARN it
//! could not be read as. For every other operation the constraint walk runs FIRST: a value
//! outside a modelled bound is reported by that bound, with the member it was measured on
//! and the limit it broke, and its ARN is read by the handler that serves the request once
//! the walk has let it through.
//!
//! RECORDED, on both sides of that split. Reading the ARN first: every operation that
//! addresses an EXECUTION — an over-long `executionArn` that IS an ARN whose resource path
//! names no execution is answered with the ARN diagnosis rather than with its bound
//! (`describe-state-machine-for-execution-arn-length-bound#task#9`), and an EMPTY one,
//! which carries no ARN and no text to measure either, is answered `InvalidArn`, "Invalid
//! Arn: 'Invalid ARN prefix: '", rather than with the clause about the member's modelled
//! minimum (`describe-execution-arn-length-bounds`) — and `DescribeStateMachine`, whose
//! EMPTY `stateMachineArn` is answered with that same prefix diagnosis
//! (`stepfunctions-foreign-owner-and-empty-arn-reads-across-operations#task#33`). Reading
//! the bound first: a `mapRunArn` on `DescribeMapRun`, a `stateMachineArn` on
//! `DeleteStateMachine` and a `stateMachineVersionArn` on `DeleteStateMachineVersion` left
//! EMPTY are each answered with the clause about that member's modelled minimum, and the
//! same three members carrying a value past their modelled maximum are answered with the
//! clause about that maximum (`describe-map-run-arn-length-bounds`,
//! `states-delete-state-machine-arn-length-bounds`,
//! `states-delete-state-machine-version-arn-length-bounds`) — which is why the split is
//! stated per operation: one member name sits on operations on both sides of it.
//!
//! What is screened is the ARN's SHAPE and nothing else: a value carrying no `arn:` prefix
//! has no ARN to diagnose, so a bound it breaks is the whole answer, and the ARN's REGION
//! stays the handler's own question — both of those readings, and the empty value that is
//! the one exception to the first, are stated once in
//! [`crate::state::execution_arn_syntax`] and its state-machine counterpart, where their
//! recordings are cited.
//!
//! Every handler of this service reads its ARN member that way before it resolves anything
//! ([`crate::state::read_execution_arn`] and its siblings), so the only requests the rule
//! had to be stated for at the boundary are the ones that never reach a handler: the
//! centralized constraint walk refuses them where no handler has run. This module is that
//! one stage, applied to the member the operation being served addresses its resource by —
//! read off [`super::identity_authorization::ADDRESSED_BY`], the catalog of which member
//! each operation names its resource in, checked against the Smithy model by this crate's
//! tests — with the SHAPE half of that operation's own reader, so the boundary and the
//! handler cannot judge one ARN differently.
//!
//! The refusal it answers is the modelled `InvalidArn` (client, HTTP 400), reached
//! through the framework's refusal channel because the stage runs in front of the
//! operation that owns the error enum — the same way every other pre-handler refusal of
//! this service is worded ([`super::validation`]).

use ::smithy_server_runtime::{Refused, Violation};

/// The error code this stage refuses with: the modelled
/// `com.amazonaws.sfn#InvalidArn`, "The provided Amazon Resource Name (ARN) is not
/// valid", declared `@error("client")` with `@httpError(400)` by every operation of
/// this service that takes an ARN
/// (`smithy_query(query="operation",operation="DescribeStateMachineForExecution")`).
/// It is the code a client's catch block names for an ARN it got wrong, so the screen
/// answers that code and not the constraint walk's `ValidationException`.
const INVALID_ARN_CODE: &str = "InvalidArn";

/// The input member this service names an EXECUTION by.
///
/// Source: the member every operation of this model that addresses an execution declares
/// it under — `DescribeExecution`, `DescribeStateMachineForExecution`,
/// `GetExecutionHistory`, `StopExecution`, `RedriveExecution` and `ListMapRuns`
/// (`smithy_query(query="operation",operation="DescribeExecution,DescribeStateMachineForExecution,GetExecutionHistory,StopExecution,RedriveExecution,ListMapRuns",model_path="services/service-com-amazonaws-sfn-awsstepfunctions/smithy-model/com-amazonaws-sfn-awsstepfunctions.json")`),
/// each of them `Arn`, `@length` 1..256. No other member of this model names an
/// execution.
const EXECUTION_MEMBER: &str = "executionArn";

/// The input member this service names a STATE MACHINE by
/// (`smithy_query(query="operation",operation="DescribeStateMachine")`, `Arn`, `@length`
/// 1..256).
const STATE_MACHINE_MEMBER: &str = "stateMachineArn";

/// The operation that reads its state machine ARN ahead of the request's modelled
/// constraints, which the module docs record: `DeleteStateMachine` takes the same member
/// name and reads its bound first, so the catalog is keyed by operation.
const STATE_MACHINE_ARN_READ_FIRST: &str = "DescribeStateMachine";

/// One ARN reading of this service: why a value is not the ARN that reading accepts,
/// `None` for one it does ([`crate::state::execution_arn_syntax`] and its state-machine
/// counterpart).
type ArnSyntax = fn(&str) -> Option<String>;

/// The member of `operation` whose ARN is read ahead of the request's modelled
/// constraints, and the reading that judges it — `None` for an operation whose bounds are
/// reported first, which is every refusal this stage leaves to [`super::validation`]
/// untouched.
fn read_ahead_of_constraints(operation: &str) -> Option<(&'static str, ArnSyntax)> {
    if operation == STATE_MACHINE_ARN_READ_FIRST {
        return Some((
            STATE_MACHINE_MEMBER,
            crate::state::state_machine_arn_syntax as ArnSyntax,
        ));
    }
    super::identity_authorization::addressed_by(operation)
        .contains(&EXECUTION_MEMBER)
        .then_some((
            EXECUTION_MEMBER,
            crate::state::execution_arn_syntax as ArnSyntax,
        ))
}

/// The ARN refusal `violations` earn, or `None` when this operation reports its bounds
/// first, or when none of them is about the member it addresses its resource by.
pub(super) fn invalid_arn_refusal(operation: &str, violations: &[Violation]) -> Option<Refused> {
    let (member, syntax) = read_ahead_of_constraints(operation)?;
    let value = violations
        .iter()
        // The whole path, not its last segment: the member is a TOP-LEVEL member of its
        // operation's input, and nothing nested under another member is this stage's
        // business.
        .find(|violation| violation.path == member)?
        .value
        .as_deref()?;
    syntax(value).map(|message| Refused {
        code: INVALID_ARN_CODE.to_string(),
        message,
    })
}
