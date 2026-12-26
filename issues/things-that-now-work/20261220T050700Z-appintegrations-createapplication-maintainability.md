Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: ae3b43b5d3dbad18f85d821128de01f64b5284bf

# The bounded "remember a ClientToken" rule is written out four times in state.rs, once per idempotency index

_Filed: 2026-12-20T05:07:00Z_
_Operation: CreateApplication | Class: maintainability_

> _Note: this issue was identified against the code base at commit `ae3b43b5d3dbad18f85d821128de01f64b5284bf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state.rs` holds four idempotency indexes (applications, event integrations, data integrations, data-integration associations) and four methods that write them. All four implement the SAME two-step rule — if the index is at its ceiling, drop the entries whose minted resource is no longer stored; then insert only if there is now room — as four hand-copied bodies that differ only in the two field names and the ceiling constant. Each method's own doc says so ("Bounded exactly as [`Self::remember_client_token`] is, and for the same reason"), which is the statement that the four are meant to be one rule.

Because the rule lives in four places, a change to it (a different eviction policy, an LRU, dropping the second length check) has to be made four times and can silently apply to only some of the indexes. The crate's own unit test already shows the drift surface: its doc says "Both indexes, because both keys are caller-supplied" and it exercises only `remember_client_token` and `remember_event_client_token`, leaving the application and association copies unexercised although they are the same rule.

The fix is one private helper that takes the index, the store to validate entries against and the ceiling, with the four methods delegating to it. No response and no existing test changes: the observable behaviour of each index is identical.

## Evidence

The four copies in `src/state.rs`, identical in shape:

`src/state.rs:1072-1084`

    pub fn remember_application_client_token(&mut self, token: String, id: String) {
        if self.application_idempotency.len() >= MAX_REMEMBERED_APPLICATION_CLIENT_TOKENS {
            let Self { applications, application_idempotency, .. } = self;
            application_idempotency.retain(|_, minted| applications.contains_key(minted));
        }
        if self.application_idempotency.len() < MAX_REMEMBERED_APPLICATION_CLIENT_TOKENS {
            self.application_idempotency.insert(token, id);
        }
    }

`src/state.rs:1216-1234`

    pub fn remember_association_client_token(&mut self, token: String, id: String) {
        if self.data_integration_association_idempotency.len()
            >= MAX_REMEMBERED_ASSOCIATION_CLIENT_TOKENS
        { ... data_integration_association_idempotency
                .retain(|_, minted| data_integration_associations.contains_key(minted)); }
        if self.data_integration_association_idempotency.len()
            < MAX_REMEMBERED_ASSOCIATION_CLIENT_TOKENS
        { self.data_integration_association_idempotency.insert(token, id); }
    }

`src/state.rs:1244-1257`

    pub fn remember_client_token(&mut self, token: String, id: String) {
        if self.data_integration_idempotency.len() >= MAX_REMEMBERED_CLIENT_TOKENS {
            let Self { data_integrations, data_integration_idempotency, .. } = self;
            data_integration_idempotency
                .retain(|_, minted| data_integrations.contains_key(minted));
        }
        if self.data_integration_idempotency.len() < MAX_REMEMBERED_CLIENT_TOKENS {
            self.data_integration_idempotency.insert(token, id);
        }
    }

`src/state.rs:1268-1280`

    pub fn remember_event_client_token(&mut self, token: String, name: String) {
        if self.idempotency.len() >= MAX_REMEMBERED_EVENT_CLIENT_TOKENS {
            let Self { event_integrations, idempotency, .. } = self;
            idempotency.retain(|_, minted| event_integrations.contains_key(minted));
        }
        if self.idempotency.len() < MAX_REMEMBERED_EVENT_CLIENT_TOKENS {
            self.idempotency.insert(token, name);
        }
    }

The docs that declare them one rule — `src/state.rs:1069-1071` and `src/state.rs:1213-1215`, both verbatim:

    /// Bounded exactly as [`Self::remember_client_token`] is, and for the same reason:
    /// the key is caller-supplied, so the index it is written into cannot be allowed to
    /// grow one request at a time.

and `src/state.rs:1262-1267` for the event index.

Existing tests that must stay green and unchanged — `src/state.rs:1517-1547` `an_idempotency_index_never_grows_past_its_ceiling`, whose doc already says "Both indexes, because both keys are caller-supplied" while four indexes exist, and `src/state.rs:1549-1575` `a_token_the_index_has_room_for_is_remembered`. The wire-level idempotency behaviour each copy backs is pinned by `tests/all/data_integrations.rs:595-610`, `tests/all/applications.rs:571-582`, `tests/all/event_integrations.rs:444-454` and `tests/all/data_integration_associations.rs:835-859`.

The callers, one per copy: `src/ops/create_application.rs:338`, `src/ops/create_data_integration_association.rs:314`, `src/ops/create_data_integration.rs:405`, `src/ops/create_event_integration.rs:241`.

## Steps to Reproduce

1. Open src/state.rs and read lines 1072-1084, 1216-1234, 1244-1257 and 1268-1280 side by side: the same if-at-ceiling-retain-then-insert-if-room body appears four times, differing only in the index field, the store field and the ceiling constant.
2. Read the docs at src/state.rs:1069-1071, 1213-1215 and 1262-1267, which each state the rule is "Bounded exactly as [`Self::remember_client_token`] is, and for the same reason" — i.e. one rule, four implementations.
3. Read the unit test doc at src/state.rs:1517-1521 ("Both indexes, because both keys are caller-supplied") and the body at :1529-1533, which exercises only two of the four copies, so a change to the other two is unguarded.
4. Confirm the extraction is behaviour-preserving: cargo test -p service-com-amazonaws-appintegrations-amazonappintegrationservice must pass unchanged after the four methods delegate to one helper.
