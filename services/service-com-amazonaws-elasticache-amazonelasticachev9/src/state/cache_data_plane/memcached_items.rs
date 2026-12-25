// SPDX-License-Identifier: CC0-1.0

//! The ITEMS one Memcached node holds: the data behind that node's own socket.
//!
//! A Memcached node is a flat store of items — a key, the bytes it carries, the opaque flags
//! the client asked to be kept beside them, when the item stops existing, and the `cas`
//! identity the last write gave it. There are no types, no replication and no partitioning:
//! the nodes of one cluster share nothing, which is why each of them holds one of these
//! ([`super::memcached_wire`] serves one node's socket out of one store).
//!
//! # Bounds
//!
//! * one item may be at most as large as the cluster's `max_item_size` parameter says, and a
//!   larger one is refused rather than stored;
//! * the store as a whole is held to the cluster's `max_cache_memory` (clamped to this
//!   emulator's own ceiling, [`super::keyspace::MAX_KEYSPACE_BYTES`]), and a write that would
//!   take it past that evicts the least recently used items until it fits — which is what a
//!   Memcached node does when it is full;
//! * the accounting covers the KEY as well as the value, because both are request-controlled
//!   and both are held for as long as the item is.

use ::std::collections::BTreeMap;
use ::std::time::{Duration, SystemTime};

/// An `exptime` at or below this many seconds is read as a number of seconds FROM NOW; above
/// it, the protocol reads the value as an absolute Unix time ("if the number of seconds is
/// larger than 60\*60\*24\*30 (30 days), it is interpreted as a Unix timestamp").
pub const RELATIVE_EXPIRY_SECONDS: u64 = 60 * 60 * 24 * 30;

/// What one item costs beside the bytes of its key and value: the record holding it, its
/// flags, its expiry and its `cas` identity.
///
/// Counted so the ceiling below bounds what one node really occupies rather than only the
/// payload a client sent — very many very short items would otherwise be accounted as almost
/// nothing while holding tens of bytes of heap each.
const ITEM_OVERHEAD_BYTES: usize = 64;

/// One item, as a Memcached node holds it.
#[derive(Debug, Clone)]
pub struct Item {
    /// The bytes the client stored.
    pub value: Vec<u8>,
    /// "An arbitrary unsigned integer the server stores with the data and returns with it" —
    /// opaque to the server, which is why it is kept verbatim.
    pub flags: u32,
    /// When this item stops existing, or `None` for one stored to live until it is replaced
    /// or evicted (`exptime` 0).
    pub expires_at: Option<SystemTime>,
    /// The item's `cas` identity, as `gets` reports it and as a `cas` write is checked
    /// against: a number no other write of this node ever carries, so a client that read one
    /// and writes it back is told whether anybody wrote in between.
    pub cas: u64,
    /// When this item was last stored, which is what a delayed `flush_all` is read against:
    /// a flush invalidates the items stored BEFORE it falls due and nothing stored after.
    stored_at: SystemTime,
    /// This store's logical clock when the item was last read or written, which is the
    /// recency the eviction below frees room by.
    touched: u64,
    /// What this item occupies, key included.
    cost: usize,
}

/// WHAT a storage command did, which is exactly what the protocol answers it with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stored {
    /// The item was stored.
    Stored,
    /// The condition the command carried was not met: `add` on a key that exists, `replace`,
    /// `append` or `prepend` on one that does not.
    NotStored,
    /// A `cas` on an item somebody else has written since the client read it.
    Exists,
    /// A `cas` on a key that does not exist.
    NotFound,
    /// The item is larger than this cluster's `max_item_size`.
    TooLarge,
    /// The node could not make room for the item at all — it is no larger than one item may
    /// be, but the store cannot hold it even with everything evictable gone.
    OutOfMemory,
}

/// WHICH storage command is being carried out, which is what decides the condition above.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageOp {
    /// "Store this data": unconditional.
    Set,
    /// "Store this data, but only if the server *doesn't* already hold data for this key."
    Add,
    /// "Store this data, but only if the server *does* already hold data for this key."
    Replace,
    /// "Add this data to an existing key after existing data."
    Append,
    /// "Add this data to an existing key before existing data."
    Prepend,
    /// "Store this data but only if no one else has updated since I last fetched it."
    Cas,
}

/// ONE storage command, as a session hands it to the store: which command, the key it names, the
/// bytes it carries, the flags and expiry it asked for, and the `cas` identity a `cas` write is
/// checked against (ignored by every other command).
#[derive(Debug, Clone)]
pub struct Write<'key> {
    pub op: StorageOp,
    pub key: &'key [u8],
    pub value: Vec<u8>,
    pub flags: u32,
    pub expires_at: Option<SystemTime>,
    pub cas: u64,
}

/// What an `incr` / `decr` answered: the value the item now carries, or why it could not be
/// changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Arithmetic {
    /// The new value, which is what the reply carries.
    Value(u64),
    /// No item is held under that key.
    NotFound,
    /// "Cannot increment or decrement non-numeric value": the item does not hold a decimal
    /// number.
    NonNumeric,
}

/// How much one node may hold, as the cluster's own parameters say
/// ([`super::memcached_facts`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemLimits {
    /// The cluster's `max_item_size`: "the size, in bytes, of the largest item that can be
    /// stored in the cache".
    pub max_item_bytes: usize,
    /// What the whole store may hold, from the cluster's `max_cache_memory` held to this
    /// emulator's own ceiling.
    pub max_bytes: usize,
}

/// What one node reports about itself, which is what `stats` answers with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Counters {
    cmd_get: u64,
    cmd_set: u64,
    get_hits: u64,
    get_misses: u64,
    delete_hits: u64,
    delete_misses: u64,
    incr_hits: u64,
    incr_misses: u64,
    total_items: u64,
    evictions: u64,
    expired_unfetched: u64,
}

/// The items one Memcached node holds.
#[derive(Debug, Default)]
pub struct MemcachedItems {
    items: BTreeMap<Vec<u8>, Item>,
    /// The `cas` identity the next write takes, so no two writes of this node ever share one.
    next_cas: u64,
    /// The logical clock recency is read off.
    clock: u64,
    /// What the items held occupy, key included.
    used_bytes: usize,
    /// When a `flush_all` falls due, if one was asked for and has items still to invalidate.
    flush_at: Option<SystemTime>,
    counters: Counters,
}

impl MemcachedItems {
    /// The item held under `key`, if the node holds one that has not expired.
    ///
    /// Counts the lookup, which is what `cmd_get`, `get_hits` and `get_misses` report.
    pub fn get(&mut self, key: &[u8], now: SystemTime) -> Option<&Item> {
        self.counters.cmd_get = self.counters.cmd_get.saturating_add(1);
        self.drop_if_gone(key, now);
        let clock = self.next_clock();
        match self.items.get_mut(key) {
            Some(item) => {
                item.touched = clock;
                self.counters.get_hits = self.counters.get_hits.saturating_add(1);
                self.items.get(key)
            }
            None => {
                self.counters.get_misses = self.counters.get_misses.saturating_add(1);
                None
            }
        }
    }

    /// Carry out one storage command, and answer what the protocol answers it with.
    ///
    /// `write.expires_at` is the instant the item stops existing, already resolved from the
    /// `exptime` the client sent ([`expiry_at`]). An `append` or a `prepend` keeps the flags
    /// and the expiry the item already carried, which is what the protocol says of them ("the
    /// flags and exptime are ignored").
    pub fn store(&mut self, write: Write<'_>, limits: ItemLimits, now: SystemTime) -> Stored {
        let Write {
            op,
            key,
            value,
            flags,
            expires_at,
            cas,
        } = write;
        self.counters.cmd_set = self.counters.cmd_set.saturating_add(1);
        self.drop_if_gone(key, now);
        let held = self.items.get(key);
        match (op, held) {
            (StorageOp::Add, Some(_)) => return Stored::NotStored,
            (StorageOp::Replace | StorageOp::Append | StorageOp::Prepend, None) => {
                return Stored::NotStored
            }
            (StorageOp::Cas, None) => return Stored::NotFound,
            (StorageOp::Cas, Some(item)) if item.cas != cas => return Stored::Exists,
            _ => {}
        }
        let (value, flags, expires_at) = match (op, held) {
            (StorageOp::Append, Some(item)) => {
                let mut joined = item.value.clone();
                joined.extend_from_slice(&value);
                (joined, item.flags, item.expires_at)
            }
            (StorageOp::Prepend, Some(item)) => {
                let mut joined = value;
                joined.extend_from_slice(&item.value);
                (joined, item.flags, item.expires_at)
            }
            _ => (value, flags, expires_at),
        };
        if value.len() > limits.max_item_bytes {
            return Stored::TooLarge;
        }
        self.write(key, value, flags, expires_at, limits, now)
    }

    /// Write the item, make room for it, and answer whether it is held.
    fn write(
        &mut self,
        key: &[u8],
        value: Vec<u8>,
        flags: u32,
        expires_at: Option<SystemTime>,
        limits: ItemLimits,
        now: SystemTime,
    ) -> Stored {
        let cost = item_cost(key.len(), value.len());
        self.next_cas = self.next_cas.saturating_add(1);
        let clock = self.next_clock();
        let item = Item {
            value,
            flags,
            expires_at,
            cas: self.next_cas,
            stored_at: now,
            touched: clock,
            cost,
        };
        if let Some(replaced) = self.items.insert(key.to_vec(), item) {
            self.used_bytes = self.used_bytes.saturating_sub(replaced.cost);
        }
        self.used_bytes = self.used_bytes.saturating_add(cost);
        self.counters.total_items = self.counters.total_items.saturating_add(1);
        self.make_room_for(key, limits);
        match self.items.contains_key(key) {
            true => Stored::Stored,
            false => Stored::OutOfMemory,
        }
    }

    /// Evict the least recently used items until what this node holds is within its ceiling,
    /// which is what a full Memcached node does — never `protected`, the item just written,
    /// which is taken back instead when even an otherwise empty store cannot hold it.
    ///
    /// The items to give back are chosen in ONE pass, least recently used first, so a write
    /// that has to free room for a large item does not walk the whole store once per item it
    /// evicts: the work a single write costs is bounded by the number of items held, not by
    /// their square.
    fn make_room_for(&mut self, protected: &[u8], limits: ItemLimits) {
        if self.used_bytes <= limits.max_bytes {
            return;
        }
        let mut evictable: Vec<(u64, Vec<u8>)> = self
            .items
            .iter()
            .filter(|(held, _)| held.as_slice() != protected)
            .map(|(held, item)| (item.touched, held.clone()))
            .collect();
        evictable.sort_unstable_by_key(|(touched, _)| *touched);
        for (_, evicted) in evictable {
            if self.used_bytes <= limits.max_bytes {
                return;
            }
            if let Some(item) = self.items.remove(&evicted) {
                self.used_bytes = self.used_bytes.saturating_sub(item.cost);
                self.counters.evictions = self.counters.evictions.saturating_add(1);
            }
        }
        if self.used_bytes > limits.max_bytes {
            // Nothing left to give back but the item just written, which therefore does not
            // fit at all.
            if let Some(item) = self.items.remove(protected) {
                self.used_bytes = self.used_bytes.saturating_sub(item.cost);
            }
        }
    }

    /// Delete the item held under `key`, and answer whether one was held.
    pub fn delete(&mut self, key: &[u8], now: SystemTime) -> bool {
        self.drop_if_gone(key, now);
        match self.items.remove(key) {
            Some(item) => {
                self.used_bytes = self.used_bytes.saturating_sub(item.cost);
                self.counters.delete_hits = self.counters.delete_hits.saturating_add(1);
                true
            }
            None => {
                self.counters.delete_misses = self.counters.delete_misses.saturating_add(1);
                false
            }
        }
    }

    /// Add `delta` to the item held under `key` (`incr`), or take it away (`decr`, which
    /// "will never result in a 'negative value' (or cause the item to be deleted)" and so
    /// floors at zero).
    ///
    /// The value an `incr` overflows with wraps, which is what a 64-bit unsigned counter
    /// does.
    pub fn arithmetic(
        &mut self,
        key: &[u8],
        delta: u64,
        increment: bool,
        limits: ItemLimits,
        now: SystemTime,
    ) -> Arithmetic {
        self.drop_if_gone(key, now);
        let Some(item) = self.items.get(key) else {
            self.counters.incr_misses = self.counters.incr_misses.saturating_add(1);
            return Arithmetic::NotFound;
        };
        let Some(held) = ::std::str::from_utf8(&item.value)
            .ok()
            .map(str::trim)
            .and_then(|text| text.parse::<u64>().ok())
        else {
            return Arithmetic::NonNumeric;
        };
        let updated = match increment {
            true => held.wrapping_add(delta),
            false => held.saturating_sub(delta),
        };
        let (flags, expires_at) = (item.flags, item.expires_at);
        self.counters.incr_hits = self.counters.incr_hits.saturating_add(1);
        self.write(
            key,
            updated.to_string().into_bytes(),
            flags,
            expires_at,
            limits,
            now,
        );
        Arithmetic::Value(updated)
    }

    /// Give the item held under `key` a new expiry, and answer whether one was held
    /// (`touch`).
    pub fn touch(&mut self, key: &[u8], expires_at: Option<SystemTime>, now: SystemTime) -> bool {
        self.drop_if_gone(key, now);
        let clock = self.next_clock();
        match self.items.get_mut(key) {
            Some(item) => {
                item.expires_at = expires_at;
                item.touched = clock;
                true
            }
            None => false,
        }
    }

    /// Invalidate every item this node holds, at `due` — "invalidate all existing items
    /// immediately (by default) or after the expiration specified".
    ///
    /// A flush that falls due now takes the items at once; a delayed one is remembered and
    /// takes the items stored before it when it falls due, leaving anything stored after it
    /// alone.
    pub fn flush_all(&mut self, due: SystemTime, now: SystemTime) {
        self.flush_at = Some(due);
        self.expire_due(now);
    }

    /// Drop every item the clock has already taken: the ones whose expiry has passed and the
    /// ones a `flush_all` that has fallen due invalidated.
    ///
    /// This is the one write a read of this node makes: each of those items was gone at that
    /// instant whether or not anybody looked.
    pub fn expire_due(&mut self, now: SystemTime) {
        let flushed = self.flush_at.filter(|due| now >= *due);
        let gone: Vec<Vec<u8>> = self
            .items
            .iter()
            .filter(|(_, item)| item_is_gone(item, flushed, now))
            .map(|(key, _)| key.clone())
            .collect();
        for key in gone {
            if let Some(item) = self.items.remove(&key) {
                self.used_bytes = self.used_bytes.saturating_sub(item.cost);
                self.counters.expired_unfetched =
                    self.counters.expired_unfetched.saturating_add(1);
            }
        }
        if flushed.is_some() {
            // Every item the flush named is gone; what was stored after it stands, so the
            // flush has nothing left to do.
            self.flush_at = None;
        }
    }

    /// Drop the item held under `key` if the clock has taken it, which every command that
    /// names one does before it reads or writes it.
    fn drop_if_gone(&mut self, key: &[u8], now: SystemTime) {
        let flushed = self.flush_at.filter(|due| now >= *due);
        let gone = self
            .items
            .get(key)
            .is_some_and(|item| item_is_gone(item, flushed, now));
        if gone {
            if let Some(item) = self.items.remove(key) {
                self.used_bytes = self.used_bytes.saturating_sub(item.cost);
                self.counters.expired_unfetched =
                    self.counters.expired_unfetched.saturating_add(1);
            }
        }
    }

    /// How many items this node holds, which `stats` reports as `curr_items`.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// What the items held occupy, which `stats` reports as `bytes`.
    pub fn used_bytes(&self) -> usize {
        self.used_bytes
    }

    /// The `stats` lines this node answers with, in the order `stats` reports them: the
    /// counters it kept, beside what it holds now.
    pub fn stats(&self) -> Vec<(&'static str, String)> {
        let counters = &self.counters;
        vec![
            ("curr_items", self.items.len().to_string()),
            ("total_items", counters.total_items.to_string()),
            ("bytes", self.used_bytes.to_string()),
            ("cmd_get", counters.cmd_get.to_string()),
            ("cmd_set", counters.cmd_set.to_string()),
            ("get_hits", counters.get_hits.to_string()),
            ("get_misses", counters.get_misses.to_string()),
            ("delete_hits", counters.delete_hits.to_string()),
            ("delete_misses", counters.delete_misses.to_string()),
            ("incr_hits", counters.incr_hits.to_string()),
            ("incr_misses", counters.incr_misses.to_string()),
            ("evictions", counters.evictions.to_string()),
            ("expired_unfetched", counters.expired_unfetched.to_string()),
        ]
    }

    /// The next reading of this store's logical clock.
    fn next_clock(&mut self) -> u64 {
        self.clock = self.clock.saturating_add(1);
        self.clock
    }
}

/// Whether the clock has taken `item`: its expiry has passed, or a `flush_all` that has
/// fallen due at `flushed` invalidated it.
fn item_is_gone(item: &Item, flushed: Option<SystemTime>, now: SystemTime) -> bool {
    if item.expires_at.is_some_and(|due| now >= due) {
        return true;
    }
    flushed.is_some_and(|due| item.stored_at < due)
}

/// What an item occupies: its key, its value and the record holding them.
fn item_cost(key_bytes: usize, value_bytes: usize) -> usize {
    key_bytes
        .saturating_add(value_bytes)
        .saturating_add(ITEM_OVERHEAD_BYTES)
}

/// The instant the `exptime` a client sent names, read the way the protocol reads one: zero
/// is "never expires", a value at or below [`RELATIVE_EXPIRY_SECONDS`] is that many seconds
/// from now, a larger one is an absolute Unix time, and a negative one is "immediately
/// invalid".
///
/// A value no clock of this machine can represent — an `exptime` near the top of its range —
/// names an instant that is further off than any item lives, so it is read as an item with no
/// expiry at all rather than as an arithmetic this process cannot carry out.
#[must_use]
pub fn expiry_at(exptime: i64, now: SystemTime) -> Option<SystemTime> {
    if exptime == 0 {
        return None;
    }
    if exptime < 0 {
        return Some(now);
    }
    let seconds = Duration::from_secs(exptime.unsigned_abs());
    match exptime.unsigned_abs() <= RELATIVE_EXPIRY_SECONDS {
        true => now.checked_add(seconds),
        false => ::std::time::UNIX_EPOCH.checked_add(seconds),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ceiling no row of these tests reaches, so what they observe is the command's own
    /// reading rather than an eviction.
    const ROOMY: ItemLimits = ItemLimits {
        max_item_bytes: 1024 * 1024,
        max_bytes: 1024 * 1024,
    };

    /// One storage command of the rows below: what the session would hand the store.
    fn write<'key>(
        op: StorageOp,
        key: &'key [u8],
        value: &[u8],
        flags: u32,
        expires_at: Option<SystemTime>,
        cas: u64,
    ) -> Write<'key> {
        Write {
            op,
            key,
            value: value.to_vec(),
            flags,
            expires_at,
            cas,
        }
    }

    fn stored(items: &mut MemcachedItems, key: &[u8], value: &[u8], now: SystemTime) -> Stored {
        items.store(write(StorageOp::Set, key, value, 0, None, 0), ROOMY, now)
    }

    /// RULE: a storage command's condition is read against what the node holds NOW — `add`
    /// only where the key is free, `replace`, `append` and `prepend` only where it is taken,
    /// `cas` only where nobody has written since the client read it — and the answer is the
    /// one the protocol states for that outcome.
    #[test]
    fn each_storage_command_is_answered_by_the_condition_it_carries() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let mut items = MemcachedItems::default();

        // The rows span the commands and both sides of each condition.
        assert_eq!(
            items.store(write(StorageOp::Add, b"k", b"1", 0, None, 0), ROOMY, now),
            Stored::Stored,
            "case \"add on a free key\": expected STORED"
        );
        assert_eq!(
            items.store(write(StorageOp::Add, b"k", b"2", 0, None, 0), ROOMY, now),
            Stored::NotStored,
            "case \"add on a taken key\": expected NOT_STORED"
        );
        assert_eq!(
            items.store(
                write(StorageOp::Replace, b"free", b"2", 0, None, 0),
                ROOMY,
                now
            ),
            Stored::NotStored,
            "case \"replace on a free key\": expected NOT_STORED"
        );
        assert_eq!(
            items.store(
                write(StorageOp::Append, b"k", b"-tail", 7, None, 0),
                ROOMY,
                now
            ),
            Stored::Stored,
            "case \"append on a taken key\": expected STORED"
        );
        let held = items.get(b"k", now).expect("the key is held");
        assert_eq!(
            (held.value.clone(), held.flags),
            (b"1-tail".to_vec(), 0),
            "case \"append\": the bytes go after the existing ones and the flags are the \
             item's own, got {:?}/{}",
            String::from_utf8_lossy(&held.value),
            held.flags
        );
        let cas = held.cas;
        assert_eq!(
            items.store(write(StorageOp::Cas, b"k", b"9", 0, None, cas), ROOMY, now),
            Stored::Stored,
            "case \"cas with the identity just read\": expected STORED"
        );
        assert_eq!(
            items.store(write(StorageOp::Cas, b"k", b"8", 0, None, cas), ROOMY, now),
            Stored::Exists,
            "case \"cas with a stale identity\": expected EXISTS"
        );
        assert_eq!(
            items.store(write(StorageOp::Cas, b"free", b"8", 0, None, 1), ROOMY, now),
            Stored::NotFound,
            "case \"cas on a free key\": expected NOT_FOUND"
        );
        let too_large = vec![b'x'; ROOMY.max_item_bytes + 1];
        assert_eq!(
            items.store(
                write(StorageOp::Set, b"k", &too_large, 0, None, 0),
                ROOMY,
                now
            ),
            Stored::TooLarge,
            "case \"an item past max_item_size\": expected the node to refuse it"
        );
    }

    /// RULE: an item is gone once the clock has taken it — its own expiry has passed, or a
    /// `flush_all` that has fallen due invalidated what was stored before it — whether or not
    /// anybody looked in between.
    #[test]
    fn the_clock_takes_an_item_at_its_expiry_and_at_a_flush() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let rows: &[(&str, i64, u64, bool)] = &[
            ("an item with no expiry", 0, 86_400, true),
            ("a relative expiry not yet passed", 60, 30, true),
            ("a relative expiry passed", 60, 61, false),
            ("the bound itself", RELATIVE_EXPIRY_SECONDS as i64, 10, true),
            (
                "an absolute Unix time already passed",
                1_600_000_000,
                0,
                false,
            ),
            ("an exptime below zero", -1, 0, false),
        ];
        for (case, exptime, after, expected) in rows {
            let mut items = MemcachedItems::default();
            let expires_at = expiry_at(*exptime, now);
            items.store(
                write(StorageOp::Set, b"k", b"v", 0, expires_at, 0),
                ROOMY,
                now,
            );
            let later = now + Duration::from_secs(*after);
            let held = items.get(b"k", later).is_some();
            assert_eq!(
                held, *expected,
                "case {case:?}: expected the item to be held {expected} {after}s later, got \
                 {held}"
            );
        }

        // A delayed flush takes what was stored before it and leaves what was stored after.
        let mut items = MemcachedItems::default();
        stored(&mut items, b"before", b"v", now);
        items.flush_all(now + Duration::from_secs(10), now);
        assert!(
            items.get(b"before", now).is_some(),
            "case \"a flush not yet due\": the item stands until the flush falls due"
        );
        let after_flush = now + Duration::from_secs(11);
        stored(&mut items, b"after", b"v", after_flush);
        assert!(
            items.get(b"before", after_flush).is_none(),
            "case \"a flush fallen due\": the item stored before it is gone"
        );
        assert!(
            items.get(b"after", after_flush).is_some(),
            "case \"a flush fallen due\": the item stored after it stands"
        );
    }

    /// RULE: an `exptime` at the extremes of its range is read rather than computed into an
    /// instant no clock of this machine holds — the value is a client's, so it may be anything
    /// the field can carry.
    #[test]
    fn an_exptime_at_the_extremes_of_its_range_is_read_and_not_computed() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        // The rows span the ends of the field and both sides of the bound between a relative
        // and an absolute reading, with whether the item is still held at `now`.
        let rows: &[(&str, i64, bool)] = &[
            ("the top of the field", i64::MAX, true),
            ("one below the top", i64::MAX - 1, true),
            ("the bottom of the field", i64::MIN, false),
            ("the bound itself", RELATIVE_EXPIRY_SECONDS as i64, true),
            // Past the bound the value is an absolute Unix time, and 30 days and a second
            // after the epoch is long gone.
            ("one past the bound", RELATIVE_EXPIRY_SECONDS as i64 + 1, false),
        ];
        for (case, exptime, expected) in rows {
            let expires_at = expiry_at(*exptime, now);
            // Whatever it reads to, the item it is stored with is held or gone rather than
            // taking the node down with it.
            let mut items = MemcachedItems::default();
            let answered = items.store(
                write(StorageOp::Set, b"k", b"v", 0, expires_at, 0),
                ROOMY,
                now,
            );
            assert_eq!(
                answered,
                Stored::Stored,
                "case {case:?}: an item carrying the exptime {exptime} must be stored"
            );
            let held = items.get(b"k", now).is_some();
            assert_eq!(
                held, *expected,
                "case {case:?}: expected the item to be held {expected} at the instant it was \
                 stored, got {held}"
            );
        }
    }

    /// RULE: a node holds no more than its ceiling: a write past it frees room by evicting
    /// the least recently used items, and an item that cannot fit at all is not held.
    #[test]
    fn a_full_node_frees_room_by_evicting_the_least_recently_used() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let limits = ItemLimits {
            max_item_bytes: 1024,
            // Room for two items of the size below and no more.
            max_bytes: item_cost(1, 16) * 2,
        };
        let mut items = MemcachedItems::default();
        let value = vec![b'x'; 16];
        for key in [b"a", b"b"] {
            items.store(write(StorageOp::Set, key, &value, 0, None, 0), limits, now);
        }
        // Read `a`, so `b` is the least recently used when the third item arrives.
        assert!(
            items.get(b"a", now).is_some(),
            "case \"a node under its ceiling\": both items are held"
        );
        items.store(write(StorageOp::Set, b"c", &value, 0, None, 0), limits, now);
        let held: Vec<bool> = [b"a", b"b", b"c"]
            .iter()
            .map(|key| items.get(key.as_slice(), now).is_some())
            .collect();
        assert_eq!(
            held,
            vec![true, false, true],
            "case \"a write past the ceiling\": the least recently used item is the one \
             evicted, got {held:?}"
        );
        assert!(
            items.used_bytes() <= limits.max_bytes,
            "case \"a write past the ceiling\": the node stays within its ceiling, got {} of \
             {}",
            items.used_bytes(),
            limits.max_bytes
        );
    }

    /// RULE: `incr` and `decr` read the item as a decimal number, `decr` never goes below
    /// zero, and a value that is no number at all is refused rather than overwritten.
    #[test]
    fn arithmetic_reads_the_item_as_a_decimal_number() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let mut items = MemcachedItems::default();
        stored(&mut items, b"counter", b"7", now);
        let rows: &[(&str, u64, bool, Arithmetic)] = &[
            ("incr by two", 2, true, Arithmetic::Value(9)),
            ("decr by four", 4, false, Arithmetic::Value(5)),
            ("decr past zero", 99, false, Arithmetic::Value(0)),
        ];
        for (case, delta, increment, expected) in rows {
            let answered = items.arithmetic(b"counter", *delta, *increment, ROOMY, now);
            assert_eq!(
                &answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
        assert_eq!(
            items.arithmetic(b"free", 1, true, ROOMY, now),
            Arithmetic::NotFound,
            "case \"a key that is free\": expected NOT_FOUND"
        );
        stored(&mut items, b"text", b"abc", now);
        assert_eq!(
            items.arithmetic(b"text", 1, true, ROOMY, now),
            Arithmetic::NonNumeric,
            "case \"a value that is no number\": expected the node to refuse it"
        );
        let held = items.get(b"text", now).expect("the key is held");
        assert_eq!(
            held.value,
            b"abc".to_vec(),
            "case \"a value that is no number\": the item is left as it was, got {:?}",
            String::from_utf8_lossy(&held.value)
        );
    }
}
