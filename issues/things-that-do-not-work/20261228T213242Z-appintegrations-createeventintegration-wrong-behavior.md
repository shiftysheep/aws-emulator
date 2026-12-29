Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: 9ec6d3bae923edf4babff1ca5204bbd580e6deea

# The shared ClientToken-index bound justifies its "token not remembered" fallback with a replay outcome every create of this crate refuses

_Filed: 2026-12-28T21:32:42Z_
_Operation: CreateEventIntegration | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `9ec6d3bae923edf4babff1ca5204bbd580e6deea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`remember_minted_resource` is the ONE bound every `ClientToken` index of this crate is written through, and its doc states both what the bound does at the ceiling and WHY that is safe: "if that frees no room the token is simply not remembered rather than the create refused, since a forgotten token makes a replay create a fresh resource, which the store's own ceiling already bounds" (state.rs:128-132). The per-index docs repeat the same justification (state.rs:95-102 for the data-integration index, state.rs:1587-1591 for `remember_client_token`, state.rs:1610-1616 for `remember_event_client_token`).

Two things in this same crate contradict that justification.

1. A forgotten token does NOT make a replay create a fresh resource. A create whose token is not in the index falls straight through the replay branch into that create's uniqueness guard, which refuses it: `CreateEventIntegration` answers `DuplicateResourceException` for a name already held (create_event_integration.rs:201-216); `CreateApplication` answers `InvalidRequestException` for a (`Namespace`, `Name`) pair already held (create_application.rs:290-297); `CreateDataIntegration` answers `DuplicateResourceException` through `duplicate_name` (create_data_integration.rs:541-551); `CreateDataIntegrationAssociation` answers `InvalidRequestException` for an integration that "has been previously associated" (create_data_integration_association.rs:280-293). So a replay whose token was dropped is refused, never answered with a second resource — the opposite of the outcome the bound's doc leans on.

2. The fallback the sentence justifies cannot be reached. Each index ceiling is defined to be the matching store ceiling (`MAX_REMEMBERED_EVENT_CLIENT_TOKENS = MAX_STORED_EVENT_INTEGRATIONS`, state.rs:109 and :62), and the create checks the store ceiling BEFORE it writes (create_event_integration.rs:218-233 via `has_room_for_another_event_integration`, state.rs:1456-1458). A create that reaches `remember_event_client_token` therefore leaves at most `ceiling - 1` live entries behind, so a full index always holds at least one entry whose resource is gone, the retain at state.rs:144-146 frees it, and the insert at state.rs:147-149 always runs.

The defect is the stated rule, not the stored data: a reader (or a later editor relying on "a forgotten token is harmless") is told an idempotency guarantee degrades gracefully when in fact the crate's creates turn a dropped token into a 409/400 refusal. Correcting the rationale (or making the branch honest about the duplicate refusal it would produce) changes no response and no existing assertion — `tests/all/client_token_index.rs` and the `src/state.rs` unit tests at :2008-2137 pin the bound's behaviour, not this sentence.

## Evidence

The shared bound's justification (services/service-com-amazonaws-appintegrations-amazonappintegrationservice/src/state.rs:126-132):
```
/// The ONE implementation of the bound every `ClientToken` index of this service is
/// written through, so the indexes cannot drift apart: each key is caller-supplied, so
/// no index may grow one request at a time. It refuses nothing — at the ceiling the
/// entries whose minted resource is no longer stored are dropped first (they can only
/// resolve to nothing), and if that frees no room the token is simply not remembered
/// rather than the create refused, since a forgotten token makes a replay create a fresh
/// resource, which the store's own ceiling already bounds.
```

The same claim on the event-integration index (src/state.rs:1610-1616):
```
    /// Bounded exactly as [`Self::remember_client_token`] is, and for the same reason:
    /// the key is caller-supplied (`ClientToken`, `len 1..2048` — the length the
    /// boundary already enforces), so the index it is written into cannot be allowed to
    /// grow one request at a time. Entries whose integration is no longer stored are
    /// dropped first, and past [`MAX_REMEMBERED_EVENT_CLIENT_TOKENS`] the token is
    /// simply not remembered rather than the create refused — all of it the one bound
    /// [`remember_minted_resource`] holds.
```

What the handler actually does with a replay whose token is not in the index (src/ops/create_event_integration.rs:201-216) — the replay branch above it (:178-199) only answers when `state.idempotency` resolves the token, so a forgotten token reaches this refusal instead of creating anything:
```
        // An event integration's identity is its name, so a create whose name is taken
        // is refused as a duplicate resource (HTTP 409) and persists nothing. The
        // sentence is AppIntegrations' own: fixed text naming the resource TYPE, with
        // the request's `Name` as its only variable part.
        if state.event_integrations.contains_key(&input.name) {
            return Err(CreateEventIntegrationErrorModeled::DuplicateResourceException(
                DuplicateResourceException {
                    message: Some(format!(
                        "An {resource} already exists with name: {name}.",
```

Why the justified branch is unreachable — the index ceiling IS the store ceiling (src/state.rs:105-109 and :62):
```
/// The most `ClientToken` -> event integration entries this emulator remembers at
/// once, the [`MAX_REMEMBERED_CLIENT_TOKENS`] of the event-integration index and
/// enforced the same way, by
/// [`...::remember_event_client_token`].
pub const MAX_REMEMBERED_EVENT_CLIENT_TOKENS: usize = MAX_STORED_EVENT_INTEGRATIONS;
```
```
pub const MAX_STORED_EVENT_INTEGRATIONS: usize = 1_000;
```
and the store ceiling is checked before the token is remembered (src/ops/create_event_integration.rs:218-233, then :255-258):
```
        // Checked BEFORE the write, so this in-memory store cannot be grown without end
        // one request at a time; a caller's `DeleteEventIntegration` frees a slot again.
        if !state.has_room_for_another_event_integration() {
```
```
        if let Some(token) = input.client_token {
            state.remember_event_client_token(token, input.name.clone());
        }
```
The bound's body (src/state.rs:144-149):
```
    if index.len() >= ceiling {
        index.retain(|_, remembered| is_stored(remembered));
    }
    if index.len() < ceiling {
        index.insert(token, minted);
    }
```

The sibling creates that refuse the same replay: src/ops/create_application.rs:290-297 (`application_pair_taken` -> `InvalidRequestException`), src/ops/create_data_integration.rs:541-551 (`duplicate_name` -> `DuplicateResourceException`), src/ops/create_data_integration_association.rs:280-293 ("has been previously associated" -> `InvalidRequestException`).

Test coverage of the bound that this correction leaves untouched: tests/all/client_token_index.rs (`a_retry_under_a_remembered_token_answers_with_the_resource_it_minted`, line 84) and the unit tests in src/state.rs:2008 `every_index_evicts_the_entries_whose_resource_is_gone_at_its_ceiling`, :2079 `an_idempotency_index_never_grows_past_its_ceiling`, :2115 `a_token_the_index_has_room_for_is_remembered` — all assert index sizes and lookups, none asserts the "fresh resource" outcome the doc claims.

## Steps to Reproduce

1. Read services/service-com-amazonaws-appintegrations-amazonappintegrationservice/src/state.rs:126-132: the one bound every ClientToken index is written through justifies not remembering a token with "a forgotten token makes a replay create a fresh resource".
2. Read src/ops/create_event_integration.rs:178-199: the replay branch answers only when the token resolves in `state.idempotency`; a token that was never remembered falls through.
3. Read src/ops/create_event_integration.rs:201-216: the next guard refuses the fall-through with `DuplicateResourceException` because the name is already held — so a forgotten token yields a 409 refusal, not a fresh resource. The same holds for the other three creates (create_application.rs:290-297, create_data_integration.rs:541-551, create_data_integration_association.rs:280-293).
4. Read src/state.rs:109 and :62: the index ceiling is defined as the store ceiling (1000 each).
5. Read src/ops/create_event_integration.rs:218-233 and :255-258: the store ceiling is checked before `remember_event_client_token` runs, so at most 999 live entries can exist when the index is written; a full 1000-entry index therefore always contains a dead entry that the retain at state.rs:144-146 drops, and the insert at :147-149 always runs — the branch the doc justifies cannot be reached.
