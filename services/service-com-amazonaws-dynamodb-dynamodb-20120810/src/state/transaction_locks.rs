// SPDX-License-Identifier: CC0-1.0

//! The items a TRANSACTION is holding while it commits, and what a request that reaches
//! one of them is answered.
//!
//! A transactional write is not applied where it is decided: "DynamoDB cancels a
//! `TransactWriteItems` request" when "there is an ongoing `TransactWriteItems` operation
//! that conflicts with a concurrent `TransactWriteItems` request"
//! (`TransactionCanceledException`), and a single-item write that reaches an item a
//! transaction is committing is "rejected because there is an ongoing transaction for the
//! item" (`TransactionConflictException`). Both refusals are about the same fact — the item
//! is held by a transaction that has not finished — so the fact is stored ONCE, here, and
//! every write path asks this registry about the key it is about to write.
//!
//! A transaction takes a LEASE on every item it is going to write before it reads any of
//! them, keeps it across its commit ([`TRANSACTION_COMMIT_WINDOW`]) and gives it back when
//! the call is done, whether it committed or rolled back. So the window a concurrent writer
//! observes is the window the transaction is actually in, and an item no transaction is
//! committing is never refused for one. A TRANSACTIONAL READ is held to the same registry from
//! the other side: an item a transaction is committing is one no atomic read can answer a
//! consistent view of, so such a read is cancelled for the conflict
//! ([`TransactionLocks::held`]). The lease travels as a GUARD
//! ([`HeldTransactionItems`]), so the items are given back when the holder's future ends
//! however it ends — answered, returned early, or dropped at the await inside its commit
//! window by a client that disconnected or a task that was aborted. A lease nothing gave
//! back at all also frees its items on the clock ([`LEASE_LIFETIME`]), so one interrupted
//! request can neither pin an item nor grow this registry.
//!
//! `super` re-exports this module, so every caller still names it `crate::state::…`.

use ::std::collections::BTreeMap;
use ::std::time::{Duration, SystemTime};

use super::ItemKey;

/// How long a transaction holds the items it is writing while it commits them.
///
/// CHOSEN, not documented: AWS publishes no duration for the two-phase commit a
/// transactional write runs through, only that a concurrent request which reaches an item
/// inside it is refused for the transaction being "ongoing". The span is therefore this
/// emulator's, and it is chosen as the shortest one a SECOND CLIENT can actually observe: a
/// concurrent caller's request has to arrive, be routed and reach this store, so a window
/// shorter than that jitter would mean no client could ever see the state its own refusal is
/// about, while a longer one would make every transaction slower than the work it does. The
/// lease is given back as soon as the call is done, so a client that serialises its own
/// writes never meets it.
pub const TRANSACTION_COMMIT_WINDOW: Duration = Duration::from_millis(50);

/// How long a lease may stand before this store stops believing in it, whatever the holder
/// does — the cap that makes a lease nobody released harmless.
///
/// A lease is given back by the call that took it, and that call holds it for one
/// [`TRANSACTION_COMMIT_WINDOW`]. The release is reached across an `.await`, which is a
/// cancellation point, so the lease travels as a guard that gives the items back when the
/// holder's future is dropped there ([`HeldTransactionItems`]). This expiry is what covers
/// the rest: a holder that never runs its destructor at all still pins nothing for longer
/// than a small multiple of the window it actually needs, and EVERY reader of this registry
/// honours it — [`TransactionLocks::held`] treats an elapsed lease as free,
/// [`TransactionLocks::acquire`] drops the elapsed ones before it looks, and
/// `apply_due_transitions` drops them on the clock. So both the items one interrupted request
/// can hold and the size of this map are bounded by the transactions actually in flight.
const LEASE_LIFETIME: Duration = Duration::from_millis(
    TRANSACTION_COMMIT_WINDOW
        .as_millis()
        .saturating_mul(10) as u64,
);

/// Every item a transaction is holding right now, keyed by the region, the table and the
/// item's key — the three that name one item of this store.
///
/// Admission bookkeeping only: nothing a response reports is read from it, and it is empty
/// whenever no transaction is in flight.
#[derive(Debug, Clone, Default)]
pub struct TransactionLocks {
    held: BTreeMap<(String, String, ItemKey), Lease>,
    /// The id the next lease is taken under: a lease identifies the TRANSACTION holding
    /// the items, so a transaction never conflicts with itself.
    next: u64,
}

/// One item's lease: who holds it and when this store stops believing in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Lease {
    holder: u64,
    expires_at: SystemTime,
}

/// The lease a transaction holds over the items it is committing, which it gives back when
/// the call is done ([`TransactionLocks::release`]).
#[derive(Debug, Clone)]
pub struct TransactionLease {
    holder: u64,
    items: Vec<(String, String, ItemKey)>,
}

impl TransactionLocks {
    /// Whether a transaction is committing the item `key` of `table` in `region` at `now`.
    ///
    /// A lease is taken for the length of ONE call and given back when that call is done, so
    /// every lease this answers about belongs to a transaction still in flight — which is
    /// what every refusal this registry decides is about: a write of that item is rejected for
    /// the ongoing transaction, and a transactional READ of it, which could answer no
    /// consistent view of an item being committed, is cancelled for the conflict.
    pub fn held(&self, region: &str, table: &str, key: &ItemKey, now: SystemTime) -> bool {
        self.lease(region, table, key, now).is_some()
    }

    /// The lease standing over one item at `now`, or `None` where none is: an elapsed lease
    /// is free ([`LEASE_LIFETIME`]).
    fn lease(&self, region: &str, table: &str, key: &ItemKey, now: SystemTime) -> Option<&Lease> {
        self.held
            .get(&(region.to_string(), table.to_string(), key.clone()))
            .filter(|lease| now < lease.expires_at)
    }

    /// Take a lease over `items` for one transaction, or report WHICH of them another
    /// transaction is already committing.
    ///
    /// All or nothing: a transaction that cannot hold every item it writes takes none of
    /// them, because the whole of it is cancelled for the conflict. The answer is the
    /// positions in `items` that conflicted, so the caller can report the cancellation
    /// reason against the action that carried each one.
    pub fn acquire(
        &mut self,
        region: &str,
        items: &[(String, ItemKey)],
        now: SystemTime,
    ) -> Result<TransactionLease, Vec<usize>> {
        self.drop_expired(now);
        let conflicted: Vec<usize> = items
            .iter()
            .enumerate()
            .filter(|(_, (table, key))| self.held(region, table, key, now))
            .map(|(at, _)| at)
            .collect();
        if !conflicted.is_empty() {
            return Err(conflicted);
        }
        self.next = self.next.wrapping_add(1);
        let holder = self.next;
        let expires_at = now + LEASE_LIFETIME;
        let held: Vec<(String, String, ItemKey)> = items
            .iter()
            .map(|(table, key)| (region.to_string(), table.clone(), key.clone()))
            .collect();
        for item in &held {
            self.held.insert(item.clone(), Lease { holder, expires_at });
        }
        Ok(TransactionLease { holder, items: held })
    }

    /// Give a lease back: the transaction is done, committed or rolled back, so the items
    /// it held are no longer in one.
    pub fn release(&mut self, lease: &TransactionLease) {
        for item in &lease.items {
            if self
                .held
                .get(item)
                .is_some_and(|held| held.holder == lease.holder)
            {
                self.held.remove(item);
            }
        }
    }

    /// Drop every lease this store has stopped believing in ([`LEASE_LIFETIME`]), which is
    /// what keeps the registry bounded by the transactions actually in flight.
    pub fn drop_expired(&mut self, now: SystemTime) {
        self.held.retain(|_, lease| now < lease.expires_at);
    }
}

/// The items a transaction is holding, given back the moment the holder is done with them
/// — however it is done.
///
/// A transactional write keeps its lease across its commit window, which the handler waits
/// out at an `.await`; an `.await` is a cancellation point, so a release written after it
/// runs only for a future that is polled to completion. A client that disconnects, an outer
/// timeout and an aborted task all drop the future there instead, and the items are held in
/// this store rather than in the dropped future. Carrying the lease in a guard whose `Drop`
/// releases it makes the release independent of that: a dropped future still runs
/// destructors, so the items go back then, and the same guard covers every early return
/// between taking the lease and answering.
///
/// It holds a handle to the store ([`::engine::ServiceState`] is a clone-cheap `Arc`) and
/// takes the lock itself, so it must be built where that lock is NOT held — which is also
/// where it belongs: the items stay held with the store free, so a concurrent request can
/// reach them and observe the transaction they are in.
pub struct HeldTransactionItems {
    state: ::engine::ServiceState<super::ComAmazonawsDynamodbDynamodb20120810State>,
    lease: TransactionLease,
}

impl HeldTransactionItems {
    /// Take charge of `lease`, which `state` gave out, until this guard is dropped.
    pub fn new(
        state: &::engine::ServiceState<super::ComAmazonawsDynamodbDynamodb20120810State>,
        lease: TransactionLease,
    ) -> Self {
        Self {
            state: state.clone(),
            lease,
        }
    }
}

impl ::std::fmt::Debug for HeldTransactionItems {
    /// The lease alone: the store handle behind it is this process's whole state, which has
    /// no rendering a diagnostic could use.
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("HeldTransactionItems")
            .field("lease", &self.lease)
            .finish_non_exhaustive()
    }
}

impl Drop for HeldTransactionItems {
    fn drop(&mut self) {
        self.state.lock().transaction_locks.release(&self.lease);
    }
}
