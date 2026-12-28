// SPDX-License-Identifier: CC0-1.0

//! WHY a request this service could not serve from its own state failed, and the sentence
//! the modelled server fault reports it with.
//!
//! # The rule this module implements
//!
//! `InternalServerException$message` is "A description of the error"
//! (`smithy_query(query="shape",shape="InternalServerException")`), so the sentence a 500
//! carries describes the fault that actually stopped the request: the caller reads which
//! part of the emulator failed, and one fault is never reported as another. Each cause
//! this service raises that fault for therefore has its OWN sentence, stated once here and
//! read by every operation that can hit it, so no operation can word a cause it did not
//! hit.
//!
//! Nothing here reads the clock, the request or the store: a fault is described by its
//! cause alone.

use crate::ops::types::InternalServerException;

/// What stopped this emulator serving a request from its own state.
///
/// Neither cause is something the caller can fix, and neither leaves the operation that
/// hit it free to invent the value it could not obtain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerFault {
    /// This service's store is not mounted in the shared engine, so the request reached no
    /// state at all ([`crate::state::service_state`] answered nothing).
    StoreUnavailable,
    /// The store was reached, and the emulator's credential store minted no secret for the
    /// key the operation has to hand back
    /// ([`crate::state::mint_grafana_bearer_token`] answered nothing).
    KeyNotMinted,
}

impl ServerFault {
    /// Every cause this service raises the modelled server fault for, so a reader that must
    /// cover the whole set names each of them once.
    pub const ALL: [Self; 2] = [Self::StoreUnavailable, Self::KeyNotMinted];

    /// The sentence this cause is reported with: what failed, and nothing about any other
    /// cause.
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Self::StoreUnavailable => "the grafana workspace store is unavailable",
            Self::KeyNotMinted => "the grafana credential store minted no key",
        }
    }

    /// The modelled `InternalServerException` (HTTP 500) for this cause.
    ///
    /// `retryAfterSeconds` is "How long to wait before you retry this operation", a span
    /// this emulator has no fault of its own to name: neither cause clears itself after any
    /// particular time, so the member is absent rather than carrying a wait nothing owes.
    #[must_use]
    pub fn payload(self) -> InternalServerException {
        InternalServerException {
            message: self.message().to_string(),
            retry_after_seconds: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a server fault is reported with a description of the cause that actually
    /// stopped the request, so no two causes are answered with the same sentence and no
    /// cause's sentence is another's.
    ///
    /// Every cause the service declares is covered, each paired with every other, so a
    /// cause added later that borrows a sentence already in use fails here.
    #[test]
    fn each_cause_is_described_by_a_sentence_of_its_own() {
        for cause in ServerFault::ALL {
            let payload = cause.payload();
            assert!(
                !payload.message.is_empty(),
                "case {cause:?}: a fault must describe itself, got an empty message"
            );
            assert_eq!(
                payload.message,
                cause.message(),
                "case {cause:?}: the payload must carry this cause's own sentence, got {:?}",
                payload.message
            );
            assert!(
                payload.retry_after_seconds.is_none(),
                "case {cause:?}: no wait is owed for this fault, got {:?}",
                payload.retry_after_seconds
            );

            for other in ServerFault::ALL {
                if other == cause {
                    continue;
                }
                assert_ne!(
                    cause.message(),
                    other.message(),
                    "case {cause:?} against {other:?}: two causes must not be reported with \
                     one sentence, both got {:?}",
                    cause.message()
                );
            }
        }
    }

    /// RULE: the store fault is raised where the store could not be reached, so its
    /// sentence is about the STORE, while the minting fault is about the credential the
    /// operation could not obtain — a caller branching on either reads the component that
    /// failed.
    #[test]
    fn a_fault_names_the_component_that_failed() {
        let rows: [(&str, ServerFault, &str, &str); 2] = [
            (
                "the store was not mounted",
                ServerFault::StoreUnavailable,
                "workspace store",
                "minted",
            ),
            (
                "no key was minted",
                ServerFault::KeyNotMinted,
                "credential store minted no key",
                "unavailable",
            ),
        ];
        for (case, cause, names, never_says) in rows {
            let message = cause.message();
            assert!(
                message.contains(names),
                "case {case:?}: the sentence must name what failed ({names:?}), got {message:?}"
            );
            assert!(
                !message.contains(never_says),
                "case {case:?}: the sentence must not report another cause ({never_says:?}), \
                 got {message:?}"
            );
        }
    }
}
