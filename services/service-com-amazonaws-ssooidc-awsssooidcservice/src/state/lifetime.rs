// SPDX-License-Identifier: CC0-1.0

//! When a stored record stops being usable.
//!
//! Every value this service vends under an `expiresIn` — a device authorization, an
//! access token, a refresh token — is usable from the instant it was minted until that
//! many seconds later, so "has this record run out at `now`?" has ONE answer for all of
//! them. [`TimeLimited`] is that answer: a record states only where its lifetime starts
//! and how many seconds it lasts, and the instant the lifetime ends
//! ([`TimeLimited::expires_at`]) and whether that instant has been reached
//! ([`TimeLimited::is_expired`]) are computed here, once. That one place carries the
//! parts of the rule a record type has no say in:
//!
//! * the boundary — a record is spent AT its expiry and from then on, never for the
//!   instant that falls exactly on it;
//! * the reading of a lifetime the wire type does not keep non-negative — `expiresIn` is
//!   a signed integer, and a lifetime of no seconds at all ends where it began.
//!
//! An in-process computation over the instants already in the store: it reads nothing
//! off the host and opens nothing.

use std::time::{Duration, SystemTime};

use super::{DeviceAuthorization, IssuedToken, RefreshGrant};

/// A stored record that stops being usable a stated number of seconds after it was
/// minted.
///
/// Implementing it is naming the two instants-and-seconds the record already carries;
/// the lifetime computation itself is not a record type's to restate.
pub trait TimeLimited {
    /// The instant this record's lifetime starts running: when it was minted.
    fn lifetime_start(&self) -> SystemTime;

    /// How many seconds this record stays usable, as its `expiresIn` states it.
    fn lifetime_seconds(&self) -> i32;

    /// The instant this record stops being usable.
    fn expires_at(&self) -> SystemTime {
        // A lifetime of fewer than zero seconds is no lifetime at all, so such a record
        // ends where it began: the conversion is what reads that, rather than a clamp
        // beside it.
        self.lifetime_start()
            + Duration::from_secs(u64::try_from(self.lifetime_seconds()).unwrap_or(0))
    }

    /// Whether this record's lifetime has run out at `now`.
    fn is_expired(&self, now: SystemTime) -> bool {
        now >= self.expires_at()
    }
}

impl TimeLimited for DeviceAuthorization {
    fn lifetime_start(&self) -> SystemTime {
        self.created_at
    }

    fn lifetime_seconds(&self) -> i32 {
        self.expires_in
    }
}

impl TimeLimited for IssuedToken {
    fn lifetime_start(&self) -> SystemTime {
        self.issued_at
    }

    fn lifetime_seconds(&self) -> i32 {
        self.expires_in
    }
}

impl TimeLimited for RefreshGrant {
    fn lifetime_start(&self) -> SystemTime {
        self.issued_at
    }

    fn lifetime_seconds(&self) -> i32 {
        self.expires_in
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the lifetime table: the case, the `expiresIn` the record was minted
    /// with, and how many seconds its lifetime lasts once the saturation has been read.
    type Row = (&'static str, i32, u64);

    /// What the rule generalises over: the number of seconds a record was minted for,
    /// including the values no lifetime at all can be read out of (zero and the negatives
    /// the signed wire type admits) and the largest one it can.
    const ROWS: &[Row] = &[
        ("an hour", 3_600, 3_600),
        ("one second", 1, 1),
        ("a day", 86_400, 86_400),
        ("no seconds at all", 0, 0),
        ("one second short of none", -1, 0),
        ("the most negative lifetime the wire type admits", i32::MIN, 0),
        (
            "the longest lifetime the wire type admits",
            i32::MAX,
            2_147_483_647,
        ),
    ];

    /// A fixed start instant the expected answers are computed against; the wall clock
    /// plays no part in the rule.
    fn start() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000)
    }

    fn device_authorization(expires_in: i32) -> DeviceAuthorization {
        DeviceAuthorization {
            device_code: String::new(),
            user_code: String::new(),
            client_id: String::new(),
            start_url: String::new(),
            region: String::new(),
            verification_uri: String::new(),
            verification_uri_complete: String::new(),
            created_at: start(),
            expires_in,
            interval: 5,
            status: crate::state::DeviceAuthStatus::Approved,
        }
    }

    fn issued_token(expires_in: i32) -> IssuedToken {
        IssuedToken {
            access_token: String::new(),
            refresh_token: None,
            id_token: None,
            identity: None,
            identity_context: None,
            client_id: String::new(),
            sign_in_session: String::new(),
            scopes: Vec::new(),
            token_type: String::new(),
            region: String::new(),
            issued_at: start(),
            expires_in,
        }
    }

    fn refresh_grant(expires_in: i32) -> RefreshGrant {
        RefreshGrant {
            refresh_token: String::new(),
            client_id: String::new(),
            scopes: Vec::new(),
            region: String::new(),
            issued_at: start(),
            expires_in,
            bound_access_token: String::new(),
            sign_in_session: String::new(),
            identity: None,
        }
    }

    /// Asserts the one rule against one record: its expiry falls `lifetime` seconds after
    /// the start instant, it is live for every instant before that one, and spent at it
    /// and after it.
    fn assert_rule(case: &str, record: &impl TimeLimited, lifetime: u64) {
        let expected = start() + Duration::from_secs(lifetime);
        let actual = record.expires_at();
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the expiry {expected:?}, got {actual:?}"
        );

        // The boundary is inclusive: a record is spent AT its expiry.
        assert!(
            record.is_expired(expected),
            "case {case:?}: a record at its own expiry {expected:?} reported itself live"
        );
        for past in [1, 60, 86_400] {
            let instant = expected + Duration::from_secs(past);
            assert!(
                record.is_expired(instant),
                "case {case:?}: a record {past}s past its expiry {expected:?} reported \
                 itself live"
            );
        }
        for remaining in [1, 60, 86_400] {
            if remaining > lifetime {
                continue;
            }
            let instant = expected - Duration::from_secs(remaining);
            assert!(
                !record.is_expired(instant),
                "case {case:?}: a record with {remaining}s of its lifetime left reported \
                 itself expired at {instant:?}"
            );
        }
    }

    /// RULE: every record this service hands out under an `expiresIn` expires that many
    /// seconds after it was minted — a lifetime of fewer than zero seconds being no
    /// lifetime at all — and is spent at that instant and from then on. The three record
    /// types answer it identically because they share the one computation.
    #[test]
    fn every_record_kind_reads_one_lifetime_rule() {
        for &(case, expires_in, lifetime) in ROWS {
            assert_rule(
                &format!("a device authorization minted for {case}"),
                &device_authorization(expires_in),
                lifetime,
            );
            assert_rule(
                &format!("an access token minted for {case}"),
                &issued_token(expires_in),
                lifetime,
            );
            assert_rule(
                &format!("a refresh token minted for {case}"),
                &refresh_grant(expires_in),
                lifetime,
            );
        }
    }
}
