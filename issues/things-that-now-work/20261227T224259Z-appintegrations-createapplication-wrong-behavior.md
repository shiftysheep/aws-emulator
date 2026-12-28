Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: 96d4c1beb3d729f2acdc29f3d68a98529bc5e1d0

# The ceiling test's census says "Both indexes" while this crate has four caller-supplied ClientToken indexes, and it exercises only two

_Filed: 2026-12-27T22:42:59Z_
_Operation: CreateApplication | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `96d4c1beb3d729f2acdc29f3d68a98529bc5e1d0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state.rs` holds the crate's statement of the rule that a `ClientToken` index can never be grown one request at a time. Two unit tests in the same `mod tests` state that rule, and they disagree about how many indexes it covers.

`every_index_evicts_the_entries_whose_resource_is_gone_at_its_ceiling` names the scope correctly — "The rows are the four indexes, each with its own ceiling and its own store" — and its table drives all four `remember_*` writers (`remember_application_client_token`, `remember_event_client_token`, `remember_client_token`, `remember_association_client_token`), asserting `index(&state).len() <= ceiling` for every one of them.

`an_idempotency_index_never_grows_past_its_ceiling`, directly below it, states the same rule and closes with "Both indexes, because both keys are caller-supplied." That census is wrong twice over: this crate has FOUR indexes whose key is the caller's `ClientToken` (four `MAX_REMEMBERED_*` constants, four `remember_*` methods, four `*_idempotency` maps), and the test body touches only two of them — `remember_client_token` and `remember_event_client_token`. The application index that `CreateApplication` writes (`remember_application_client_token`) and the association index that `CreateDataIntegrationAssociation` writes (`remember_association_client_token`) are neither named nor driven.

A reader who trusts the comment believes "both" is the whole set of caller-keyed indexes, when the crate's own sibling test and its own constants say there are four. The defect is the stale census in a test that claims to state the rule for every index whose key a caller supplies.

## Evidence

The stale census, services/service-com-amazonaws-appintegrations-amazonappintegrationservice/src/state.rs:2023-2027:
    /// RULE: remembering a token is bounded. Every entry a caller can add is for a
    /// resource it created; once the index is full of entries whose resource is gone,
    /// those are dropped, and a token is never remembered past the ceiling — so a
    /// create/delete loop carrying a fresh token each time cannot grow the index
    /// without end. Both indexes, because both keys are caller-supplied.

Its body (state.rs:2035-2051) calls exactly two writers and asserts exactly two lengths:
    state.remember_client_token(format!("data-token-{cycle}"), format!("id-{cycle}"));
    state.remember_event_client_token(... );
    ... state.data_integration_idempotency.len() <= MAX_REMEMBERED_CLIENT_TOKENS ...
    ... state.idempotency.len() <= MAX_REMEMBERED_EVENT_CLIENT_TOKENS ...

The sibling test in the SAME module says four, state.rs:1950-1953:
    /// own store: the eviction branch of the shared body, which a wire test cannot reach
    /// ... "The rows are the four indexes, each with its own ceiling and its"
and its table is declared as `let rows: [(&str, usize, Remember, Index); 4]` (state.rs:1962) with rows "the application index", "the event integration index", "the data integration index", "the association index" (state.rs:1963-1986), each asserting `index(&state).len() <= ceiling` (state.rs:1996-2001).

The four constants that prove there are four, state.rs:93, 99, 104, 110-111:
    pub const MAX_REMEMBERED_CLIENT_TOKENS: usize = MAX_STORED_DATA_INTEGRATIONS;
    pub const MAX_REMEMBERED_EVENT_CLIENT_TOKENS: usize = MAX_STORED_EVENT_INTEGRATIONS;
    pub const MAX_REMEMBERED_APPLICATION_CLIENT_TOKENS: usize = MAX_STORED_APPLICATIONS;
    pub const MAX_REMEMBERED_ASSOCIATION_CLIENT_TOKENS: usize = MAX_STORED_DATA_INTEGRATION_ASSOCIATIONS;

The writer `CreateApplication` calls and this test never drives, src/ops/create_application.rs:360-362:
    if let Some(token) = input.client_token {
        state.remember_application_client_token(token, id.clone());
    }

And the wire suite's own census, tests/all/client_token_index.rs:8-10: "a retry carrying that token answers with the resource the first call made, for every one of the four indexes (application, event integration, data integration, data integration association)".

## Steps to Reproduce

1. Open services/service-com-amazonaws-appintegrations-amazonappintegrationservice/src/state.rs and read the doc comment at lines 2023-2027: it closes with "Both indexes, because both keys are caller-supplied."
2. Read the body of that test (lines 2029-2053): it calls only `remember_client_token` and `remember_event_client_token` and asserts only `data_integration_idempotency.len()` and `idempotency.len()`.
3. Read the sibling test's doc immediately above (lines 1947-1953): "The rows are the four indexes, each with its own ceiling and its own store", and its 4-row table at lines 1962-1986.
4. Grep state.rs for `MAX_REMEMBERED_` — four constants (lines 93, 99, 104, 110) — and for `pub fn remember_` — four writers (lines 1387, 1559, 1582, 1607), each keyed by the caller's ClientToken.
5. Grep tests/all/client_token_index.rs:8-10, which also says "every one of the four indexes".
