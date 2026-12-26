// SPDX-License-Identifier: CC0-1.0

//! The resources of one service that ANOTHER Amazon Web Services service created and MANAGES.
//!
//! A service that takes a backup, builds an image or provisions infrastructure for one of its
//! own resources creates resources in ANOTHER service to do it — the EBS snapshot an AWS Backup
//! recovery point of a volume IS is the shape — and that resource is then the creating service's
//! to manage: it exists for a resource of that service, it is deleted when that resource is, and
//! a caller acting on it directly through the owning service's own API is acting behind the
//! managing service's back.
//!
//! The owning service cannot see the managing service's store and does not know its API, so the
//! managing service RECORDS here, under the ARN of the resource it created, that the resource is
//! its to manage. Two things follow from one record:
//!
//! * the owning service can tell a resource another service manages from one its own caller
//!   created, which is what a refusal of a direct mutation of it rests on;
//! * the managing service can WITHDRAW the record when it is about to perform that mutation
//!   itself, so its own call is served exactly as a caller's would have been before the record
//!   was written.
//!
//! A resource no record is held for is nobody's to manage: it is a resource of the account like
//! any other, and every call about it is answered exactly as it was before any record existed.
//!
//! Engine-scoped, like every other store two services on either side of a hand-off share
//! (`super::managed_secret_rotations`): the records live in the SAME shared engine as the
//! services' own, so the resource one service created is the one the other resolves, and two
//! engines in one process share nothing. An engine this emulator did not build vends no store,
//! and then nothing is managed at all — the position every resource was in before a service
//! recorded one.
//!
//! LOCK ORDER: these records are taken LAST and are never held across a call. A writer takes
//! them after its own store's guard is released (a resource is recorded once its owner has
//! created it), and a reader READS the owner out before it answers, so no store's guard is held
//! while another service is called.

use std::collections::{BTreeMap, VecDeque};

/// How many managed-resource records the register holds at once.
///
/// An EMULATOR ceiling, not an AWS quota: the records live in memory for the lifetime of the
/// process, so without a bound a caller creating managed resources in a loop would grow the
/// register without end. It is set far above any ordinary workflow, and past it the OLDEST
/// record is dropped — never a newer one — so the resource a running workflow just had created
/// is always still known to be managed.
pub const MAX_MANAGED_RESOURCES: usize = 10_000;

/// The register itself: the ARN of a managed resource -> the service that manages it.
///
/// Held once per engine.
#[derive(Debug, Default)]
pub struct ServiceManagedResources {
    /// The records, by the ARN of the resource each is about.
    managed: BTreeMap<String, String>,
    /// Registration order, so the ceiling drops the oldest record first.
    order: VecDeque<String>,
}

/// A handle on one engine's [`ServiceManagedResources`].
///
/// Clone-cheap (an `Arc` inside) and `'static`, so a service can keep one beside the resource it
/// recorded.
#[derive(Clone)]
pub struct ManagedResources(::engine::ServiceState<ServiceManagedResources>);

/// Written by hand rather than derived: the state handle inside carries no `Debug`, and what is
/// diagnosable about this handle is how many resources are managed — never one resource's own
/// identity in a log line.
impl std::fmt::Debug for ManagedResources {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ManagedResources")
            .field("managed", &self.0.lock().managed.len())
            .finish()
    }
}

impl ManagedResources {
    /// The records of the SAME shared engine the services' own stores live in, or `None` for an
    /// engine that vends none.
    #[must_use]
    pub fn of<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<Self> {
        (engine as &dyn ::std::any::Any)
            .downcast_ref::<::engine::InMemoryEngine>()
            .map(|engine| Self(engine.state::<ServiceManagedResources>()))
    }

    /// Record that the resource at `resource_arn` is managed by `owning_service`: the managing
    /// service writes this once the service that owns the resource has created it.
    ///
    /// `owning_service` is that service's NAME as a refusal naming it would word it, since what
    /// a reader does with a record is tell a caller which service to act through instead.
    ///
    /// Recording an ARN again REPLACES its record — the managing service is the one side that
    /// writes here, so this is that service correcting what it recorded.
    pub fn managing(&self, resource_arn: &str, owning_service: &str) {
        let mut held = self.0.lock();
        if held
            .managed
            .insert(resource_arn.to_string(), owning_service.to_string())
            .is_none()
        {
            held.order.push_back(resource_arn.to_string());
        }
        while held.order.len() > MAX_MANAGED_RESOURCES {
            if let Some(oldest) = held.order.pop_front() {
                held.managed.remove(&oldest);
            }
        }
    }

    /// Forget the resource at `resource_arn`: nothing manages it any more, so every call about
    /// it is answered as one about a resource of the account like any other.
    ///
    /// This is what the managing service calls before it performs a mutation of the resource
    /// itself, and when the resource of its own that the managed one belongs to is gone.
    pub fn released(&self, resource_arn: &str) {
        let mut held = self.0.lock();
        held.managed.remove(resource_arn);
        held.order.retain(|held| held != resource_arn);
    }

    /// The service that manages the resource at `resource_arn`, or `None` for a resource nothing
    /// manages.
    #[must_use]
    pub fn manager(&self, resource_arn: &str) -> Option<String> {
        self.0.lock().managed.get(resource_arn).cloned()
    }

    /// How many resources are managed by another service, for a caller that reports on the
    /// register itself.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.lock().managed.len()
    }

    /// Whether no resource is managed by another service at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a resource its manager recorded resolves to that manager until the record is
    /// withdrawn, and a resource nobody recorded resolves to nothing.
    ///
    /// The rows span what the register generalises over: resources of two different owning
    /// services, recorded by two different managing services, an ARN no record was written for,
    /// and an ARN whose record has been released.
    #[test]
    fn a_recorded_resource_resolves_to_its_manager_until_it_is_released() {
        let engine = ::engine::InMemoryEngine::new();
        let register = ManagedResources::of(&engine).expect("the engine vends the records");

        let snapshot = "arn:aws:ec2:us-west-2::snapshot/snap-0123456789abcdef0";
        let image = "arn:aws:ec2:us-west-2::image/ami-0123456789abcdef0";
        let unmanaged = "arn:aws:ec2:us-west-2::snapshot/snap-00000000000000000";
        register.managing(snapshot, "AWS Backup");
        register.managing(image, "EC2 Image Builder");

        for (case, arn, expected) in [
            ("a recorded snapshot", snapshot, Some("AWS Backup")),
            ("a recorded image", image, Some("EC2 Image Builder")),
            ("an ARN nothing recorded", unmanaged, None),
        ] {
            let read = register.manager(arn);
            assert_eq!(
                read.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }

        register.released(snapshot);
        let after_release = register.manager(snapshot);
        assert_eq!(
            after_release, None,
            "case \"a released snapshot\": expected no manager, got {after_release:?}"
        );
        let still_managed = register.manager(image);
        assert_eq!(
            still_managed.as_deref(),
            Some("EC2 Image Builder"),
            "case \"another manager's record\": releasing one record must leave it, got \
             {still_managed:?}"
        );
    }

    /// RULE: the records belong to the ENGINE, so a second handle on the same engine reads what
    /// the first wrote, and an engine that vends no store has nothing managed at all.
    #[test]
    fn the_records_belong_to_the_engine_that_vends_them() {
        let engine = ::engine::InMemoryEngine::new();
        let snapshot = "arn:aws:ec2:eu-west-1::snapshot/snap-0abc";
        ManagedResources::of(&engine)
            .expect("the engine vends the records")
            .managing(snapshot, "AWS Backup");

        let read_again = ManagedResources::of(&engine).expect("the engine vends the records");
        let manager = read_again.manager(snapshot);
        assert_eq!(
            manager.as_deref(),
            Some("AWS Backup"),
            "case \"a second handle on one engine\": expected the record the first wrote, got \
             {manager:?}"
        );
        assert_eq!(
            read_again.len(),
            1,
            "case \"a second handle on one engine\": expected one record, got {}",
            read_again.len()
        );

        /// An engine of another kind, which vends no store of this emulator's.
        struct Elsewhere;
        assert!(
            ManagedResources::of(&Elsewhere).is_none(),
            "case \"an engine this emulator did not build\": expected no register at all"
        );
    }
}
