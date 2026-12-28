Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: 9d6066cdbc77ea01786c0d31c2c7ad5c4cc794fa

# The not-found wording suite's census says "both resources that have an implemented reader" while three resources have one

_Filed: 2026-12-27T06:22:17Z_
_Operation: GetApplication | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `9d6066cdbc77ea01786c0d31c2c7ad5c4cc794fa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/not_found_messages.rs` is the crate's statement of the rule that every `ResourceNotFoundException` of this service is worded through the one `Could not find <ResourceType> with <name|identifier>: <value>.` template, and its header states the scope of the table: "both resources that have an implemented reader, every operation that can answer 404 for them". Three resources of this crate have an implemented reader — `get_application.rs`, `get_event_integration.rs` and `get_data_integration.rs` are all implemented handlers — and the Application family answers that very template from the same shared helper (`crate::state::application_not_found`) on four operations (GetApplication, UpdateApplication, DeleteApplication, ListApplicationAssociations), none of which appears in this table. The census therefore understates its own crate: a reader who trusts it believes the suite spans every implemented reader's 404, when the Application rows live in four unrelated files instead. (GetApplication was a scaffold stub when this header was written; the stub issue is now fixed and the header was not revisited.)

## Evidence

services/service-com-amazonaws-appintegrations-amazonappintegrationservice/tests/all/not_found_messages.rs:12-15 — "//! The table spans both resources that have an implemented reader, every operation that //! can answer 404 for them, and several identifier forms per operation (including both //! published bounds of the identifier's `@length`)." The table itself covers only EventIntegration (lines 93-131) and DataIntegration (lines 133-155).

The third implemented reader it omits: services/service-com-amazonaws-appintegrations-amazonappintegrationservice/src/ops/get_application.rs:202-209 — `state.application_id(&input.arn).and_then(|id| state.applications.get(&id)).ok_or_else(|| GetApplicationErrorModeled::ResourceNotFoundException(ResourceNotFoundException { message: Some(crate::state::application_not_found(&input.arn)) }))?` — the same template helper, defined at src/state.rs:206-209 (`pub fn application_not_found`).

Test coverage of the omitted rows, outside this suite: tests/all/applications.rs:690, tests/all/application_updates.rs:515, tests/all/application_associations.rs:232 and tests/all/application_deletion.rs:112 each assert `"Could not find Application with identifier: {identifier}."` — so the Application 404s are pinned, just not by the suite that claims to span them.

## Steps to Reproduce

1. Open tests/all/not_found_messages.rs and read the header at lines 12-15: the table claims to span "both resources that have an implemented reader, every operation that can answer 404 for them".
2. Read the table bodies at lines 93-155: only `/eventIntegrations/...` and `/dataIntegrations/...` rows exist.
3. Open src/ops/get_application.rs: it is an implemented reader (no SCAFFOLDED header) and answers the same not-found template through `crate::state::application_not_found` at lines 202-209.
4. Grep the suite directory for `Could not find Application` — the rows live in applications.rs, application_updates.rs, application_associations.rs and application_deletion.rs, not in the suite that claims to span them.
