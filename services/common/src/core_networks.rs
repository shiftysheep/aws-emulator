// SPDX-License-Identifier: CC0-1.0

//! Which CORE NETWORKS the account holds, as the services that merely REFERENCE one reach
//! them.
//!
//! A Cloud WAN core network is one service's resource — the service whose control plane mints
//! it, holds its policy versions and answers reads of it — while other services take its ARN
//! as an input and have to decide, before they store that reference, whether it names a core
//! network at all. That decision is the OWNING service's and nobody else's: the resource is
//! its record, so a second copy of "which core networks exist" kept beside it would go stale
//! the moment one is created or deleted.
//!
//! This register is how a referencing service asks: the owning service records itself when it
//! is mounted on the engine, and a reference is resolved at the instant the question is asked,
//! off that service's own live store. Engine-scoped, like every other store two services on
//! either side of a hand-off share, so two engines in one process share nothing.
//!
//! An engine on which NO service owns core networks resolves no ARN at all
//! ([`CoreNetworkRegister::resolution`] answers [`CoreNetworkResolution::Unowned`]), which is a
//! different answer from "the account holds no such core network": a referencing service
//! mounted on its own has nothing to resolve a reference against, so it stores the reference
//! as supplied exactly as it did before any owner existed, rather than refusing every ARN
//! because nothing answered.
//!
//! LOCK ORDER: this record is taken LAST and released before a registered service is asked.
//! The service itself takes its own store, and nothing here holds any other lock while it
//! asks, so no resolution path holds a store guard across one of these readings.

use std::collections::BTreeMap;
use std::sync::Arc;

/// The core networks ONE service owns.
///
/// Implemented over the OWNING service's own store and asked on every question, so whether an
/// ARN names a core network is read off that service's live records rather than off a copy of
/// them.
pub trait CoreNetworks: Send + Sync + 'static {
    /// Whether this service's store holds the core network `arn` names.
    ///
    /// `arn` is the value a caller supplied, verbatim: the owning service compares it the way
    /// it spells its own ARNs.
    fn holds_core_network(&self, arn: &str) -> bool;
}

/// What the register answers about one ARN.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoreNetworkResolution {
    /// A service owns core networks on this engine and its store holds the one the ARN names.
    Held,
    /// A service owns core networks on this engine and its store holds no such core network.
    Absent,
    /// No service on this engine owns core networks, so the reference resolves to nothing
    /// either way — the position every engine is in before an owner is mounted.
    Unowned,
}

/// One engine's registered owners.
#[derive(Default)]
struct RegisteredCoreNetworks {
    /// The services that own core networks, by signing name — one entry per service, so
    /// mounting one again replaces its own reading and leaves the others where they are.
    owning: BTreeMap<String, Arc<dyn CoreNetworks>>,
}

/// Written by hand rather than derived: a registered service carries no `Debug`, and what is
/// diagnosable about this record is which services are in it.
impl std::fmt::Debug for RegisteredCoreNetworks {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RegisteredCoreNetworks")
            .field(
                "owning",
                &self.owning.keys().cloned().collect::<Vec<String>>(),
            )
            .finish()
    }
}

/// A handle on one engine's register of core-network owners.
///
/// Clone-cheap (an `Arc` inside) and `'static`, so a seam that outlives the request that built
/// it can hold one.
#[derive(Clone)]
pub struct CoreNetworkRegister(::engine::ServiceState<RegisteredCoreNetworks>);

/// Written by hand rather than derived, for the reason [`RegisteredCoreNetworks`]' own is.
impl std::fmt::Debug for CoreNetworkRegister {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CoreNetworkRegister")
            .field("services", &self.0.lock().owning.len())
            .finish()
    }
}

impl CoreNetworkRegister {
    /// The record of the SAME shared engine the services' own stores live in, or `None` for an
    /// engine that vends none.
    #[must_use]
    pub fn of<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<Self> {
        (engine as &dyn ::std::any::Any)
            .downcast_ref::<::engine::InMemoryEngine>()
            .map(|engine| Self(engine.state::<RegisteredCoreNetworks>()))
    }

    /// Record `owner` as the core networks the service `signing_name` owns on this engine,
    /// replacing whatever that service recorded: a service calls this when it is mounted, and
    /// mounting it again records the same reading over the same store.
    pub fn registering(&self, signing_name: &str, owner: Arc<dyn CoreNetworks>) {
        self.0
            .lock()
            .owning
            .insert(signing_name.to_string(), owner);
    }

    /// What this engine's owners answer about `arn`.
    ///
    /// The services are cloned out of the record first, so each one's own store is taken with
    /// this record's guard already released.
    #[must_use]
    pub fn resolution(&self, arn: &str) -> CoreNetworkResolution {
        let owning: Vec<Arc<dyn CoreNetworks>> =
            self.0.lock().owning.values().map(Arc::clone).collect();
        if owning.is_empty() {
            return CoreNetworkResolution::Unowned;
        }
        if owning.iter().any(|owner| owner.holds_core_network(arn)) {
            return CoreNetworkResolution::Held;
        }
        CoreNetworkResolution::Absent
    }

    /// Whether `arn` resolves to NO core network — the one answer a referencing service refuses
    /// a request for: an owner was asked and answered that it holds no such record.
    ///
    /// An engine with no owner answers `false`, because nothing was asked: see this module's
    /// own docs for why that is not "the account holds no such core network".
    #[must_use]
    pub fn names_no_core_network(&self, arn: &str) -> bool {
        self.resolution(arn) == CoreNetworkResolution::Absent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An owner holding exactly the ARNs it was built with, as a test registers one.
    struct Holding(Vec<&'static str>);

    impl CoreNetworks for Holding {
        fn holds_core_network(&self, arn: &str) -> bool {
            self.0.contains(&arn)
        }
    }

    /// RULE: a core-network reference resolves to what the service that OWNS core networks
    /// answers, and to nothing at all on an engine where no service owns them.
    ///
    /// The rows span what the reading generalises over: an ARN the owner holds, one of the same
    /// form it does not, an ARN of another vendor and no ARN at all.
    #[test]
    fn a_reference_resolves_to_what_its_owning_service_answers() {
        let engine = ::engine::InMemoryEngine::new();
        let register = CoreNetworkRegister::of(&engine).expect("the engine vends the register");
        let held = "arn:aws:networkmanager::000000000000:core-network/core-network-0a1b2c3d4e5f6";
        // Nothing owns core networks yet, which is where every engine starts.
        for asked in [held, "arn:aws:s3:::a-bucket", ""] {
            assert_eq!(
                register.resolution(asked),
                CoreNetworkResolution::Unowned,
                "case {asked:?} with no owner: expected no owner to answer, got {:?}",
                register.resolution(asked)
            );
            assert!(
                !register.names_no_core_network(asked),
                "case {asked:?} with no owner: expected no refusal, got one"
            );
        }
        register.registering("networkmanager", Arc::new(Holding(vec![held])));
        // (case, the ARN asked about, what the register answers)
        let rows = [
            ("the ARN the owner holds", held, CoreNetworkResolution::Held),
            (
                "an ARN of the same form the owner does not hold",
                "arn:aws:networkmanager::000000000000:core-network/core-network-0ffffffffffffff",
                CoreNetworkResolution::Absent,
            ),
            (
                "an ARN of another vendor",
                "arn:aws:s3:::a-bucket",
                CoreNetworkResolution::Absent,
            ),
            ("no ARN at all", "", CoreNetworkResolution::Absent),
        ];
        for (case, asked, expected) in rows {
            let answered = register.resolution(asked);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
            assert_eq!(
                register.names_no_core_network(asked),
                expected == CoreNetworkResolution::Absent,
                "case {case:?}: expected the refusal to follow the resolution, got {:?}",
                register.names_no_core_network(asked)
            );
        }

        // A handle built again over the same engine reads the same records, which is what lets
        // the service that owns a core network and the one that references it sit in two
        // different crates.
        let read_again = CoreNetworkRegister::of(&engine).expect("the engine vends the register");
        assert_eq!(
            read_again.resolution(held),
            CoreNetworkResolution::Held,
            "case \"a second handle on the same engine\": expected the registered reading"
        );
    }

    /// RULE: the register is engine-scoped, so what one engine's services own is invisible to
    /// another engine in the same process.
    #[test]
    fn two_engines_in_one_process_share_no_core_network() {
        let engine = ::engine::InMemoryEngine::new();
        let elsewhere = ::engine::InMemoryEngine::new();
        let held = "arn:aws:networkmanager::000000000000:core-network/core-network-0a1b2c3d4e5f6";
        CoreNetworkRegister::of(&engine)
            .expect("the engine vends the register")
            .registering("networkmanager", Arc::new(Holding(vec![held])));
        let other = CoreNetworkRegister::of(&elsewhere).expect("it vends one too");
        assert_eq!(
            other.resolution(held),
            CoreNetworkResolution::Unowned,
            "case \"another engine\": expected a register of its own, holding nothing"
        );
    }

    /// An engine this emulator did not build vends no register, so a service mounted on one
    /// resolves no reference rather than taking the mount down.
    #[test]
    fn an_engine_that_vends_no_register_owns_nothing() {
        struct Elsewhere;
        assert!(
            CoreNetworkRegister::of(&Elsewhere).is_none(),
            "expected no register for an engine of another kind"
        );
    }
}
