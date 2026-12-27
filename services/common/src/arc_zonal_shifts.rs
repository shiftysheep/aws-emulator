// SPDX-License-Identifier: CC0-1.0

//! Which Availability Zones traffic is currently SHIFTED AWAY FROM for a resource, as the service
//! that OWNS the resource has to see it.
//!
//! A zonal shift is Amazon Application Recovery Controller's own record — started, updated,
//! cancelled and expired through ARC — but what it DOES happens in the service that owns the
//! resource: "when you start a zonal shift, traffic for the resource is no longer routed to the
//! Availability Zone" (the `StartZonalShift` documentation of the ARC zonal shift model). The
//! owning service is the only component that can stop routing there — the nodes, their addresses
//! and the answers its published names resolve to are its own records — and it cannot read ARC's
//! store, so the fact lives here: ONE register in the shared engine, recorded by ARC and read by
//! the owner wherever it decides which of a resource's zones are carrying traffic.
//!
//! It is the companion of [`crate::arc_managed_resources`], which carries the other direction of
//! the same hand-off: the owner records WHICH of its resources ARC manages and the zones each one
//! spans, and ARC records which of those zones a shift has taken out of rotation.
//!
//! WHAT IS ANSWERED is the zones whose applied weight is zero — "a collection of key-value pairs
//! that indicate whether resources are active in Availability Zones or not … The value is 1 or 0"
//! (`ManagedResourceSummary$appliedWeights`) — so the control plane's report of a shift and the
//! data plane's answer are two readings of one fact and cannot disagree. A zone is named the way
//! ARC names one, "the Availability Zone (for example, `use1-az1`)"
//! (`StartZonalShiftRequest$awayFrom`), which is the account-independent zone ID the owner
//! registered the resource's zones under.
//!
//! The answer is read off ARC's live store at the instant the question is asked, never
//! accumulated here: a shift the clock has expired, one a caller cancelled and one another shift
//! takes precedence over are all answered out of what ARC holds NOW, so nothing here can go stale
//! and no read of it changes what a later caller sees.
//!
//! Engine-scoped, like every other store two services on either side of a hand-off share: the
//! record lives in the SAME shared engine as the services' own, so the shifts one service recorded
//! are the ones another reads, and two engines in one process share nothing. An engine with no
//! service recorded answers no shifted zone at all, which is the position every resource was in
//! before one existed.
//!
//! LOCK ORDER: this record is taken LAST and released before a recorded service is asked. The
//! service itself takes its own store, and nothing here holds any other lock while it asks, so no
//! reader holds a store guard across one of these readings.

use std::collections::BTreeMap;
use std::sync::Arc;

/// The zonal shifts ONE service holds, read off that service's own store on every question.
pub trait ZonalTrafficShifts: Send + Sync + 'static {
    /// The Availability Zones traffic is shifted AWAY FROM for the resource `resource_arn` right
    /// now — the zones whose applied weight is zero — and EMPTY for a resource no shift is in
    /// effect for, and for an identifier this service holds nothing under.
    ///
    /// A zone is named as the service that holds the shift names one, which is the identifier the
    /// owner registered the resource's zones under.
    fn zones_shifted_away(&self, resource_arn: &str) -> Vec<String>;
}

/// One engine's recorded services.
#[derive(Default)]
struct RecordedShifts {
    /// The services that hold zonal shifts, by signing name — one entry per service, so recording
    /// one again replaces its own reading and leaves the others where they are.
    shifting: BTreeMap<String, Arc<dyn ZonalTrafficShifts>>,
}

/// Written by hand rather than derived: a recorded service carries no `Debug`, and what is
/// diagnosable about this record is which services are in it.
impl std::fmt::Debug for RecordedShifts {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RecordedShifts")
            .field(
                "shifting",
                &self.shifting.keys().cloned().collect::<Vec<String>>(),
            )
            .finish()
    }
}

/// A handle on one engine's register of the zones traffic is shifted away from.
///
/// Clone-cheap (an `Arc` inside) and `'static`, so a seam that outlives the request that built it
/// — a resolver answering a published name — can hold one.
#[derive(Clone)]
pub struct ZonalTrafficShiftRegister(::engine::ServiceState<RecordedShifts>);

/// Written by hand rather than derived, for the reason [`RecordedShifts`]' own is.
impl std::fmt::Debug for ZonalTrafficShiftRegister {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ZonalTrafficShiftRegister")
            .field("services", &self.0.lock().shifting.len())
            .finish()
    }
}

impl ZonalTrafficShiftRegister {
    /// The record of the SAME shared engine the services' own stores live in, or `None` for an
    /// engine that vends none.
    #[must_use]
    pub fn of<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<Self> {
        (engine as &dyn ::std::any::Any)
            .downcast_ref::<::engine::InMemoryEngine>()
            .map(|engine| Self(engine.state::<RecordedShifts>()))
    }

    /// Record `shifts` as the shifts the service `signing_name` holds on this engine, replacing
    /// whatever that service recorded: a service calls this when it is mounted, and mounting it
    /// again records the same reading over the same store.
    pub fn recording(&self, signing_name: &str, shifts: Arc<dyn ZonalTrafficShifts>) {
        self.0
            .lock()
            .shifting
            .insert(signing_name.to_string(), shifts);
    }

    /// Every Availability Zone traffic is shifted away from for `resource_arn`, in the order the
    /// recorded services answer and without repeats — EMPTY for a resource no shift is in effect
    /// for, and on an engine no service recorded a reading on.
    ///
    /// The services are cloned out of the record first, so each one's own store is taken with
    /// this record's guard already released.
    #[must_use]
    pub fn zones_shifted_away(&self, resource_arn: &str) -> Vec<String> {
        let shifting: Vec<Arc<dyn ZonalTrafficShifts>> =
            self.0.lock().shifting.values().map(Arc::clone).collect();
        let mut zones: Vec<String> = Vec::new();
        for shifts in shifting {
            for zone in shifts.zones_shifted_away(resource_arn) {
                if !zone.is_empty() && !zones.contains(&zone) {
                    zones.push(zone);
                }
            }
        }
        zones
    }

    /// Whether traffic is shifted away from the zone `named` names for `resource_arn`, where
    /// `named` is every identifier the asking service holds that zone under — a zone has two
    /// identifiers (the account-scoped name and the account-independent ID), and only the service
    /// that registered the resource knows which of them it registered.
    ///
    /// Compared without regard to case, as a zone identifier is.
    #[must_use]
    pub fn shifted_away_from(&self, resource_arn: &str, named: &[&str]) -> bool {
        let zones = self.zones_shifted_away(resource_arn);
        named.iter().any(|name| {
            !name.is_empty()
                && zones
                    .iter()
                    .any(|shifted| shifted.eq_ignore_ascii_case(name))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A service holding ONE shift, as a test records one: traffic is away from one zone of one
    /// resource and from nothing else.
    struct OneShift {
        resource_arn: &'static str,
        away_from: &'static str,
    }

    impl ZonalTrafficShifts for OneShift {
        fn zones_shifted_away(&self, resource_arn: &str) -> Vec<String> {
            match resource_arn == self.resource_arn {
                true => vec![self.away_from.to_string()],
                false => Vec::new(),
            }
        }
    }

    /// The resource the shift below is in effect for.
    const SHIFTED: &str = "arn:aws:elasticloadbalancing:us-west-2:000000000000:loadbalancer/net/\
                           lb-shifted/0123456789abcdef";

    /// Another resource of the same service, which no shift is in effect for.
    const UNSHIFTED: &str = "arn:aws:elasticloadbalancing:us-west-2:000000000000:loadbalancer/net/\
                             lb-unshifted/fedcba9876543210";

    /// RULE: the zones traffic is shifted away from for a resource are the ones the service
    /// holding the shifts answers for it, a resource no shift is in effect for has none, and an
    /// engine no service recorded a reading on answers none at all.
    ///
    /// The rows span what the reading generalises over: the shifted resource, another resource of
    /// the same service, an identifier nothing holds, and no identifier at all.
    #[test]
    fn the_shifted_zones_of_a_resource_are_what_its_own_service_answers() {
        let engine = ::engine::InMemoryEngine::new();
        let register =
            ZonalTrafficShiftRegister::of(&engine).expect("the engine vends the register");
        // Nothing is recorded yet, which is where every engine starts.
        assert_eq!(
            register.zones_shifted_away(SHIFTED),
            Vec::<String>::new(),
            "case \"an engine with nothing recorded\": expected no shifted zone"
        );
        register.recording(
            "arc-zonal-shift",
            Arc::new(OneShift {
                resource_arn: SHIFTED,
                away_from: "usw2-az2",
            }),
        );
        // (case, the resource asked about, the zones shifted away from it)
        let rows: &[(&str, &str, &[&str])] = &[
            ("the shifted resource", SHIFTED, &["usw2-az2"]),
            ("another resource of the service", UNSHIFTED, &[]),
            ("an identifier nothing holds", "arn:aws:s3:::probe", &[]),
            ("no identifier at all", "", &[]),
        ];
        for (case, resource_arn, expected) in rows {
            let answered = register.zones_shifted_away(resource_arn);
            let expected: Vec<String> = expected.iter().map(|zone| zone.to_string()).collect();
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }

        // A zone is matched under either identifier the asking service holds it under, without
        // regard to case, and a zone no shift names is not matched at all.
        let matched: &[(&str, &[&str], bool)] = &[
            ("the shifted zone by its id", &["usw2-az2"], true),
            ("the shifted zone in upper case", &["USW2-AZ2"], true),
            (
                "the zone under either of its identifiers",
                &["us-west-2b", "usw2-az2"],
                true,
            ),
            ("another zone of the resource", &["usw2-az1"], false),
            ("no identifier at all", &[""], false),
        ];
        for (case, named, expected) in matched {
            let answered = register.shifted_away_from(SHIFTED, named);
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected the zone shifted away {expected}, got {answered}"
            );
        }

        // A handle built again over the same engine reads the same record, which is what lets the
        // service that holds a shift and the service that stops routing to the zone sit in two
        // different crates.
        let read_again =
            ZonalTrafficShiftRegister::of(&engine).expect("the engine vends the register");
        assert_eq!(
            read_again.zones_shifted_away(SHIFTED),
            vec!["usw2-az2".to_string()],
            "case \"a second handle on the same engine\": expected the recorded reading"
        );
    }

    /// RULE: the register is engine-scoped, so a shift one engine's services hold is invisible to
    /// another engine in the same process.
    #[test]
    fn two_engines_in_one_process_share_no_shift() {
        let engine = ::engine::InMemoryEngine::new();
        let elsewhere = ::engine::InMemoryEngine::new();
        ZonalTrafficShiftRegister::of(&engine)
            .expect("the engine vends the register")
            .recording(
                "arc-zonal-shift",
                Arc::new(OneShift {
                    resource_arn: SHIFTED,
                    away_from: "usw2-az2",
                }),
            );
        let other = ZonalTrafficShiftRegister::of(&elsewhere).expect("it vends one too");
        assert_eq!(
            other.zones_shifted_away(SHIFTED),
            Vec::<String>::new(),
            "case \"another engine\": expected a register of its own, holding nothing"
        );
    }

    /// An engine this emulator did not build vends no register, so a service mounted on one
    /// records nothing rather than taking the mount down.
    #[test]
    fn an_engine_that_vends_no_register_records_nothing() {
        struct Elsewhere;
        assert!(
            ZonalTrafficShiftRegister::of(&Elsewhere).is_none(),
            "expected no register for an engine of another kind"
        );
    }
}
