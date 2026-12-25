Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 39abbcd1be6cd93157b8bb0e4b4a85f765819659

# The withdrawn-tag-refusal decision is written out three times in the three tagging handlers, although the crate declares it stated once

_Filed: 2026-12-16T05:28:42Z_
_Operation: ListTagsForResource | Class: maintainability_

> _Note: this issue was identified against the code base at commit `39abbcd1be6cd93157b8bb0e4b4a85f765819659`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state/tagging_refusal.rs` presents itself as "The ONE refusal a tagging call earns for an ARN of THIS service that names no resource it holds, read in both directions", and states that "Stating it once is what keeps the two directions from drifting". What it actually states once is only the `Code` and the sentence (`ABSENT_TAGGED_RESOURCE_CODE`, `absent_tagged_resource_message`, `withdrawal_for`).

The DECISION that consumes them — the `taggable` guard that builds the modelled `BadRequestException` from that code and sentence, and the `WithdrawnClass::InvalidRequest => BadRequestException | WithdrawnClass::Forbidden => ForbiddenException` branch that maps a sibling's published withdrawal onto this model's shapes — is copied verbatim into all three tagging handlers: `ListTagsForResource`, `TagResource` and `UntagResource`. Three copies of the same two-branch rule can drift: adding a third `WithdrawnClass`, or changing which class a `taggable` miss belongs to, has to be done three times or the three routes stop agreeing about the same ARN.

The crate already owns the pattern for exactly this shape of problem — a rule whose verdict is shared but whose error enum is per-operation. `paged_views::page_refusal_error` states the page-refusal mapping once and takes the operation's own `bad_request` constructor as an argument, for the reason its doc gives. The same treatment applies here: one `tagging_refusal` function taking the two per-operation constructors, called from the three handlers. Responses and every existing test stay byte-identical.

## Evidence

What the module claims — `src/state/tagging_refusal.rs:3-23`:
```
//! The ONE refusal a tagging call earns for an ARN of THIS service that names no resource
//! it holds, read in both directions.
...
//! Stating it once is what keeps the two directions from drifting: the refusal a sibling
//! serves for one of this service's deleted ARNs is the refusal this service serves for it,
//! `Code` — the member a client branches on — included.
```

Copy 1 — `src/ops/list_tags_for_resource.rs:157-200`:
```
        if !state.lock().taggable(&input.resource_arn) {
            return Err(ListTagsForResourceErrorModeled::BadRequestException(
                BadRequestException {
                    code: Some(crate::state::ABSENT_TAGGED_RESOURCE_CODE.to_string()),
                    message: Some(crate::state::absent_tagged_resource_message(
                        &input.resource_arn,
                    )),
                },
            )
            .into());
        }
        ...
        let withdrawn = directory.lock().withdrawn_refusal(&input.resource_arn).cloned();
        if let Some(::service_common::chime_tags::Withdrawal { class, code, message }) = withdrawn
        {
            return Err(match class {
                ::service_common::chime_tags::WithdrawnClass::InvalidRequest => {
                    ListTagsForResourceErrorModeled::BadRequestException(BadRequestException {
                        code: Some(code), message: Some(message),
                    })
                }
                ::service_common::chime_tags::WithdrawnClass::Forbidden => {
                    ListTagsForResourceErrorModeled::ForbiddenException(ForbiddenException {
                        code: Some(code), message: Some(message),
                    })
                }
            }
            .into());
        }
```

Copy 2 — `src/ops/tag_resource.rs:185-228`: the identical guard and the identical two-arm `match class`, differing only in the enum name (`TagResourceErrorModeled::BadRequestException` / `::ForbiddenException`), with the same comment block (`tag_resource.rs:200-205` vs `list_tags_for_resource.rs:172-177`).

Copy 3 — `src/ops/untag_resource.rs:178-221`: the same again, as `UntagResourceErrorModeled::BadRequestException` / `::ForbiddenException`, with the same comment block at `untag_resource.rs:193-198`.

The pattern the crate already uses for a shared verdict with per-operation error shapes — `src/state/paged_views.rs:97-117`:
```
/// The error a listing answers a [`PageRefusal`] with, in that listing's own error channel.
///
/// ... Only the second is operation-specific — each operation's
/// modelled `BadRequestException` lives in its own error enum — so the call site hands in
/// the one function that builds it and the mapping itself is stated here once.
pub fn page_refusal_error<E>(
    operation: &str,
    refusal: PageRefusal,
    bad_request: impl FnOnce(String) -> crate::scaffolded::Scaffolded<E>,
) -> crate::scaffolded::Scaffolded<E> {
```

Test coverage that must stay unchanged: `tests/all/resource_tagging.rs` (the three routes' tag/untag/list lifecycle) and `tests/all/deleted_resource_withdrawal.rs` (the withdrawal a channel/channel-flow delete publishes and the three routes then serve).

## Steps to Reproduce

1. grep -n 'WithdrawnClass::InvalidRequest' services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/ — three matches, one per tagging handler.
2. grep -n 'ABSENT_TAGGED_RESOURCE_CODE' services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/ — three matches, one per tagging handler.
3. Read src/state/tagging_refusal.rs:3-23, which declares the refusal stated once, and observe it carries only the Code, the message and withdrawal_for — not the guard or the class mapping that consume them.
4. Read src/state/paged_views.rs:97-117 for the crate's own way of stating a shared verdict whose error shape is per-operation.
5. Fix: move the taggable guard and the WithdrawnClass mapping into one tagging_refusal function parameterised by the operation's bad_request/forbidden constructors, and call it from all three handlers; tests/all/resource_tagging.rs and tests/all/deleted_resource_withdrawal.rs must pass unchanged.
