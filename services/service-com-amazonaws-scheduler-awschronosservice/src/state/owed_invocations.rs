// SPDX-License-Identifier: CC0-1.0

//! What this store's due OCCURRENCES owe another service's queue, as the service that serves
//! the consumer's read of that queue reaches them.
//!
//! # The rule this module implements
//!
//! An occurrence is owed to the CLOCK, not to a call: a schedule "invokes the target" at each
//! instant its `ScheduleExpression` names, which falls due whether or not anybody asks. The
//! client this service invokes a queue target for does not call it again — it writes a schedule
//! and then watches the TARGET, which is the whole point of a time-based service — so between
//! that client's reads of the queue there is nobody else to materialise what this store's clock
//! has already made due. The store's own clock ([`super::invocation::drive_invocation_clock`])
//! is one answer to that and it is not the only one it needs: that clock runs on the runtime the
//! arming call was served on, under a single claim that one task holds at a time, so a task that
//! ended holding the claim, one that was cancelled with the runtime it was spawned on, or one
//! that has taken its last tick leaves the store with no clock at all — while a consumer reading
//! the target queue has a request of its own in flight that can perform what is due.
//!
//! So this store RECORDS how to perform what its clock has already made due, in the register the
//! service that serves the consumer's read consults
//! ([`::service_common::due_queue_deliveries`]): every occurrence due at the instant of that
//! read has been handed to its target before the read decides what there is to deliver,
//! whichever service the client last called and whether or not this store's own clock is
//! running.
//!
//! # What a hand-over does, and does not decide
//!
//! Exactly what a tick of the clock does, because it is the SAME pass
//! ([`super::invocation::perform_due`]): the group removals the clock owes, the occurrences it
//! has made due handed to their targets, the further attempts of the invocations that failed,
//! and the action a completed schedule carries.
//!
//! It decides WHEN nothing. Only the stored due instants do, so an occurrence whose instant is
//! still ahead is not performed — a schedule invoked before the instant its caller named would
//! itself be a defect — and a hand-over that finds nothing due invokes nothing.
//!
//! It is called while a request of the READING service is being served, with no store of that
//! service held, and it takes only this store's own guard, never across the in-process calls it
//! makes. The record keeps a WEAK handle on the shared engine, because the register lives in
//! that same engine: an engine that is gone owes nothing.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Weak};
use std::time::SystemTime;

use super::schedule_metrics::ScheduleMetrics;
use super::{service_state, SCHEDULER_SERVICE_PRINCIPAL};

/// This store's hand-over, as the register of owed queue deliveries holds it.
pub struct OwedInvocations<Eng> {
    /// The shared engine this store lives in, held WEAKLY: the register is in that same
    /// engine, so a strong handle would keep it alive for as long as the register, which is
    /// for ever.
    engine: Weak<Eng>,
}

/// Written by hand rather than derived: a derive would demand `Debug` of the engine type, and
/// what is diagnosable about this record is whether the engine it is about is still here.
impl<Eng> ::std::fmt::Debug for OwedInvocations<Eng> {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("OwedInvocations")
            .field("engine", &self.engine.upgrade().is_some())
            .finish()
    }
}

impl<Eng: Send + Sync + 'static> ::service_common::due_queue_deliveries::OwedDeliveries
    for OwedInvocations<Eng>
{
    /// Perform what this store's clock has already made due: the ONE pass a tick of that clock
    /// takes ([`super::invocation::perform_due`]), so no step of it can be taken for the clock
    /// and not for a consumer's own read.
    fn hand_over<'a>(
        &'a self,
        callback: &'a ::smithy_server_runtime::EmbeddedEmulator,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            let Some(engine) = self.engine.upgrade() else {
                return;
            };
            let Some(state) = service_state(&*engine) else {
                return;
            };
            let metrics = ScheduleMetrics::of(&*engine);
            // WHO the invocations of this hand-over are made as, read from the same shared
            // engine the clock's own pass reads them from
            // ([`super::target_role_session`]).
            let acting = super::target_role_session::HeldTargetRoleSessions::of(&engine);
            super::invocation::perform_due(&state, callback, &metrics, &acting, SystemTime::now())
                .await;
        })
    }
}

/// Record, in the shared register, how this store performs what its clock has already made due.
///
/// Called from the one place every door that leaves this store owing an occurrence already goes
/// through ([`super::invocation::drive_invocation_clock`]), and recorded under the one owner
/// name — the service principal this service invokes a target as — so the register holds one
/// record for this service however many calls are served. An engine that vends no register
/// records nothing, which is the position every read was in before the register existed.
pub(super) fn record_owed_invocations<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) {
    if let Some(register) =
        ::service_common::due_queue_deliveries::DueQueueDeliveries::of(&**engine)
    {
        register.owing(
            SCHEDULER_SERVICE_PRINCIPAL,
            Arc::new(OwedInvocations {
                engine: Arc::downgrade(engine),
            }),
        );
    }
}
