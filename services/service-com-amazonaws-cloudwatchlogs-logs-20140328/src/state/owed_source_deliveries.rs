// SPDX-License-Identifier: CC0-1.0

//! What ANOTHER service's clock owes the log groups of this store, as the read a watching
//! consumer makes reaches it.
//!
//! # The rule this module implements
//!
//! A log group is where the OUTPUT of work another service performs is read from: a container
//! Amazon ECS brought up delivers what its program wrote through its `awslogs` driver, a
//! function's invocation writes its own records, a vended-log pipeline carries a resource's
//! records in. Each of those is owed to the CLOCK rather than to a call — the container starts
//! when the task it belongs to reaches `RUNNING`, which falls due whether or not anybody asks —
//! and the client waiting for those records calls THIS service and nothing else: watching the
//! group is the whole point. So between that client's reads there is nobody to materialise what
//! the owing service's clock has already made due, and the read answers from whatever the last
//! call to that other service happened to leave behind.
//!
//! The register of owed deliveries closes exactly that gap
//! ([`::service_common::due_queue_deliveries`]): the owing service records how to hand over what
//! its due transitions owe, and the service that SERVES the watching consumer's read asks the
//! register for it before it decides what there is to report. Amazon SQS asks it where a
//! consumer reads a queue; this service asks it where a consumer reads the EVENTS of a group,
//! which is the same position a queue consumer is in — the records a client is waiting for are
//! produced by a service it does not call.
//!
//! It decides WHEN nothing: only the owing stores' due instants do, so a hand-over that finds
//! nothing due writes nothing and this read answers exactly as it would have.
//!
//! WHERE it is asked: from the READ path alone, and with no guard of this store held — what a
//! hand-over writes arrives through this service's own `PutLogEvents`, so it must be free to
//! take this store's lock, and asking from a write path could re-enter the register.

/// Ask every service that has recorded a hand-over to materialise what its clock has already made
/// due, so a consumer reading a group sees the records those transitions produce.
///
/// `engine` is the shared engine this service's store lives in, which is where the register lives
/// too; an engine that vends none hands nothing over, which is the position every read was in
/// before the register existed.
pub async fn hand_over_owed_records<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) {
    if let Some(owed) = ::service_common::due_queue_deliveries::DueQueueDeliveries::of(engine) {
        owed.hand_over_due(ctx.callback()).await;
    }
}
