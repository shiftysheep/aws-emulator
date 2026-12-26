Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: e83cb63850a29741526b84562ba79aa204b5f374

# The name-uniqueness predicate is written twice per resource (create and update), while only its refusal sentence is shared

_Filed: 2026-12-25T18:15:30Z_
_Operation: UpdateDataIntegration | Class: maintainability_

> _Note: this issue was identified against the code base at commit `e83cb63850a29741526b84562ba79aa204b5f374`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate keeps exactly ONE sentence for each name-uniqueness breach in `state.rs` (`data_integration_name_already_exists` for a DataIntegration, `APPLICATION_NAME_ALREADY_IN_USE` for an Application) precisely so the create and the rename cannot word the breach differently. The PREDICATE that decides the breach, however, is not shared: each resource's rule is written out twice, once in the create handler and once in the update handler, in two different files.

For a DataIntegration the rule "a name names at most one DataIntegration in this account" exists as `create_data_integration.rs::duplicate_name` and, separately, as an inline `.any(...)` inside `update_data_integration.rs`. For an Application the rule "an application's identity is its (Namespace, Name) pair" exists as an inline `.any(...)` in `create_application.rs` and, separately, as another inline `.any(...)` in `update_application.rs`. The two copies of each rule differ only in the self-exclusion (`record.id != id`) the rename needs, so nothing but convention keeps them in step: a future change to what makes two names collide (case folding, trimming, scoping the namespace differently) has to be made in two places per resource, and a change made in only one leaves the create and the rename disagreeing about which pairs may coexist — exactly the drift `state.rs`'s own module doc says the shared helpers exist to prevent.

The fix is to move each predicate next to the sentence it already shares in `state.rs` (e.g. a `data_integration_name_taken(name, except_id)` and an `application_pair_taken(namespace, name, except_id)`), and have all four call sites use it. No response changes: each call site keeps the error variant and message it already answers with (`DuplicateResourceException` for the DataIntegration create, `InvalidRequestException` for the other three), and every existing test keeps passing unchanged.

## Evidence

The crate states the rule it is breaking here. `src/state.rs:5-12` (the module doc):

    //! Besides the state struct itself this module holds the few helpers the
    //! application, event-integration and data-integration handlers share — ARN
    //! construction, identifier resolution ... the not-found
    //! wording, the record-to-modelled-shape conversions and the list page size and cursor
    //! codec —
    //! so the operation files agree on one implementation of each instead of carrying a
    //! copy apiece that can drift apart.

and `src/state.rs:297-307`, which shares the SENTENCE for this very invariant but not the test for it:

    /// The same, for the name a DataIntegration is identified by within the account: one
    /// sentence for the breach, shared by the create that would take the name twice and the
    /// update that would rename a data integration onto a name another one holds.
    ...
    pub fn data_integration_name_already_exists(name: &str) -> String {
        format!("A data integration named {name} already exists.")
    }

Copy 1 of the DataIntegration predicate — `src/ops/create_data_integration.rs:510-517`:

    fn duplicate_name(
        state: &crate::state::ComAmazonawsAppintegrationsAmazonappintegrationserviceState,
        name: &str,
    ) -> Option<CreateDataIntegrationError> {
        state
            .data_integrations
            .values()
            .any(|record| record.name == name)

Copy 2 — `src/ops/update_data_integration.rs:169-174`:

        if let Some(name) = input.name.as_deref() {
            if state
                .data_integrations
                .values()
                .any(|record| record.name == name && record.id != id)
            {

Copy 1 of the Application pair predicate — `src/ops/create_application.rs:286-290`:

        if state
            .applications
            .values()
            .any(|record| record.namespace == input.namespace && record.name == input.name)
        {

Copy 2 — `src/ops/update_application.rs:244-246`:

            if state.applications.values().any(|record| {
                record.id != id && record.namespace == namespace && record.name == name
            }) {

Test coverage that pins the behaviour the refactor must preserve — `tests/all/name_already_in_use.rs:3-9`:

    //! One breach of a name-uniqueness invariant, one answer — whichever operation breaks it.
    //!
    //! RULE: an application is identified by its (`Namespace`, `Name`) pair and a data
    //! integration by its `Name`, so the create that would take an identity a resource
    //! already holds and the update that would RENAME a resource onto one answer the same
    //! refusal: ...

with the three cases exercising all four call sites: `a_taken_application_pair_is_refused_identically_by_the_create_and_by_a_rename` (`tests/all/name_already_in_use.rs:135`), `the_application_name_in_use_refusal_carries_nothing_from_the_request` (`:191`) and `a_data_integration_rename_onto_a_taken_name_answers_the_create_s_sentence` (`:238`).

## Steps to Reproduce

1. Open `src/state.rs` and read lines 5-12 and 297-307: the module is declared to be where a rule the handlers share lives, and the name-in-use SENTENCE is shared there.
2. Open `src/ops/create_data_integration.rs:510-517` and `src/ops/update_data_integration.rs:169-174`: the same "this name is already taken by another DataIntegration" test is written out twice, in two files, with only the `record.id != id` self-exclusion differing.
3. Open `src/ops/create_application.rs:286-290` and `src/ops/update_application.rs:244-246`: the same "(Namespace, Name) is already taken" test is likewise written out twice.
4. Change what makes two names collide in one copy only (for example compare with `eq_ignore_ascii_case`) and run `cargo test -p service-com-amazonaws-appintegrations-amazonappintegrationservice name_already_in_use`: the create and the rename now disagree about which names may coexist, although the crate answers both breaches with one shared sentence.
5. Verify the fix is behaviour-preserving: move each predicate into `state.rs` beside its sentence, call it from all four sites keeping each site's existing error variant and message, and re-run the suite — every assertion in `tests/all/name_already_in_use.rs` must still pass with identical status, `x-amzn-errortype` and body.
