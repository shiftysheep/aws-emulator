// SPDX-License-Identifier: CC0-1.0

//! The AWS API calls an emulated service is making FROM INSIDE A VPC, for the service that has
//! to authorize them.
//!
//! A request AWS serves from inside a customer's VPC carries the network path it travelled in
//! its request context: "`aws:SourceVpc` — the VPC the request came through", "`aws:VpcSourceIp`
//! — the IP address from which a request is made, present only when the request is made through
//! a VPC endpoint" (AWS General Reference, *Global condition context keys*). That is what a
//! resource policy confining a bucket, a queue or a table to one VPC is written over, and the
//! documented way an account proves its data can be reached only from inside its own network: a
//! `Deny` of every write whose `aws:SourceVpc` is not that VPC refuses a caller outside it —
//! absence of the key satisfies the negated comparison — while the compute placed INSIDE the VPC
//! carries the value and is served.
//!
//! A service of this emulator that RUNS caller-supplied code places that code in a VPC by
//! standing elastic network interfaces up in the subnets a caller named (a Glue job run or
//! interactive session on a connection whose `PhysicalConnectionRequirements` name a subnet, a
//! Lambda function with a `VpcConfig`), and the code's own AWS calls then leave from those
//! interfaces. This directory is where that fact is recorded, so the service SERVING such a call
//! can answer the keys above for it.
//!
//! WHICH CREDENTIAL the call presents is what says so, the way every other fact about a caller
//! is keyed in this crate ([`crate::service_principal_calls`]): the service that placed the run
//! records here, under the access key id of the credential that run's calls are signed with, the
//! VPC those calls leave from and the private address of the interface they leave on; the
//! service serving the call reads the record for the access key id the call's SIGNATURE was
//! verified against — the one thing about a request a client cannot choose for itself — and puts
//! the pairs into the request context it decides the call under. So no client can claim to be
//! inside a VPC by sending a header, and a call no such run made carries no value for either
//! key.
//!
//! A record lives only while the run it belongs to does: the service writes it when the run is
//! placed and FORGETS it when that run's work is over, and a record whose deadline the clock has
//! passed answers nothing. Bounded like every other shared directory here:
//! [`MAX_ATTRIBUTED_CALLS`] records at most, and the cap REFUSES a new record rather than
//! evicting a live one — a refused record leaves the call carrying no VPC at all, which is the
//! narrower answer.
//!
//! LOCK ORDER: this directory's lock is taken alone — nothing here reaches another store — so a
//! caller may ask it while holding a guard of its own.

use std::collections::HashMap;
use std::time::SystemTime;

/// "`aws:SourceVpc` — the VPC the request came through" (AWS General Reference, *Global
/// condition context keys*): the one key that names the VPC a request was made from inside.
pub const SOURCE_VPC_CONDITION_KEY: &str = "aws:SourceVpc";

/// "`aws:VpcSourceIp` — the IP address from which a request is made, present only when the
/// request is made through a VPC endpoint" (same source): the private address of the interface
/// the call left on.
pub const VPC_SOURCE_IP_CONDITION_KEY: &str = "aws:VpcSourceIp";

/// How many in-flight runs this directory names at once.
///
/// An EMULATOR ceiling, not an AWS quota: a record is written per run placed in a VPC, so the
/// directory needs a declared cap.
pub const MAX_ATTRIBUTED_CALLS: usize = 1_024;

/// Where ONE credential's calls leave the account's network from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VpcAttributedCall {
    /// The VPC the calls come through, which is the value [`SOURCE_VPC_CONDITION_KEY`] carries.
    pub vpc_id: String,
    /// The private address of the interface they leave on, which is the value
    /// [`VPC_SOURCE_IP_CONDITION_KEY`] carries — and `None` where the placing service resolved
    /// none, in which case that key carries no value.
    pub source_address: Option<String>,
    /// The instant past which the record decides nothing: the placing service's own deadline for
    /// the run, so a record outlives neither the run nor the clock.
    pub expires_at: SystemTime,
}

/// The runs placed in a VPC right now, keyed by the access key id of the credential each one's
/// calls are signed with.
#[derive(Debug, Default)]
pub struct VpcAttributedCalls {
    /// At most [`MAX_ATTRIBUTED_CALLS`] records.
    calls: HashMap<String, VpcAttributedCall>,
}

impl VpcAttributedCalls {
    /// Remember that every call signed with `access_key_id` is made from inside `call`'s VPC,
    /// for as long as the run holding it lives.
    ///
    /// Prunes first: a record whose deadline the clock has passed can decide nothing, so it is
    /// dropped — owed at this instant whether or not anybody is calling. `false` when the
    /// directory is at [`MAX_ATTRIBUTED_CALLS`] live records and nothing was written.
    pub fn remember(
        &mut self,
        access_key_id: impl Into<String>,
        call: VpcAttributedCall,
        now: SystemTime,
    ) -> bool {
        self.calls.retain(|_, held| now < held.expires_at);
        let key = access_key_id.into();
        if self.calls.len() >= MAX_ATTRIBUTED_CALLS && !self.calls.contains_key(&key) {
            return false;
        }
        self.calls.insert(key, call);
        true
    }

    /// Where the calls signed with `access_key_id` leave from, or `None` when this directory
    /// holds no record of that credential the clock has not already passed.
    #[must_use]
    pub fn call(&self, access_key_id: &str, now: SystemTime) -> Option<&VpcAttributedCall> {
        self.calls
            .get(access_key_id)
            .filter(|call| now < call.expires_at)
    }

    /// Forget the credential `access_key_id` — called by the service that remembered it once the
    /// run it placed is over, so a record never outlives the work it describes.
    pub fn forget(&mut self, access_key_id: &str) {
        self.calls.remove(access_key_id);
    }

    /// How many records the directory holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.calls.len()
    }

    /// Whether the directory holds no record at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.calls.is_empty()
    }
}

/// The condition pairs a call signed with `access_key_id` carries BECAUSE it was made from
/// inside a VPC: the VPC it came through, and the private address it left on where the placing
/// service resolved one.
///
/// EMPTY for every other caller — a credential no run in a VPC was handed — which is what makes
/// the two keys ABSENT for such a request, the answer a service publishing them states about a
/// request that travelled no VPC path. This is the whole read side: a service deciding a request
/// chains these pairs onto the context it read off the request itself.
#[must_use]
pub fn source_vpc_conditions(
    directory: Option<&VpcAttributedCalls>,
    access_key_id: &str,
    now: SystemTime,
) -> Vec<(String, String)> {
    let Some(call) = directory.and_then(|held| held.call(access_key_id, now)) else {
        return Vec::new();
    };
    let mut pairs = vec![(SOURCE_VPC_CONDITION_KEY.to_string(), call.vpc_id.clone())];
    if let Some(address) = call.source_address.as_ref() {
        pairs.push((
            VPC_SOURCE_IP_CONDITION_KEY.to_string(),
            address.clone(),
        ));
    }
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// One record, due `seconds` from `now`.
    fn call(vpc_id: &str, address: Option<&str>, now: SystemTime, seconds: u64) -> VpcAttributedCall {
        VpcAttributedCall {
            vpc_id: vpc_id.to_string(),
            source_address: address.map(str::to_string),
            expires_at: now + Duration::from_secs(seconds),
        }
    }

    /// A record answers for the one credential it was written for and only while the run holding
    /// it lives: the rows differ along the access key id asked about, whether the record was
    /// forgotten and whether the clock has passed its deadline.
    #[test]
    fn a_record_answers_for_its_own_credential_and_window() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let mut directory = VpcAttributedCalls::default();
        assert!(
            directory.remember(
                "EMULATORAKONE",
                call("vpc-0123456789abcdef0", Some("10.0.1.5"), now, 30),
                now
            ),
            "case the first record: the directory must accept it"
        );
        directory.remember(
            "EMULATORAKTWO",
            call("vpc-0fedcba9876543210", None, now, 30),
            now,
        );

        for (case, key, expected) in [
            (
                "the first run's credential",
                "EMULATORAKONE",
                Some("vpc-0123456789abcdef0"),
            ),
            (
                "the second run's credential",
                "EMULATORAKTWO",
                Some("vpc-0fedcba9876543210"),
            ),
            ("a credential nothing remembered", "EMULATORAKNONE", None),
        ] {
            let found = directory
                .call(key, now)
                .map(|call| call.vpc_id.as_str());
            assert_eq!(
                found, expected,
                "case {case:?}: expected {expected:?}, got {found:?}"
            );
        }

        directory.forget("EMULATORAKONE");
        assert!(
            directory.call("EMULATORAKONE", now).is_none(),
            "case a forgotten run: expected no record, got {:?}",
            directory.call("EMULATORAKONE", now)
        );
        let past = now + Duration::from_secs(31);
        assert!(
            directory.call("EMULATORAKTWO", past).is_none(),
            "case a run the clock has passed: expected no record, got {:?}",
            directory.call("EMULATORAKTWO", past)
        );
    }

    /// The pairs a decision is handed: both keys for a run whose address was resolved, the VPC
    /// alone for one whose was not, and NONE at all for every other caller.
    #[test]
    fn the_pairs_are_the_keys_the_run_answers() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let mut directory = VpcAttributedCalls::default();
        directory.remember(
            "EMULATORAKADDRESS",
            call("vpc-0123456789abcdef0", Some("10.0.1.5"), now, 30),
            now,
        );
        directory.remember(
            "EMULATORAKNOADDRESS",
            call("vpc-0123456789abcdef0", None, now, 30),
            now,
        );

        for (case, key, expected) in [
            (
                "a run whose interface holds an address",
                "EMULATORAKADDRESS",
                vec![
                    (SOURCE_VPC_CONDITION_KEY.to_string(), "vpc-0123456789abcdef0".to_string()),
                    (VPC_SOURCE_IP_CONDITION_KEY.to_string(), "10.0.1.5".to_string()),
                ],
            ),
            (
                "a run placed with no address",
                "EMULATORAKNOADDRESS",
                vec![(
                    SOURCE_VPC_CONDITION_KEY.to_string(),
                    "vpc-0123456789abcdef0".to_string(),
                )],
            ),
            ("every other caller", "EMULATORAKNONE", Vec::new()),
        ] {
            let pairs = source_vpc_conditions(Some(&directory), key, now);
            assert_eq!(
                pairs, expected,
                "case {case:?}: expected {expected:?}, got {pairs:?}"
            );
        }

        assert!(
            source_vpc_conditions(None, "EMULATORAKADDRESS", now).is_empty(),
            "case \"an engine with no directory\": expected no pair at all"
        );
    }

    /// The directory never grows past its cap, and the cap refuses the NEW record rather than
    /// evicting a live one — so a run already in flight keeps its attribution.
    #[test]
    fn the_cap_refuses_a_new_record_and_keeps_every_live_one() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let mut directory = VpcAttributedCalls::default();
        directory.remember(
            "EMULATORAKFIRST",
            call("vpc-00000000000000001", None, now, 300),
            now,
        );
        for index in 0..MAX_ATTRIBUTED_CALLS + 8 {
            directory.remember(
                format!("EMULATORAK{index}"),
                call("vpc-00000000000000002", None, now, 300),
                now,
            );
            assert!(
                directory.len() <= MAX_ATTRIBUTED_CALLS,
                "case record {index}: expected at most {MAX_ATTRIBUTED_CALLS} records, got {}",
                directory.len()
            );
        }
        assert_eq!(
            directory
                .call("EMULATORAKFIRST", now)
                .map(|call| call.vpc_id.as_str()),
            Some("vpc-00000000000000001"),
            "case the record held before the cap was reached: it must still answer"
        );
    }
}
