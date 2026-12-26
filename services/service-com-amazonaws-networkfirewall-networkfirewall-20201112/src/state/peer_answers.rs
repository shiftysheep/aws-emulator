// SPDX-License-Identifier: CC0-1.0

//! The bound every ask this service makes of ANOTHER service is awaited under.
//!
//! A firewall operation answers from this service's own records; what it asks a peer service
//! ([`super::firewall_endpoints`], [`super::log_destinations`]) is one input to that answer,
//! and both of those modules already state what an ask the peer does not ANSWER means: nothing
//! is resolved, nothing is refused and the operation answers anyway. This module adds the
//! other half of that discipline — an ask that does not COME BACK is an ask that was not
//! answered either, so a handler's response can never wait on a peer indefinitely.
//!
//! Without it an operation has no answer to give at all while the ask is outstanding: the
//! record it already wrote is durable, the response it would serialize is decided, and the
//! caller still sees nothing — which is worse than the refusal or the success it was owed,
//! because a client cannot tell a slow answer from one that is never coming and every later
//! call on that resource queues behind it.
//!
//! What the bound is on is the ANSWER the caller is waiting for, not each ask taken alone.
//! One request can ask a peer several times before it answers — a placement is resolved and
//! then an endpoint is instantiated per subnet, a firewall's endpoints are read and then
//! deleted, a logging configuration asks each destination's owner — so a bound applied per
//! ask lets one request wait as many bounds as it makes asks, which is no bound on the
//! response at all. [`Budget`] is therefore created ONCE per request, by the handler, and
//! shared by every ask that request makes: when it is spent, each further ask counts as
//! unanswered straight away and the handler answers its own caller with what it already has.
//!
//! The budget is per REQUEST, so it bounds one response and not a client's whole session: a
//! client that polls a firewall while a peer is unresponsive pays this bound once per poll,
//! because each poll is a request of its own that answers on its own. That is the contract —
//! every call answers — and it is why the asks a single call makes are the thing held to one
//! bound here.

use std::future::Future;
use std::time::Duration;

/// How long ONE request of this service spends asking other services of this emulator before
/// what it has not been told counts as untold.
///
/// Every such ask is served IN PROCESS, over the callback seam
/// ([`smithy_server_runtime::OperationContext::callback`]): no socket is opened, no name is
/// resolved and no packet leaves the host, so an ask that is going to be answered is answered
/// in well under a millisecond, and a request that makes a handful of them is answered in well
/// under a millisecond too. This bound is orders of magnitude above that — it is a backstop
/// for asks that are not coming back, not a budget a healthy request can run out of — and far
/// below the patience of a client waiting on the operation that made them.
const PEER_ANSWER_BOUND: Duration = Duration::from_secs(5);

/// The remaining time ONE request of this service may spend waiting on other services of this
/// emulator, shared by every ask that request makes.
///
/// Created by the handler, at the top of the request, and passed down to whatever asks on its
/// behalf; the asks of two different requests never share one. Cheap to pass around: it is the
/// instant the request stops waiting, so it is `Copy` and holds no lock, no channel and no
/// task.
#[derive(Debug, Clone, Copy)]
pub struct Budget {
    /// When this request stops waiting on peers. Read, never moved: a request that has made
    /// one slow ask has that much less to spend on the next.
    deadline: ::tokio::time::Instant,
}

impl Budget {
    /// The budget of a request that has not asked anything yet: [`PEER_ANSWER_BOUND`] from now.
    pub fn new() -> Self {
        Self {
            deadline: ::tokio::time::Instant::now() + PEER_ANSWER_BOUND,
        }
    }

    /// Await `ask` on what is left of this budget, answering `None` when the budget is spent
    /// first.
    ///
    /// `what` is this service's own description of the ask, for the trace a spent budget
    /// leaves; it never carries a caller value. Every caller reads `None` as the answer it
    /// already reads a failed ask as, so a spent budget resolves nothing and refuses nothing.
    ///
    /// An ask that is already answered is taken even on a spent budget — the answer is there,
    /// and dropping it would throw away something the peer did tell this service.
    pub async fn answered<T>(&self, what: &str, ask: impl Future<Output = T>) -> Option<T> {
        match ::tokio::time::timeout_at(self.deadline, ask).await {
            Ok(answer) => Some(answer),
            Err(_) => {
                ::tracing::warn!(
                    what = %what,
                    bound_seconds = PEER_ANSWER_BOUND.as_secs(),
                    "the other services of this emulator did not answer this request within the \
                     bound, so the ask counts as unanswered"
                );
                None
            }
        }
    }

    /// Whether this request has nothing left to wait with, so a pass that asks a peer about
    /// one resource after another makes no more asks.
    ///
    /// Such a pass — the walk over a firewall's attachments, the endpoint asked for per subnet
    /// ([`super::firewall_endpoints`]) — reads this before each ask and stops at the first
    /// `true` instead of making the rest only to read `None` back from each. Stopping resolves
    /// nothing and refuses nothing, exactly as a spent budget does: what the pass did not reach
    /// is left as it was, and the next call that reports those same records picks it up.
    pub fn spent(&self) -> bool {
        ::tokio::time::Instant::now() >= self.deadline
    }
}

impl Default for Budget {
    fn default() -> Self {
        Self::new()
    }
}

/// Await `ask` on a budget of its OWN, for a request that makes exactly one ask of a peer.
///
/// The same bound a request that makes several asks shares ([`Budget`]): a request whose whole
/// conversation with the rest of this emulator is one ask has nothing to share it with.
pub async fn answered<T>(what: &str, ask: impl Future<Output = T>) -> Option<T> {
    Budget::new().answered(what, ask).await
}

#[cfg(test)]
mod tests;
