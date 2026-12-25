// SPDX-License-Identifier: CC0-1.0

//! Waiting out the span a deleted IAM identity's going takes to reach a credential ALREADY
//! ISSUED for it.
//!
//! Deleting an IAM role or user is immediate in the account's own records — the entity reads
//! back as gone and no new session of it is vended — while a temporary credential already issued
//! for it keeps resolving until that going reaches the services that resolve one, a propagation
//! span later (`iam::state::CREDENTIAL_WITHDRAWAL_PROPAGATION_SECONDS`, which carries the rule).
//! A suite whose rule is about the FAR side of that boundary therefore has to wait for it.
//!
//! [`refused_once_withdrawn`] is that wait, and it waits for the CONDITION rather than for a
//! span: it re-reads the probe until the answer stops being served, up to a deadline far longer
//! than the span, so nothing here turns on how fast the host runs. It is written ONCE, because
//! every suite that reads a withdrawn credential's refusal needs it and a suite that polled its
//! own way would wait differently.
//!
//! The probes it is handed are READS — the identity report, an object read, a key description —
//! so re-reading one changes nothing a later caller sees.

use std::future::Future;
use std::time::{Duration, Instant};

/// How long [`refused_once_withdrawn`] keeps looking before it gives the last answer back: far
/// past the propagation span above, so a loaded or slow host cannot turn the wait into a
/// failure, and short enough that a credential that is never withdrawn is still reported.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long one look waits before the next: short against the span, so the first answer past it
/// is the one the case reads.
const BETWEEN_LOOKS: Duration = Duration::from_millis(50);

/// Re-read `probe` until `withdrawn` says its answer is the credential resolving to nobody, and
/// answer that; or, if that answer never comes, the last one read, which the caller then asserts
/// on and fails with.
///
/// `withdrawn` is the caller's own reading of its endpoint's answer, because what a service
/// answers WHILE the credential still resolves is not a served call everywhere: a call the
/// deleted principal's documents had allowed is refused for want of a grant the moment those
/// documents go, which is an answer of its own and not the refusal the rule is about.
pub(crate) async fn answered_once_withdrawn<P, F, S>(mut probe: P, withdrawn: S) -> (u16, String)
where
    P: FnMut() -> F,
    F: Future<Output = (u16, String)>,
    S: Fn(u16, &str) -> bool,
{
    let deadline = Instant::now() + DEADLINE;
    loop {
        let answered = probe().await;
        if withdrawn(answered.0, &answered.1) || Instant::now() >= deadline {
            return answered;
        }
        ::tokio::time::sleep(BETWEEN_LOOKS).await;
    }
}

/// [`answered_once_withdrawn`] for an endpoint that SERVES the credential until it is withdrawn:
/// the first answer that is not HTTP 200.
pub(crate) async fn refused_once_withdrawn<P, F>(probe: P) -> (u16, String)
where
    P: FnMut() -> F,
    F: Future<Output = (u16, String)>,
{
    answered_once_withdrawn(probe, |status, _| status != 200).await
}
