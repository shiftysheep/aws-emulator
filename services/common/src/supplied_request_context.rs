// SPDX-License-Identifier: CC0-1.0

//! The SERVICE-SPECIFIC condition context keys one emulated service supplies for the calls it
//! makes as a resource of its own — written by that service, read by the service that has to
//! authorize those calls.
//!
//! A request AWS serves carries more in its context than the request itself says: when a
//! service makes a call for one of its resources, it supplies the keys that name that resource
//! to the service it calls, and a grant written over one of them is decided against it. The
//! shape is a CodeBuild build's own write to the account's object store, made as the project's
//! service role: the request carries the project the build belongs to, so a grant on that role
//! written over `${codebuild:projectArn}` — the policy variable, or a `Condition` over the key
//! — resolves to the project whose build is calling and scopes the role to it. The service
//! being called cannot know any of that: it holds no record of the caller's resources.
//!
//! WHICH CREDENTIAL the call presents is what says so, the way every other fact about a caller
//! is keyed in this crate ([`crate::vpc_attributed_calls`], [`crate::service_principal_calls`]):
//! the calling service records here, under the access key id of the credential it signs those
//! calls with, the pairs it supplies; the service serving the call reads the record for the
//! access key id the call's SIGNATURE was verified against — the one thing about a request a
//! client cannot choose for itself — and puts the pairs into the request context it decides the
//! call under. So no client can claim a context key by sending a header, and a call no such
//! service made carries no value for any of them.
//!
//! A record lives only as long as the credential it belongs to: the calling service states the
//! instant past which it decides nothing — the expiry of the session it was minted for — so a
//! record never outlives the credential a client could present. Bounded like every other shared
//! directory here: [`MAX_SUPPLIED_CONTEXTS`] records at most, and the cap REFUSES a new record
//! rather than evicting a live one — a refused record leaves the call carrying no supplied key
//! at all, which is the narrower answer.
//!
//! LOCK ORDER: this directory's lock is taken alone — nothing here reaches another store — so a
//! caller may ask it while holding a guard of its own.

use std::collections::HashMap;
use std::time::SystemTime;

/// How many credentials this directory names at once.
///
/// An EMULATOR ceiling, not an AWS quota: a record is written per credential a service mints
/// for a resource of its own, so the directory needs a declared cap.
pub const MAX_SUPPLIED_CONTEXTS: usize = 1_024;

/// How many pairs ONE credential's record carries, so a caller cannot grow the directory
/// through the record rather than through the number of records.
pub const MAX_SUPPLIED_PAIRS: usize = 16;

/// What ONE credential's calls carry in their request context beyond the request itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuppliedContext {
    /// The `(key, value)` pairs the calling service supplies, each key spelled as the service
    /// publishes it (`codebuild:projectArn`). At most [`MAX_SUPPLIED_PAIRS`] are kept.
    pub pairs: Vec<(String, String)>,
    /// The instant past which the record decides nothing: the expiry of the credential it was
    /// written for, so a record outlives neither that credential nor the clock.
    pub expires_at: SystemTime,
}

/// The credentials a service supplies a request context for right now, keyed by the access key
/// id each one's calls are signed with.
#[derive(Debug, Default)]
pub struct SuppliedRequestContexts {
    /// At most [`MAX_SUPPLIED_CONTEXTS`] records.
    contexts: HashMap<String, SuppliedContext>,
}

impl SuppliedRequestContexts {
    /// Remember that every call signed with `access_key_id` carries `context`'s pairs.
    ///
    /// Prunes first: a record whose deadline the clock has passed can decide nothing, so it is
    /// dropped — owed at this instant whether or not anybody is calling. `false` when the
    /// directory is at [`MAX_SUPPLIED_CONTEXTS`] live records and nothing was written.
    pub fn remember(
        &mut self,
        access_key_id: impl Into<String>,
        mut context: SuppliedContext,
        now: SystemTime,
    ) -> bool {
        self.contexts.retain(|_, held| now < held.expires_at);
        let key = access_key_id.into();
        if self.contexts.len() >= MAX_SUPPLIED_CONTEXTS && !self.contexts.contains_key(&key) {
            return false;
        }
        context.pairs.truncate(MAX_SUPPLIED_PAIRS);
        self.contexts.insert(key, context);
        true
    }

    /// What the calls signed with `access_key_id` carry, or `None` when this directory holds no
    /// record of that credential the clock has not already passed.
    #[must_use]
    pub fn context(&self, access_key_id: &str, now: SystemTime) -> Option<&SuppliedContext> {
        self.contexts
            .get(access_key_id)
            .filter(|context| now < context.expires_at)
    }

    /// Forget the credential `access_key_id` — called by the service that remembered it once
    /// the work it belongs to is over, so a record never outlives that work.
    pub fn forget(&mut self, access_key_id: &str) {
        self.contexts.remove(access_key_id);
    }

    /// How many records the directory holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.contexts.len()
    }

    /// Whether the directory holds no record at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.contexts.is_empty()
    }
}

/// The condition pairs a call signed with `access_key_id` carries BECAUSE the service that
/// minted that credential supplies them.
///
/// EMPTY for every other caller — a credential no service supplies a context for — which is
/// what makes those keys ABSENT for such a request. This is the whole read side: a service
/// deciding a request chains these pairs onto the context it read off the request itself.
#[must_use]
pub fn supplied_conditions(
    directory: Option<&SuppliedRequestContexts>,
    access_key_id: &str,
    now: SystemTime,
) -> Vec<(String, String)> {
    directory
        .and_then(|held| held.context(access_key_id, now))
        .map(|context| context.pairs.clone())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// One record carrying `pairs`, due `seconds` from `now`.
    fn context(pairs: &[(&str, &str)], now: SystemTime, seconds: u64) -> SuppliedContext {
        SuppliedContext {
            pairs: pairs
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect(),
            expires_at: now + Duration::from_secs(seconds),
        }
    }

    /// RULE: a record answers for the one credential it was written for and only while that
    /// credential lives — the rows differ along the access key id asked about, whether the
    /// record was forgotten, and whether the clock has passed its deadline.
    #[test]
    fn a_record_answers_for_its_own_credential_and_window() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let mut directory = SuppliedRequestContexts::default();
        assert!(
            directory.remember(
                "EMULATORAKONE",
                context(&[("codebuild:projectArn", "arn:aws:codebuild:::project/one")], now, 30),
                now,
            ),
            "case \"the first record\": the directory must accept it"
        );
        directory.remember(
            "EMULATORAKTWO",
            context(&[("codebuild:projectArn", "arn:aws:codebuild:::project/two")], now, 30),
            now,
        );
        for (case, key, expected) in [
            (
                "the first credential",
                "EMULATORAKONE",
                vec![(
                    "codebuild:projectArn".to_string(),
                    "arn:aws:codebuild:::project/one".to_string(),
                )],
            ),
            (
                "the second credential",
                "EMULATORAKTWO",
                vec![(
                    "codebuild:projectArn".to_string(),
                    "arn:aws:codebuild:::project/two".to_string(),
                )],
            ),
            ("a credential nothing remembered", "EMULATORAKNONE", Vec::new()),
        ] {
            let pairs = supplied_conditions(Some(&directory), key, now);
            assert_eq!(
                pairs, expected,
                "case {case:?}: expected {expected:?}, got {pairs:?}"
            );
        }
        directory.forget("EMULATORAKONE");
        assert!(
            supplied_conditions(Some(&directory), "EMULATORAKONE", now).is_empty(),
            "case \"a forgotten credential\": expected no pair at all"
        );
        let past = now + Duration::from_secs(31);
        assert!(
            supplied_conditions(Some(&directory), "EMULATORAKTWO", past).is_empty(),
            "case \"a credential the clock has passed\": expected no pair at all"
        );
        assert!(
            supplied_conditions(None, "EMULATORAKTWO", now).is_empty(),
            "case \"an engine with no directory\": expected no pair at all"
        );
    }

    /// RULE: the directory never grows past its caps, and the record cap refuses the NEW record
    /// rather than evicting a live one, so a credential already in use keeps its context.
    #[test]
    fn the_caps_refuse_a_new_record_and_keep_every_live_one() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let mut directory = SuppliedRequestContexts::default();
        directory.remember("EMULATORAKFIRST", context(&[("a:key", "first")], now, 300), now);
        for index in 0..MAX_SUPPLIED_CONTEXTS + 8 {
            directory.remember(
                format!("EMULATORAK{index}"),
                context(&[("a:key", "later")], now, 300),
                now,
            );
            assert!(
                directory.len() <= MAX_SUPPLIED_CONTEXTS,
                "case record {index}: expected at most {MAX_SUPPLIED_CONTEXTS} records, got {}",
                directory.len()
            );
        }
        let first = supplied_conditions(Some(&directory), "EMULATORAKFIRST", now);
        assert_eq!(
            first,
            vec![("a:key".to_string(), "first".to_string())],
            "case \"the record held before the cap was reached\": it must still answer, got \
             {first:?}"
        );
        let many: Vec<(&str, &str)> = (0..MAX_SUPPLIED_PAIRS + 4)
            .map(|_| ("a:key", "value"))
            .collect();
        let mut narrow = SuppliedRequestContexts::default();
        narrow.remember("EMULATORAKMANY", context(&many, now, 300), now);
        let held = supplied_conditions(Some(&narrow), "EMULATORAKMANY", now);
        assert_eq!(
            held.len(),
            MAX_SUPPLIED_PAIRS,
            "case \"a record carrying more pairs than the cap\": expected {MAX_SUPPLIED_PAIRS}, \
             got {}",
            held.len()
        );
    }
}
