Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Commit: 1b5f66ab2375778cfec5b2e5d8d7f8927f5992e1

# The nextToken/maxResults paging rule is written out four times across the list handlers and has already drifted

_Filed: 2026-12-26T00:46:01Z_
_Operation: ListRegistries | Class: maintainability_

> _Note: this issue was identified against the code base at commit `1b5f66ab2375778cfec5b2e5d8d7f8927f5992e1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

All four paginated operations of this crate implement the same paging rule inline: decode `nextToken` for this collection's scope or refuse it with an identically shaped ValidationException, default an absent `maxResults` to `DEFAULT_PAGE_SIZE`, take page_size+1 entries, pop the extra and encode the last key as the next token. Four copies of one rule can drift, and they already have: ListRegistryRecords builds its token refusal with the bare literal "FieldValidationFailed" where the other three use `crate::state::FIELD_VALIDATION_FAILED`, so a correction to that constant would silently miss one of the four. Lifting the shared span (token-refusal construction plus the page_size/lookahead/encode step) into the state module beside `encode_page_token`/`decode_page_token`, which already live there, leaves every response byte-identical and every existing test unchanged.

## Evidence

Copy 1 — services/service-com-amazonaws-agentregistrycontrol-agentregistrycontrol/src/ops/list_registries.rs:190-214 and 240-273:
```
        let resume_after = match input.next_token.as_deref().filter(|t| !t.is_empty()) {
            None => None,
            Some(token) => {
                let Some(cursor) =
                    crate::state::decode_page_token(crate::state::REGISTRIES_PAGE_SCOPE, token)
                else {
                    return Err(ListRegistriesErrorModeled::ValidationException(
                        ValidationException {
                            message: "nextToken is not a pagination token this service issued \
                                      for this collection"
                                .to_string(),
                            reason: "CannotParse".to_string(),
...
        let page_size = input
            .max_results
            .map_or(crate::state::DEFAULT_PAGE_SIZE, |requested| {
                requested.max(1) as usize
            });
```
Copy 2 — src/ops/list_publishers.rs:165-189 and 193-197 (the same block with `PUBLISHERS_PAGE_SCOPE`); Copy 3 — src/ops/list_publisher_associations.rs:200-233 (the same block with `ASSOCIATIONS_PAGE_SCOPE`); Copy 4 — src/ops/list_registry_records.rs:220-243 and 264-290 (the same block keyed by the registry id).

The drift already present: src/ops/list_registry_records.rs:193 `reason: "FieldValidationFailed".to_string(),` versus src/ops/list_registries.rs:175 `reason: crate::state::FIELD_VALIDATION_FAILED.to_string(),` for the very same ValidationException class.

Tests that must stay green unchanged: tests/all/registry_listing.rs:236-430 (ListRegistries pages and token refusals), tests/all/publisher_surface.rs:1236-1345 (ListPublishers and ListPublisherAssociations pages and token refusals), tests/all/registry_lifecycle.rs:889-1163 (ListRegistryRecords pages and token refusal).

## Steps to Reproduce

1. Open src/ops/list_registries.rs, list_publishers.rs, list_publisher_associations.rs and list_registry_records.rs side by side and compare the nextToken-decode block and the page_size/lookahead/encode block in each.
2. Note that list_registry_records.rs:193 spells the ValidationException `reason` as the literal "FieldValidationFailed" while the other three use crate::state::FIELD_VALIDATION_FAILED (list_registries.rs:175).
3. Confirm that `encode_page_token`, `decode_page_token` and `DEFAULT_PAGE_SIZE` already live in src/state.rs, so the shared span has a home that changes no response.
