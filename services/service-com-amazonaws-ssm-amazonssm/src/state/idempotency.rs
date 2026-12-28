// SPDX-License-Identifier: CC0-1.0

//! What an idempotency token has already run.
//!
//! "User-provided idempotency token" (`ClientToken`, an `@idempotencyToken` on every create
//! and register of this service that takes one): a second call carrying one token is a RETRY
//! of the call that token already ran, and the same token carrying different members is "an
//! idempotent operation … called with different parameters"
//! (`IdempotentParameterMismatch`) — a second call rather than a retry.
//!
//! What a token is remembered by is the SERVICE, not the resource the call minted: deleting
//! that resource releases nothing, so a register that reuses the token of a task it has since
//! deregistered is judged against the register that token already ran, exactly as one that
//! reuses the token of a task still there is. Nor does it matter whether that first call went on
//! to mint anything: the token identifies the CALL the service ADMITTED, so a call that was
//! admitted and then refused still leaves the parameters it was admitted with
//! ([`IdempotentCall::resource_id`] is what tells the two apart). That is what this ledger
//! holds — the fingerprint of the request the token ran and the id it minted, keyed by
//! `(region, operation, token)` — so one token means one call per operation of one Region,
//! and two operations that happen to be handed the same token are two calls.
//!
//! The ledger is BOUNDED ([`MAX_REMEMBERED_CALLS_PER_REGION`]): a caller may send as many
//! tokens as it likes, so the oldest remembered call of a Region is dropped to make room for a
//! new one rather than letting the process grow with the requests it has served.

use std::time::SystemTime;

use super::ComAmazonawsSsmAmazonssmState;

/// How many calls ONE Region remembers by their idempotency token.
///
/// An emulator resource guard rather than a documented limit: the ledger is keyed by a value
/// the CALLER chooses, so it is finite by construction and the oldest entry makes room for a
/// new one ([`ComAmazonawsSsmAmazonssmState::remember_idempotent_call`]).
pub const MAX_REMEMBERED_CALLS_PER_REGION: usize = 4096;

/// How many calls this store remembers across EVERY Region.
///
/// The Region a call is remembered under comes from the request's own credential scope
/// ([`super::request_region`]), so it is a value the caller chooses as much as the token is:
/// the per-Region ceiling above alone would be one ceiling per caller-chosen partition of the
/// key space and the ledger could grow without bound. This is the guard that keeps the process
/// finite however many Regions a caller signs for, the way every other caller-Region-keyed
/// store of this service pairs its per-Region quota with a total one
/// ([`super::associations::MAX_ASSOCIATIONS_TOTAL`]).
pub const MAX_REMEMBERED_CALLS_TOTAL: usize = 4 * MAX_REMEMBERED_CALLS_PER_REGION;

/// What ONE idempotency token already ran.
#[derive(Debug, Clone)]
pub struct IdempotentCall {
    /// The members that call SUPPLIED, rendered as one canonical string: two calls carrying
    /// one token are the same call when their supplied members render the same way, and
    /// different calls when they do not, which is what
    /// `IdempotentParameterMismatch` reports.
    pub fingerprint: String,
    /// The id that call minted, which is what a RETRY of it reports — the retry reports the
    /// call's own answer rather than minting a second resource — or `None` when the call was
    /// admitted and minted nothing, which leaves a retry of it to be processed afresh.
    pub resource_id: Option<String>,
    /// When the call was remembered, which is the order the ledger gives up room in.
    recorded_at: SystemTime,
}

impl ComAmazonawsSsmAmazonssmState {
    /// What `token` already ran at `operation` in `region`, or `None` when no call carrying
    /// that token has run there.
    pub fn idempotent_call(
        &self,
        region: &str,
        operation: &str,
        token: &str,
    ) -> Option<&IdempotentCall> {
        self.idempotent_calls.get(&(
            region.to_string(),
            operation.to_string(),
            token.to_string(),
        ))
    }

    /// Remember that `token` ran `operation` in `region` with `fingerprint`, minting
    /// `resource_id` — `None` while the call it identifies has minted nothing.
    ///
    /// Past [`MAX_REMEMBERED_CALLS_PER_REGION`] remembered calls of that Region, or
    /// [`MAX_REMEMBERED_CALLS_TOTAL`] across every Region, the call remembered longest ago
    /// gives up its room: a caller that keeps sending fresh tokens — or signing for fresh
    /// Regions — loses the oldest answers rather than growing this process without bound.
    pub fn remember_idempotent_call(
        &mut self,
        region: &str,
        operation: &str,
        token: &str,
        fingerprint: String,
        resource_id: Option<String>,
        now: SystemTime,
    ) {
        // The TOTAL guard first, and across every Region, because the Region is half of a key
        // the caller chooses: the entry remembered longest ago anywhere gives up its room.
        while self.idempotent_calls.len() >= MAX_REMEMBERED_CALLS_TOTAL {
            let Some(oldest) = self.oldest_remembered_call(None) else {
                break;
            };
            self.idempotent_calls.remove(&oldest);
        }
        if self.remembered_calls_in_region(region) >= MAX_REMEMBERED_CALLS_PER_REGION {
            if let Some(oldest) = self.oldest_remembered_call(Some(region)) {
                self.idempotent_calls.remove(&oldest);
            }
        }
        self.idempotent_calls.insert(
            (
                region.to_string(),
                operation.to_string(),
                token.to_string(),
            ),
            IdempotentCall {
                fingerprint,
                resource_id,
                recorded_at: now,
            },
        );
    }

    /// How many calls `region` remembers.
    fn remembered_calls_in_region(&self, region: &str) -> usize {
        self.idempotent_calls
            .keys()
            .filter(|(held, _, _)| held == region)
            .count()
    }

    /// The key of the call remembered longest ago — in `region` when one is named, and
    /// anywhere when none is — with the key order breaking a tie so the choice is total.
    fn oldest_remembered_call(&self, region: Option<&str>) -> Option<(String, String, String)> {
        self.idempotent_calls
            .iter()
            .filter(|((held, _, _), _)| region.is_none_or(|region| held == region))
            .min_by(|(left_key, left), (right_key, right)| {
                left.recorded_at
                    .cmp(&right.recorded_at)
                    .then_with(|| left_key.cmp(right_key))
            })
            .map(|(key, _)| key.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A store with nothing in it, which is what each case below starts from.
    fn store() -> ComAmazonawsSsmAmazonssmState {
        ComAmazonawsSsmAmazonssmState::default()
    }

    /// An instant `seconds` after the epoch, so a case can order what it remembers.
    fn at(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + ::std::time::Duration::from_secs(seconds)
    }

    /// RULE: a token is remembered per Region and per operation, so the same token is one call
    /// of one operation of one Region and a different call anywhere else.
    #[test]
    fn a_token_is_remembered_per_region_and_operation() {
        let mut held = store();
        held.remember_idempotent_call(
            "us-west-2",
            "RegisterTaskWithMaintenanceWindow",
            "token",
            "fingerprint".to_string(),
            Some("task-1".to_string()),
            at(1),
        );

        // (case, region, operation, whether that pair remembers the token)
        let cases: Vec<(&str, &str, &str, bool)> = vec![
            (
                "the region and operation it ran at",
                "us-west-2",
                "RegisterTaskWithMaintenanceWindow",
                true,
            ),
            (
                "another region",
                "eu-central-1",
                "RegisterTaskWithMaintenanceWindow",
                false,
            ),
            (
                "another operation",
                "us-west-2",
                "RegisterTargetWithMaintenanceWindow",
                false,
            ),
        ];
        for (case, region, operation, remembered) in cases {
            let found = held.idempotent_call(region, operation, "token").is_some();
            assert_eq!(
                found, remembered,
                "case {case:?}: expected remembered={remembered}, got {found}"
            );
        }
        let call = held
            .idempotent_call("us-west-2", "RegisterTaskWithMaintenanceWindow", "token")
            .expect("case the region and operation it ran at: expected the remembered call");
        assert_eq!(
            (call.fingerprint.as_str(), call.resource_id.as_deref()),
            ("fingerprint", Some("task-1")),
            "case the remembered call: expected the fingerprint and id the call ran with, got \
             {call:?}"
        );
    }

    /// RULE: the ledger is bounded — past the ceiling, the call remembered longest ago gives up
    /// its room and the newest is remembered.
    #[test]
    fn the_oldest_remembered_call_gives_up_its_room() {
        let mut held = store();
        for ordinal in 0..MAX_REMEMBERED_CALLS_PER_REGION {
            held.remember_idempotent_call(
                "us-west-2",
                "RegisterTaskWithMaintenanceWindow",
                &format!("token-{ordinal:05}"),
                "fingerprint".to_string(),
                Some(format!("task-{ordinal}")),
                at(ordinal as u64 + 1),
            );
        }
        held.remember_idempotent_call(
            "us-west-2",
            "RegisterTaskWithMaintenanceWindow",
            "token-newest",
            "fingerprint".to_string(),
            Some("task-newest".to_string()),
            at(MAX_REMEMBERED_CALLS_PER_REGION as u64 + 1),
        );

        // (case, the token, whether the ledger still holds it)
        let cases: Vec<(&str, String, bool)> = vec![
            (
                "the call remembered longest ago",
                "token-00000".to_string(),
                false,
            ),
            (
                "the call remembered next",
                "token-00001".to_string(),
                true,
            ),
            ("the newest call", "token-newest".to_string(), true),
        ];
        for (case, token, remembered) in cases {
            let found = held
                .idempotent_call("us-west-2", "RegisterTaskWithMaintenanceWindow", &token)
                .is_some();
            assert_eq!(
                found, remembered,
                "case {case:?}: expected remembered={remembered}, got {found}"
            );
        }
        assert_eq!(
            held.idempotent_calls.len(),
            MAX_REMEMBERED_CALLS_PER_REGION,
            "case the ceiling: expected the ledger to stay at its ceiling, got {}",
            held.idempotent_calls.len()
        );
    }

    /// RULE: the ledger is bounded across every REGION too — the Region a call is remembered
    /// under is half of a key the caller chooses, so the per-Region ceiling alone would be one
    /// ceiling per partition of that key space.
    #[test]
    fn the_ledger_is_bounded_across_every_region() {
        let mut held = store();
        // Enough Regions to pass the total ceiling several times over, each holding far fewer
        // calls than the per-Region one, so only the TOTAL guard can bound this.
        let regions = (MAX_REMEMBERED_CALLS_TOTAL / 8) + 4;
        let mut remembered = 0u64;
        for region in 0..regions {
            for ordinal in 0..8 {
                remembered += 1;
                held.remember_idempotent_call(
                    &format!("us-west-{region}"),
                    "RegisterTaskWithMaintenanceWindow",
                    &format!("token-{ordinal}"),
                    "fingerprint".to_string(),
                    Some(format!("task-{region}-{ordinal}")),
                    at(remembered),
                );
            }
        }
        assert!(
            held.idempotent_calls.len() <= MAX_REMEMBERED_CALLS_TOTAL,
            "case many Regions: expected at most {MAX_REMEMBERED_CALLS_TOTAL} remembered \
             calls, got {}",
            held.idempotent_calls.len()
        );
        // The newest call is still remembered: the ledger gives up its OLDEST room.
        assert!(
            held.idempotent_call(
                &format!("us-west-{}", regions - 1),
                "RegisterTaskWithMaintenanceWindow",
                "token-7"
            )
            .is_some(),
            "case many Regions: expected the newest call to be remembered"
        );
    }
}
