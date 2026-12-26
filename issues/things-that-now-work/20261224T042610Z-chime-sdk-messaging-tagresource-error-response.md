Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 1f0e0092b1980e8413da5667d2f56f02b5393123

# The three tagging handlers answer a sibling's withdrawn ARN with NotFoundException (404), an error shape this service's model declares for none of them — contradicting the branch two tiers above in the same handler

_Filed: 2026-12-24T04:26:10Z_
_Operation: TagResource | Class: error-response_

> _Note: this issue was identified against the code base at commit `1f0e0092b1980e8413da5667d2f56f02b5393123`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

All three shared tagging routes of this service (`TagResource`, `UntagResource`, `ListTagsForResource`) map a sibling Chime member's published withdrawal class onto one of THIS model's error shapes. The mapping has three arms, and the third — `WithdrawnClass::NotFound => NotFoundException` — constructs an error shape that this service's Smithy model declares for none of the three operations, so the route answers HTTP 404 with an `x-amzn-errortype` the operation's own error list does not contain.

The same handler already states the opposite rule for the identical condition. Thirty lines above, the `taggable` guard — the branch for "this ARN names no resource that exists" — carries the comment "This operation models no 404 shape, so an absent resource is refused with the modelled `BadRequestException` carrying the `NotFound` error code" and does exactly that. The sibling-withdrawal branch answers the SAME condition (the named resource is not there) with a 404 instead, while its own comment claims the class is mapped "onto the shape THIS model declares for it".

The path is reachable, not hypothetical. `service_common::chime_tags::addresses_taggable_resource` returns true for any family ARN whose resource type this service does not mint (`own_resource_exists.unwrap_or(true)`), so a sibling's ARN passes the `taggable` guard and reaches the withdrawal branch. The Chime SDK Media Pipelines member publishes a `WithdrawnClass::NotFound` refusal for EVERY ARN of its three resource kinds as it is mounted (`publish_owned_resource_kinds` / `absent_resource_refusal`), so with that member mounted beside this one, `POST /tags?operation=tag-resource` with `arn:aws:chime:<region>:<account>:media-pipeline/<anything>` is answered by THIS service with a 404 `NotFoundException`.

This crate's own deletes publish an `InvalidRequest`-class withdrawal (400, `Code` `NotFound`), so no test in this crate exercises the 404 arm — which is why the drift went unnoticed. The already-open maintainability issue on these same three handlers predicted exactly this: "adding a third `WithdrawnClass` ... has to be done three times or the three routes stop agreeing"; the arm was added three times, each time emitting an undeclared shape.

## Evidence

MODEL — `smithy_query(query="operation", operation="TagResource,UntagResource,ListTagsForResource")` lists, for all three operations, exactly:
* TagResource: `BadRequestException` 400, `ForbiddenException` 403, `ResourceLimitExceededException` 400, `ServiceFailureException` 500, `ServiceUnavailableException` 503, `ThrottledClientException` 429, `UnauthorizedClientException` 401
* UntagResource: `BadRequestException` 400 + the five common errors
* ListTagsForResource: `BadRequestException` 400 + the five common errors

No `NotFoundException` on any of the three.

THE SAME HANDLER STATES THE RULE — `src/ops/tag_resource.rs:196-209`:
```
        if !state.lock().taggable(&input.resource_arn) {
            // This operation models no 404 shape, so an absent resource is refused with
            // the modelled `BadRequestException` carrying the `NotFound` error code — the
            // crate's ONE statement of that refusal ([`crate::state::withdrawal_for`]
            // publishes the same one for an ARN a delete has just released).
            return Err(TagResourceErrorModeled::BadRequestException(
                BadRequestException {
                    code: Some(crate::state::ABSENT_TAGGED_RESOURCE_CODE.to_string()),
```

AND BREAKS IT — `src/ops/tag_resource.rs:211-216` and `:237-242`:
```
        // Only the CLASS is mapped, onto the shape THIS model declares for it; the `Code` a
        // client branches on and the sentence are the OWNER's, carried through unchanged.
...
                ::service_common::chime_tags::WithdrawnClass::NotFound => {
                    TagResourceErrorModeled::NotFoundException(NotFoundException {
                        code: Some(code),
                        message: Some(message),
                    })
                }
```
Identical third arm in `src/ops/untag_resource.rs:230-235` and `src/ops/list_tags_for_resource.rs:209-214`.

REACHABILITY — `services/common/src/chime_tags.rs:652-655`:
```
pub fn addresses_taggable_resource(resource_arn: &str, own_resource_exists: Option<bool>) -> bool {
    crate::arn::is_resource_arn_of(resource_arn, CHIME_ARN_NAMESPACE)
        && own_resource_exists.unwrap_or(true)
}
```
and this crate passes `None` for a sibling's type — `src/state.rs:1074-1079`:
```
    pub fn taggable(&self, arn: &str) -> bool {
        ::service_common::chime_tags::addresses_taggable_resource(
            arn,
            names_messaging_resource(arn).then(|| self.resource_exists(arn)),
        )
    }
```
A sibling publishing the NotFound class — `services/service-com-amazonaws-chimesdkmediapipelines-chimesdkmediapipelinesservice/src/state/tag_directory.rs:65-78`:
```
pub fn absent_resource_refusal(_resource_arn: &str) -> Withdrawal {
    Withdrawal::new(
        WithdrawnClass::NotFound,
...
pub fn publish_owned_resource_kinds(directory: &ChimeTagDirectoryState) {
    let mut directory = directory.lock();
    for kind in OWNED_RESOURCE_KINDS {
        directory.publish_resource_kind(kind, absent_resource_refusal);
```

TEST COVERAGE — the 404 arm is pinned by nothing in this crate. `tests/all/resource_tagging.rs:658-674` pins `(400, Some("NotFound"))` for an ARN resolved here, and `:675-697` pins 204/204/200 for a sibling's ARN with no withdrawal (`"arn:aws:chime:us-east-1:111122223333:meeting/m1"`, `resource_tagging.rs:639-643`). `tests/all/deleted_resource_withdrawal.rs:365` pins `(400, Some("NotFound"))` for this service's own published withdrawal. No case drives `WithdrawnClass::NotFound` through these routes.

## Steps to Reproduce

1. Mount this service beside service-com-amazonaws-chimesdkmediapipelines-chimesdkmediapipelinesservice on one router, so `publish_owned_resource_kinds` has published a `WithdrawnClass::NotFound` refusal for the `media-pipeline` resource kind (tag_directory.rs:75-79).
2. Send `POST /tags?operation=tag-resource` to THIS service with `ResourceARN = arn:aws:chime:us-east-1:111122223333:media-pipeline/never-created` and one tag.
3. Observe: `state.lock().taggable(..)` is true (the resource type is a sibling's, so `own_resource_exists` is `None` and `addresses_taggable_resource` answers true), `directory.lock().withdrawn_refusal(..)` yields `Withdrawal { class: WithdrawnClass::NotFound, .. }`, and `src/ops/tag_resource.rs:237-242` answers HTTP 404 with `x-amzn-errortype: NotFoundException`.
4. Compare with `smithy_query(query="operation", operation="TagResource")`: the operation declares `BadRequestException`, `ForbiddenException`, `ResourceLimitExceededException` and the four server/throttle/auth errors — no `NotFoundException`.
5. Compare with the branch 30 lines above in the same file (`tag_resource.rs:196-209`), which answers the same absent-resource condition with the modelled `BadRequestException` carrying `Code` `NotFound`, stating "This operation models no 404 shape".
6. Repeat for `POST /tags?operation=untag-resource` (`untag_resource.rs:230-235`) and `GET /tags?arn=...` (`list_tags_for_resource.rs:209-214`) — both answer the same undeclared 404.
