// SPDX-License-Identifier: CC0-1.0

//! WHICH REQUEST each `clientToken` this service served was first served FOR.
//!
//! Every mutating operation of this service binds `clientToken` to `ClientToken`, the
//! member the model marks `@idempotencyToken` and documents as "A unique, case-sensitive
//! identifier to ensure that the API request completes no more than one time. … If this
//! token matches a previous request, the service ignores the request, but doesn't return an
//! error."
//!
//! A token therefore binds to the REQUEST it was first served for, and two questions follow
//! from that binding. Whether a repeat performs its mutation a second time is answered by
//! each plane's own record of what the token produced (the `replayed_*` readings beside
//! these ones): the repeat is answered from what the first call left behind. The question
//! THIS record answers is the other one — whether the repeat is the same request at all. A
//! token presented with DIFFERENT parameters asks for a mutation the service never
//! performed under it, and "the service ignores the request" would silently apply one
//! request under another's token, so it is refused instead.
//!
//! What is remembered is a DIGEST of the request, never the request: the operation, the
//! resource its route addressed, the query it carried and the body it carried, mixed by the
//! tree's one stable digest (`service_common::document_fingerprint`), with the token itself
//! left out of the mixing — the token is the key, not part of what it keyed. Two calls
//! digest alike exactly when they are the same call, whatever order a body's members
//! arrived in.
//!
//! Bounded exactly as every other idempotency record of this service is
//! ([`super::MAX_REMEMBERED_CLIENT_TOKENS`], oldest evicted first). An evicted record is
//! indistinguishable from one whose idempotency window has passed: the next request
//! carrying that token is served as a fresh one.

use std::collections::{BTreeMap, VecDeque};

use super::{remember_token, token_key};

/// The request digest each operation's served `clientToken`s were first presented with,
/// keyed by `<operation>/<clientToken>`.
#[derive(Debug, Default)]
pub struct RememberedRequests {
    /// `<operation>/<clientToken>` -> the digest of the request that token first served.
    served: BTreeMap<String, String>,
    /// The keys of [`Self::served`] in the order they were first recorded, so the oldest
    /// record is the one evicted at the ceiling.
    order: VecDeque<String>,
}

impl RememberedRequests {
    /// Whether a request to `operation` carrying `client_token` repeats one this service
    /// already served under that token with a DIFFERENT digest.
    ///
    /// `false` for a request carrying no token (there is nothing for it to repeat), for a
    /// token no served call used, and for a repeat of the very same request — which is the
    /// replay each plane answers from what the first call produced.
    pub fn differs(&self, operation: &str, client_token: Option<&str>, digest: &str) -> bool {
        let Some(token) = client_token else {
            return false;
        };
        self.served
            .get(&token_key(operation, token))
            .is_some_and(|served| served != digest)
    }

    /// Record the request this accepted call's `client_token` was served for. The FIRST
    /// request a token served is the one kept, so every later repeat is judged against it;
    /// a call carrying no token records nothing.
    pub fn remember(&mut self, operation: &str, client_token: Option<&str>, digest: &str) {
        let Some(token) = client_token else {
            return;
        };
        let key = token_key(operation, token);
        if self.served.contains_key(&key) {
            return;
        }
        remember_token(&mut self.served, &mut self.order, key, digest.to_string());
    }
}
