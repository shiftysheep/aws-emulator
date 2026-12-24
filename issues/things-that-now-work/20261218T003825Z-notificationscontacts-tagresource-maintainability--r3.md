Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.notificationscontacts#NotificationsContacts
Issue-Commit: 975dd9ae589cf498a4b7a64d13d722301a5d833e

# The tag-plane 404 status is re-declared locally on the stale premise that the shared tagging vocabulary does not carry it

_Filed: 2026-12-18T00:38:25Z_
_Operation: TagResource | Class: maintainability_

> _Note: this issue was identified against the code base at commit `975dd9ae589cf498a4b7a64d13d722301a5d833e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::tagged_resource_not_found` — the one refusal `TagResource`, `UntagResource` and `ListTagsForResource` answer for an ARN that resolves to no contact — assembles that refusal from three values: the wire error code and the fixed sentence, both taken from `::service_common::tagging_refusal`, and the HTTP status, which this crate re-declares itself as `TAGGING_NOT_FOUND_STATUS: u16 = 404`.

The doc under that constant states a rule about the crate's own composition: the status "is the one thing not taken from the shared reading above". That rule is no longer true of the module it names. `services/common/src/tagging_refusal.rs` publishes `TAG_NOT_FOUND_STATUS: u16 = 404` with the very same rationale this crate gives (an ARN the layer parsed and resolved to nothing is the not-found status class, told apart from the 400 of an ARN it could not parse), bakes that status into the `TAG_NOT_FOUND` class, and hands the whole refusal back from `TaggingRefusal::not_found()` — code, status, sentence and the layer's `NotFoundException` schema in one value. `service-common` is already a dependency of this crate and is already named two lines above for the code and the sentence, so the local constant is a second source of truth for a value the shared reading now states, and the comment and the test prose under it assert the opposite.

The two values are identical (404 on both sides), so naming the shared constant leaves every response byte and every existing assertion unchanged. This is NOT a reversal of the fixed issue 20261202T001802Z-notificationscontacts-tagresource-maintainability--r2: at that time the shared constant was 400 and that issue therefore said in so many words "the shared 400 status must NOT be adopted", which is exactly why the local 404 and the prose around it were kept. The shared module has since moved to 404 and split the parse failure onto its own `TAG_BAD_REQUEST_STATUS`, so the premise for the local copy is gone while the copy and the claim justifying it remain.

## Evidence

The local copy and the claim about it — services/service-com-amazonaws-notificationscontacts-notificationscontacts/src/state.rs:937-944:
```
pub const TAGGING_NOT_FOUND_CODE: &str =
    ::service_common::tagging_refusal::TAG_NOT_FOUND_ERROR_CODE;

/// The HTTP status that refusal carries, which is this service's OWN: a tag call this
/// service's frontend resolves to no email contact is answered 404, the status of the
/// missing resource it looked for, so the status is the one thing not taken from the shared
/// reading above.
pub const TAGGING_NOT_FOUND_STATUS: u16 = 404;
```
and the sentence beside it, taken from the shared module — src/state.rs:952:
```
const TAGGED_RESOURCE_NOT_FOUND: &str = ::service_common::tagging_refusal::TAG_NOT_FOUND_MESSAGE;
```
assembled at src/state.rs:962-968:
```
pub fn tagged_resource_not_found<E>() -> crate::scaffolded::Scaffolded<E> {
    crate::scaffolded::Scaffolded::unmodeled(
        TAGGING_NOT_FOUND_CODE,
        TAGGING_NOT_FOUND_STATUS,
        TAGGED_RESOURCE_NOT_FOUND,
    )
}
```
called by all three tag handlers: src/ops/tag_resource.rs:223-225, src/ops/untag_resource.rs:216-218, src/ops/list_tags_for_resource.rs:167-169 (`.ok_or_else(crate::state::tagged_resource_not_found)?`).

The shared reading that contradicts the claim — services/common/src/tagging_refusal.rs:54-58:
```
/// The HTTP status that refusal carries: an ARN the layer parsed and resolved to NO
/// resource is a missing resource, which is the not-found status class — the request it
/// answers was well formed, so it is not the class of a request the layer could not read
/// (that one is [`TAG_BAD_REQUEST_STATUS`], answered before anything is resolved).
pub const TAG_NOT_FOUND_STATUS: u16 = 404;
```
with that status carried by the class itself — services/common/src/tagging_refusal.rs:143-149:
```
pub static TAG_NOT_FOUND: TaggingRefusalClass = TaggingRefusalClass {
    error_code: TAG_NOT_FOUND_ERROR_CODE,
    http_status: TAG_NOT_FOUND_STATUS,
    message: TAG_NOT_FOUND_MESSAGE,
    schema: &TAG_NOT_FOUND_SCHEMA,
    message_member: &NOT_FOUND_MESSAGE_MEMBER,
};
```
and handed back whole — services/common/src/tagging_refusal.rs:195-199:
```
    /// The refusal of an ARN naming no resource of the serving service.
    #[must_use]
    pub fn not_found() -> Self {
        Self::new(&TAG_NOT_FOUND)
    }
```
The module exists for exactly this reason — services/common/src/tagging_refusal.rs:36-39: "they live in this shared crate for the reason the rest of this module tree does: two services answering the same layer must not drift in code, status or wording."

The same stale claim is restated in this crate's own test, which pins the 404 against a bare literal instead of the shared constant — tests/all/resource_tags/shared_tagging_vocabulary.rs:167-179:
```
/// The crate states the tag plane's class through the shared reading, and keeps only the
/// status of its own — the one value the shared module leaves to the serving service.
#[test]
fn the_crate_names_the_shared_vocabulary_and_keeps_its_own_status() {
    assert_eq!(
        TAGGING_NOT_FOUND_CODE, TAG_NOT_FOUND_ERROR_CODE,
        ...
    assert_eq!(
        TAGGING_NOT_FOUND_STATUS, 404,
```

Test coverage that must stay green and byte-identical (both sides are 404, so nothing moves): tests/all/resource_tags/shared_tagging_vocabulary.rs (`every_tag_operation_answers_the_shared_tagging_not_found_vocabulary`, `the_crate_names_the_shared_vocabulary_and_keeps_its_own_status`), tests/all/resource_tags.rs, tests/all/resource_tag_writes.rs, tests/all/tag_key_constraints.rs, tests/all/untag_resource_tag_keys.rs, tests/all/refusal_wording.rs.

## Steps to Reproduce

1. Read services/service-com-amazonaws-notificationscontacts-notificationscontacts/src/state.rs:937-968 — the tag plane's refusal takes its error code and sentence from `::service_common::tagging_refusal` but re-declares the status as `TAGGING_NOT_FOUND_STATUS: u16 = 404`, whose doc states the status is "the one thing not taken from the shared reading above".
2. Read services/common/src/tagging_refusal.rs:54-58 — that same shared module publishes `TAG_NOT_FOUND_STATUS: u16 = 404`, with the same rationale, so the claim in step 1 is false.
3. Read services/common/src/tagging_refusal.rs:143-149 and :195-199 — the status is part of the `TAG_NOT_FOUND` class and `TaggingRefusal::not_found()` returns the whole refusal (code, status, sentence, shape), which is what `tagged_resource_not_found` re-assembles by hand.
4. Read tests/all/resource_tags/shared_tagging_vocabulary.rs:167-179 — the crate's own test repeats the stale claim in its doc and pins the status against the literal `404` rather than against the shared constant.
5. Compare the two values: both are 404, so naming the shared constant (or the shared class) changes no answered status, no body, no header and no existing assertion; the earlier fixed issue's instruction not to adopt the shared status applied when that constant read 400 (services/common/src/tagging_refusal.rs now splits that 400 onto `TAG_BAD_REQUEST_STATUS` at :69-71).
