Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: d7014b4e8d068dabf5c01a6baa06b7a92712ba40

# The ClientToken replay-scope rule is written out four times, once per create handler

_Filed: 2026-12-25T22:27:56Z_
_Operation: CreateEventIntegration | Class: maintainability_

> _Note: this issue was identified against the code base at commit `d7014b4e8d068dabf5c01a6baa06b7a92712ba40`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate centralises both neighbours of the idempotency story but not the replay itself.

The WRITE half ­— remember that a token minted a resource, under a ceiling — goes through exactly one body, `crate::state::remember_minted_resource`, whose doc says so in as many words. The refusal SENTENCE goes through exactly one template, `crate::state::client_token_minted_other_resource`, whose doc says "One template, so all of them word it alike."

The READ half between them — "look the token up in this resource type's index, resolve it to the stored record, and if that record is NOT the resource this request addresses, refuse it instead of answering with it; otherwise answer with it" — is written out four separate times, once in each `Create*` handler, each with its own index field, its own store field and its own identity comparison. The four copies are the only place that rule exists, so one of them can be changed (or a fifth create added that forgets the scope check entirely) without the others following: the exact drift the already-fixed companion issues for this same crate removed for the index bound (`remember_minted_resource`) and for the name-uniqueness predicate (`application_pair_taken` / `data_integration_name_taken`).

The four bodies differ only in three things a parameter can carry: the index map, the store map, and the predicate that says whether a stored record is the one this request addresses ((Namespace, Name) for an application, Name for an event integration, Name for a data integration, parent integration id for an association). Nothing in any response changes if they share one body, and the whole rule is already pinned end to end by `tests/all/client_token_scope.rs`, so the refactor is checkable.

## Evidence

Copy 1 — `src/ops/create_application.rs:251-257`:

        if let Some(token) = input.client_token.as_deref() {
            if let Some(existing) = state
                .application_idempotency
                .get(token)
                .and_then(|id| state.applications.get(id))
            {
                if existing.namespace != input.namespace || existing.name != input.name {

Copy 2 — `src/ops/create_event_integration.rs:178-184`:

        if let Some(token) = input.client_token.as_deref() {
            if let Some(existing) = state
                .idempotency
                .get(token)
                .and_then(|name| state.event_integrations.get(name))
            {
                if existing.name != input.name {

Copy 3 — `src/ops/create_data_integration.rs:489-493` (inside `fn idempotent_replay`):

    let record = state
        .data_integration_idempotency
        .get(input.client_token.as_deref()?)
        .and_then(|id| state.data_integrations.get(id))?;
    if record.name != input.name {

Copy 4 — `src/ops/create_data_integration_association.rs:245-251`:

        if let Some(minted) = input
            .client_token
            .as_deref()
            .and_then(|token| state.data_integration_association_idempotency.get(token))
            .and_then(|id| state.data_integration_associations.get(id))
        {
            if minted.data_integration_id != integration_id {

The same crate's statement that the OTHER half of this rule is deliberately single-bodied — `src/state.rs:116-122`:

    /// The ONE implementation of the bound every `ClientToken` index of this service is
    /// written through, so the indexes cannot drift apart: each key is caller-supplied, so
    /// no index may grow one request at a time. It refuses nothing — at the ceiling the
    /// entries whose minted resource is no longer stored are dropped first (they can only
    /// resolve to nothing), and if that frees no room the token is simply not remembered

and that the refusal text is single-bodied too — `src/state.rs:266-270`:

    /// with a resource the caller did not name. One template, so all of them word it alike.
    pub fn client_token_minted_other_resource(
        resource_type: &str,
        addressed_by: &[(&str, &str)],
    ) -> String {

Test coverage that makes the refactor verifiable (responses must not change) — `tests/all/client_token_scope.rs:3-19`:

    //! The scope of an `@idempotencyToken` replay across every `Create*` of this service.
    //!
    //! A `ClientToken` makes a create repeatable, so a second call carrying the token of a
    //! resource this service already minted is answered with that resource. That holds only
    //! for a RETRY — a call addressing the SAME resource. A token replayed against another
    //! resource asks for one the earlier call never created, so it is refused rather than
    //! answered with a resource the caller did not name, and nothing is created for it.

plus `tests/all/client_token_index.rs` and the in-crate unit tests at `src/state.rs:1846-1854` for the index bound.

## Steps to Reproduce

1. Open src/ops/create_application.rs:251-276, src/ops/create_event_integration.rs:178-198, src/ops/create_data_integration.rs:485-505 and src/ops/create_data_integration_association.rs:245-268 side by side: each one looks the token up in its own idempotency index, resolves it through its own store, compares the stored record's identity with the one the request addresses, refuses via crate::state::client_token_minted_other_resource on a mismatch and returns the stored resource otherwise.
2. Compare with src/state.rs:113-140, where the matching WRITE rule for all four indexes is one body (remember_minted_resource) precisely so the indexes 'cannot drift apart', and with src/state.rs:267 where the refusal sentence is one template.
3. Change the scope comparison in exactly one of the four handlers (for example drop the `existing.namespace != input.namespace` half in create_application.rs:257): the other three keep the old rule and `cargo test -p service-com-amazonaws-appintegrations-amazonappintegrationservice` fails only for the row of tests/all/client_token_scope.rs that covers that one create — nothing forces the four to agree.
4. Fix: give the four handlers one shared body (index + store + an identity predicate as parameters), leaving every response byte and every existing test unchanged.
