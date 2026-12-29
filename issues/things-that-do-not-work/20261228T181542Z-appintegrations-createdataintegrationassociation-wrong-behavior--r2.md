Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: b64eb857f3add94da77a24e37b520b8d69cc9946

# The ClientToken-scope suite's census says "every Create* of this service" while only three of the four creates have a row

_Filed: 2026-12-28T18:15:42Z_
_Operation: CreateDataIntegrationAssociation | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b64eb857f3add94da77a24e37b520b8d69cc9946`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/client_token_scope.rs` is this crate's written statement of the replay-scope rule — a `ClientToken` replayed against a DIFFERENT resource than the one it minted is refused rather than answered with the earlier resource — and its header states the scope as "across every `Create*` of this service".

This service binds four creates, and all four implement that rule in their handlers: `CreateApplication` (src/ops/create_application.rs:251-276), `CreateEventIntegration` (src/ops/create_event_integration.rs:178-199), `CreateDataIntegration` (src/ops/create_data_integration.rs:509-528) and `CreateDataIntegrationAssociation` (src/ops/create_data_integration_association.rs:238-273). The suite's tables cover three: a data integration (line 98), an event integration (line 162) and an application (line 224); the fourth test (line 324) drives `/dataIntegrations` again. `CreateDataIntegrationAssociation` has no row — the file never addresses an `/associations` path — and the file's own second census even enumerates only three operations for the token bounds it runs its rows under.

So the suite that states the rule as spanning every create spans three of four; the fourth create's replay scope is in fact pinned by the SIBLING suite `client_token_scope_message.rs`, whose own header makes the same "every `Create*`" claim and does carry the association rows. Correcting the census (or adding the missing row) changes no response and no existing assertion.

## Evidence

The census the suite states (services/service-com-amazonaws-appintegrations-amazonappintegrationservice/tests/all/client_token_scope.rs:3-9):
```
//! The scope of an `@idempotencyToken` replay across every `Create*` of this service.
//!
//! A `ClientToken` makes a create repeatable, so a second call carrying the token of a
//! resource this service already minted is answered with that resource. That holds only
//! for a RETRY — a call addressing the SAME resource. A token replayed against another
//! resource asks for one the earlier call never created, so it is refused rather than
//! answered with a resource the caller did not name, and nothing is created for it.
```

The same file naming only three creates where it cites the model (tests/all/client_token_scope.rs:25-27):
```
/// The token forms every table below runs its rows under, including both published
/// bounds of `ClientToken` (`len 1..2048`, model: `smithy_query(query="operation",
/// operation="CreateDataIntegration,CreateEventIntegration,CreateApplication")`).
```

The suite's whole table — four tests, none of them the association create: tests/all/client_token_scope.rs:98 `a_data_integration_token_replayed_against_another_name_is_refused`, :162 `an_event_integration_token_replayed_against_another_name_is_refused`, :224 `an_application_token_replayed_against_another_identity_is_refused`, :324 `a_token_from_another_resource_never_stands_in_for_the_requests_own_checks` (which posts to `/dataIntegrations`, line 382). Grepping the file for `associations` returns no match.

The omitted create implements exactly the rule the header states (src/ops/create_data_integration_association.rs:245-271):
```
        if let Some(minted) = input
            .client_token
            .as_deref()
            .and_then(|token| state.data_integration_association_idempotency.get(token))
            .and_then(|id| state.data_integration_associations.get(id))
        {
            if minted.data_integration_id != integration_id {
                return Err(
                    CreateDataIntegrationAssociationErrorModeled::InvalidRequestException(
```

Where the omitted rows actually live — the sibling suite that does carry them (tests/all/client_token_scope_message.rs:122 `an_association_replay_reports_the_parent_identifier_the_request_sent`, :185 `the_association_replay_sentence_is_worded_as_the_service_words_it`, and :323-345 `// CreateDataIntegrationAssociation — identified by \`DataIntegrationIdentifier\`.`), and the four-index suite that names all four creates (tests/all/client_token_index.rs:29: `//! operation="CreateApplication,CreateEventIntegration,CreateDataIntegration,\` plus the association row at :145).

## Steps to Reproduce

1. Open services/service-com-amazonaws-appintegrations-amazonappintegrationservice/tests/all/client_token_scope.rs and read line 3: the suite claims to cover "every `Create*` of this service".
2. List the suite's tests (lines 98, 162, 224, 324): a data integration, an event integration, an application, and a fourth case that posts to /dataIntegrations again.
3. Grep the file for `associations` — no match, so `CreateDataIntegrationAssociation` has no row.
4. Read src/ops/create_data_integration_association.rs:238-273: that create implements the same replay-scope rule and refuses a token that minted another integration's association.
5. Find the missing rows in tests/all/client_token_scope_message.rs:122 and :323-345 — the fourth create's replay scope is pinned by a different suite than the one that states the census.
