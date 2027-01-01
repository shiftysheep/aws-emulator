Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: 546302cf1abe5810adb6dc734453c48348e1947b

# state.rs's module-header census of "the helpers the handlers share" omits every shared VALIDATION rule the same file calls "the ONE place" for

_Filed: 2026-12-28T11:54:56Z_
_Operation: CreateApplication | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `546302cf1abe5810adb6dc734453c48348e1947b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state.rs` opens with a census of what the module holds besides the state struct: "the few helpers the application, event-integration and data-integration handlers share", enumerated as ARN construction, identifier resolution, the request's region, the not-found wording, the record-to-modelled-shape conversions and the list page size and cursor codec.

That enumeration leaves out the largest family of shared helpers in the file — the request-validation rules and the uniqueness predicates — even though each of them is documented a few hundred lines below as THE single home of a rule two handlers share, which is precisely the property the header says it is enumerating ("so the operation files agree on one implementation of each instead of carrying a copy apiece that can drift apart"). Omitted from the census: `execution_configuration_problem` ("ONE rule, shared by the create and the update of an association so the two cannot disagree"), `schedule_configuration_problem` ("ONE rule for every request that carries a schedule"), `auth_config_problem` / `application_auth_problem` ("ONE rule, shared by the create and the update of an application so the two cannot disagree"), `application_pair_taken` ("The ONE place this service decides what makes two application identities collide"), `data_integration_name_taken` ("The ONE place this service decides what makes two data-integration names collide"), `remember_minted_resource` ("The ONE implementation of the bound every `ClientToken` index of this service is written through"), `data_integration_source_problem`, `updated_application_type` and the `SameValue` comparison trait ("written once for every handler instead of once per operation file").

So the file's own front-page index of its shared rules contradicts its body: a maintainer looking for "where does this crate keep the rule both write paths apply" is told the module holds six kinds of helper, none of which is a rule, and four earlier fixes (the shared auth rule, the shared execution-configuration rule, the shared name predicate, the shared bounded-index writer) each added a member of a family the header still does not name. Fixing the census changes no response and no test.

## Evidence

The census (services/service-com-amazonaws-appintegrations-amazonappintegrationservice/src/state.rs:5-12):
```
//! Besides the state struct itself this module holds the few helpers the
//! application, event-integration and data-integration handlers share — ARN
//! construction, identifier resolution (the taggable-ARN one included, which the tag
//! read and the tag writes both derive from), the request's region, the not-found
//! wording, the record-to-modelled-shape conversions and the list page size and cursor
//! codec —
//! so the operation files agree on one implementation of each instead of carrying a
//! copy apiece that can drift apart.
```

Shared rules the same file declares, none of them in that list:
- src/state.rs:879-880 — "/// ONE rule, shared by the create and the update of an association so the two cannot /// disagree" (`pub fn execution_configuration_problem`, src/state.rs:896), called from src/ops/create_data_integration_association.rs:217 and src/ops/update_data_integration_association.rs:194.
- src/state.rs:1162-1163 — "/// ONE rule, shared by the create and the update of an application so the two cannot /// disagree" (`pub fn auth_config_problem`, src/state.rs:1184); `pub fn application_auth_problem` (src/state.rs:1141) is called from src/ops/create_application.rs:231 and src/ops/update_application.rs:285.
- src/state.rs:1351-1352 — "/// The ONE place this service decides what makes two application identities collide, /// shared by both operations that can breach it" (`pub fn application_pair_taken`, src/state.rs:1359), called from src/ops/create_application.rs:290 and src/ops/update_application.rs:248.
- src/state.rs:1428 — "/// The ONE place this service decides what makes two data-integration names collide" (`pub fn data_integration_name_taken`, src/state.rs:1436).
- src/state.rs:116-117 — "/// The ONE implementation of the bound every `ClientToken` index of this service is /// written through, so the indexes cannot drift apart" (`fn remember_minted_resource`, src/state.rs:127).
- src/state.rs:970-971 — "/// ONE rule for every request that carries a schedule" (`pub fn schedule_configuration_problem`, src/state.rs:982).
- src/state.rs:454-455 — "/// resource's own clock moves — so the comparison lives here, member by member, and is /// written once for every handler instead of once per operation file" (the `SameValue` trait, src/state.rs:460).

Test coverage: the census is prose only — no test reads it — so correcting it leaves every assertion unchanged (`tests/all/application_auth_config.rs`, `tests/all/name_uniqueness_predicate.rs` and `tests/all/client_token_index.rs` pin the behaviour of the omitted rules themselves).

## Steps to Reproduce

1. Open services/service-com-amazonaws-appintegrations-amazonappintegrationservice/src/state.rs and read lines 5-12: the module header enumerates the helpers the handlers share, so "the operation files agree on one implementation of each".
2. Scroll to src/state.rs:879, :970, :1162, :1351, :1428, :116 and :454 — each declares a helper as "ONE rule" / "The ONE place" / "written once for every handler" shared by two handlers, the exact property the header claims to be enumerating.
3. Compare the two lists: not one validation rule, uniqueness predicate, idempotency-index bound or comparison helper appears in the header's census, although they are the helpers most recently added to this module for exactly the reason the header gives.
4. A maintainer following the header looks for the shared auth/execution-configuration/name rules outside state.rs and finds no mention of them at the module's front page.
