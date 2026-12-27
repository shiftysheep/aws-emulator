// SPDX-License-Identifier: CC0-1.0

//! What this service's delivery schedule owes the DESTINATION bucket's own reads, as the
//! service that serves the report's consumer reaches it.
//!
//! # The rule this module implements
//!
//! A report's delivery is owed to the CLOCK, not to a call ([`super::delivery`]): the instant
//! the schedule put the next delivery at falls due whether or not anybody asks, and the
//! manifest that delivery writes is owed to the destination bucket from that same instant.
//! The CONSUMER of a Cost and Usage Report does not call this service at all — it reads the
//! destination bucket, which is the whole point of naming one — so between the call that
//! accepted the definition and the consumer's read there is nobody on this side to materialise
//! what the clock has already made due, and the bucket would answer from whatever the last
//! call to THIS service happened to leave behind.
//!
//! So this store RECORDS how to hand over what its due deliveries owe, in the register the
//! service that serves the consumer's read consults
//! ([`::service_common::due_object_deliveries`]): every manifest the clock had already made
//! due at the instant of that read is an object of the destination bucket, whichever service
//! the client last called.
//!
//! # What a hand-over does, and does not decide
//!
//! Exactly what a call of this service does, and no more: it performs every delivery the
//! stored due instants have already made due ([`super::materialise_due_deliveries`]). It
//! decides WHEN nothing — only those due instants do — so a report whose next delivery is
//! still inside its span is left exactly as it was, and a hand-over that finds nothing due
//! writes nothing. Nor does it decide the OUTCOME: the destination is judged at delivery by
//! the same reading every other path judges it with, so a bucket that has gone or a grant
//! taken off it reports the failing status it always did.
//!
//! It is called while a request of the READING service is being served, with no store of that
//! service held, and it takes the same stores a call of this service takes and in the same
//! order — one at a time, never both at once. The record keeps a WEAK handle on the shared
//! engine, because the register lives in that same engine: an engine that is gone owes
//! nothing.
//!
//! The hand-over makes no in-process call of its own — the manifest is written into the object
//! store directly ([`super::materialise_due_deliveries`]) — so nothing it does can re-enter
//! the register.

use ::std::future::Future;
use ::std::pin::Pin;
use ::std::sync::{Arc, Weak};

use super::{materialise_due_deliveries, DELIVERY_SERVICE_PRINCIPAL};

/// This store's hand-over, as the register of owed object deliveries holds it.
pub struct OwedReportDeliveries<Eng> {
    /// The shared engine this store lives in, held WEAKLY: the register is in that same
    /// engine, so a strong handle would keep it alive for as long as the register, which is
    /// for ever.
    engine: Weak<Eng>,
}

/// Written by hand rather than derived: a derive would demand `Debug` of the engine type, and
/// what is diagnosable about this record is whether the engine it is about is still here.
impl<Eng> ::std::fmt::Debug for OwedReportDeliveries<Eng> {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("OwedReportDeliveries")
            .field("engine", &self.engine.upgrade().is_some())
            .finish()
    }
}

impl<Eng: Send + Sync + 'static> ::service_common::due_object_deliveries::OwedObjectDeliveries
    for OwedReportDeliveries<Eng>
{
    /// Perform whatever this store's schedule has already made due, which is the one pass
    /// every call of this service that touches the schedule performs.
    fn hand_over<'a>(
        &'a self,
        _callback: &'a ::smithy_server_runtime::EmbeddedEmulator,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            let Some(engine) = self.engine.upgrade() else {
                return;
            };
            materialise_due_deliveries(&*engine);
        })
    }
}

/// Record, in the shared register, how this store hands over what its due deliveries owe.
///
/// Called from the one place every door that leaves this store owing a delivery already goes
/// through ([`super::delivery_falls_due`]), and recorded under the one owner name — the
/// service principal the report is delivered in the name of
/// ([`DELIVERY_SERVICE_PRINCIPAL`]), which is the name this service is known by across the
/// hand-off — so the register holds one record for this service however many calls are
/// served. An engine that vends no register records nothing, which is the position every read
/// was in before the register existed.
pub fn record_owed_deliveries<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) {
    if let Some(register) =
        ::service_common::due_object_deliveries::DueObjectDeliveries::of(&**engine)
    {
        register.owing(
            DELIVERY_SERVICE_PRINCIPAL,
            Arc::new(OwedReportDeliveries {
                engine: Arc::downgrade(engine),
            }),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a store that has taken on a delivery records its hand-over under ONE owner,
    /// however many definitions are accepted on that engine, so the register the destination's
    /// reads consult holds one record for this service.
    #[test]
    fn the_hand_over_is_recorded_once_under_the_delivery_principal() {
        let engine = Arc::new(::engine::InMemoryEngine::new());
        let register = ::service_common::due_object_deliveries::DueObjectDeliveries::of(&*engine)
            .expect("the shared engine vends the register");
        assert!(
            register.owners().is_empty(),
            "case \"a fresh engine\": expected no owner recorded, got {:?}",
            register.owners()
        );
        for accepted in 1..=3 {
            record_owed_deliveries(&engine);
            assert_eq!(
                register.owners(),
                vec![DELIVERY_SERVICE_PRINCIPAL],
                "case \"{accepted} definitions accepted\": expected one record under the \
                 delivery principal, got {:?}",
                register.owners()
            );
        }
    }

    /// RULE: the record keeps a WEAK handle on the engine, so a hand-over asked for after that
    /// engine is gone hands nothing over rather than keeping the store alive for ever.
    #[tokio::test]
    async fn a_hand_over_whose_engine_is_gone_does_nothing() {
        use ::service_common::due_object_deliveries::OwedObjectDeliveries;

        let engine = Arc::new(::engine::InMemoryEngine::new());
        let owed = OwedReportDeliveries {
            engine: Arc::downgrade(&engine),
        };
        drop(engine);
        assert!(
            format!("{owed:?}").contains("false"),
            "case \"the engine is gone\": expected the record to report no engine, got {owed:?}"
        );
        // Nothing to assert beyond its returning: there is no store left to hand anything over
        // to, and the hand-over must not panic for one.
        let callback = ::smithy_server_runtime::EmbeddedEmulator::from_router(
            ::smithy_server_runtime::MultiServiceRouter::new(),
        );
        owed.hand_over(&callback).await;
    }
}
