Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 13c45ef7bba9ac3610331366f30972021c096b60

# UntagResource skips the reserved system-tag-key refusal its sibling TagResource applies

_Filed: 2026-12-26T00:59:31Z_
_Operation: UntagResource | Class: validation_

> _Note: this issue was identified against the code base at commit `13c45ef7bba9ac3610331366f30972021c096b60`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate binds the family's three shared tagging routes (`TagResource`, `UntagResource`, `ListTagsForResource`) and factors their addressing decision into one place (`crate::state::tagging_refusal`). On top of that, `TagResource` refuses the WHOLE call when any supplied key is in the reserved `aws:` namespace, via `::service_common::chime_tags::mutates_a_system_tag`, answering the modelled `BadRequestException` (400, `Code` `BadRequest`) with `SYSTEM_TAG_MUTATION_REFUSED`.

`UntagResource` in the same crate never asks that question. It resolves the directory, runs the shared `tagging_refusal` gate, and then calls `directory.untag(&input.resource_arn, &input.tag_keys)` directly — so a `TagKeys` list naming `aws:something` (any casing) is accepted and answered 204 instead of the 400 the crate already produces for the same namespace on the write side. The helper the sibling calls is documented to cover exactly this case: its own doc says it answers whether keys ask for a system tag to be "written or removed".

The gap is that the two tagging write routes of this one crate disagree about the same reserved namespace: one refuses the request as a whole before touching the directory, the other does not ask at all.

## Evidence

Sibling handler APPLIES the check — services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/tag_resource.rs:202-217:
```
        // The reserved tag-key namespace is the platform's own: a call that would write a key
        // in it is refused as a WHOLE — before the directory is touched — so an ordinary key
        // sent in the same list is not applied either. The namespace, its casing and the
        // sentence are the family's one statement of the rule
        // (`::service_common::chime_tags`); the shape and the `Code` are this model's.
        if ::service_common::chime_tags::mutates_a_system_tag(
            input.tags.iter().map(|tag| tag.key.as_str()),
        ) {
            return Err(TagResourceErrorModeled::BadRequestException(BadRequestException {
                code: Some("BadRequest".to_string()),
                message: Some(
                    ::service_common::chime_tags::SYSTEM_TAG_MUTATION_REFUSED.to_string(),
                ),
            })
            .into());
        }
```

This handler SKIPS it — services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/untag_resource.rs:195-200, the whole body after the shared addressing gate:
```
        // Untagging is stated by what the resource carries AFTERWARDS: a key the
        // resource does not have is nothing to remove, so repeating the call answers the
        // same as making it once.
        directory.lock().untag(&input.resource_arn, &input.tag_keys);

        Ok(UntagResourceOutput)
```

The shared helper the sibling calls states that it covers REMOVAL too — services/common/src/chime_tags.rs:118-123:
```
/// Whether `keys` asks for a SYSTEM tag to be written or removed, so the whole request is
/// refused with [`SYSTEM_TAG_MUTATION_REFUSED`] before anything is written.
///
/// ANY key in the reserved namespace refuses the request as a WHOLE: a tagging call is
/// all-or-nothing, so an ordinary key sent beside a reserved one is not applied either, which
/// is why this is asked of the whole list before the directory is touched.
```
and the sentence it refuses with — services/common/src/chime_tags.rs:102-103:
```
pub const SYSTEM_TAG_MUTATION_REFUSED: &str =
    "Caller is an end user and not allowed to mutate system tags";
```

Test coverage: the crate's tagging suites are `tests/all/resource_tagging.rs` and `tests/all/shared_tagging_refusal.rs`; a grep of `tests/` for `system tag`/`SYSTEM_TAG` finds no case at all, so neither the refusal on `TagResource` nor its absence on `UntagResource` is pinned by a test with a stated reason. `UntagResource` models `BadRequestException (HTTP 400)` (OPERATIONS.md:365), so the refusal has a modelled home on this operation.

## Steps to Reproduce

1. Start the emulator and create a channel so a taggable ARN of this service exists: CreateChannel with AppInstanceArn=arn:aws:chime:us-east-1:111122223333:app-instance/ai1, Name="demo", ClientRequestToken="tok-1", header x-amz-chime-bearer=arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/alice. Note the returned ChannelArn.
2. Call TagResource with ResourceARN=<ChannelArn> and Tags=[{"Key":"aws:owner","Value":"platform"}]. Observe HTTP 400 BadRequestException with Message "Caller is an end user and not allowed to mutate system tags" (src/ops/tag_resource.rs:207-217).
3. Call UntagResource with the same ResourceARN=<ChannelArn> and TagKeys=["aws:owner"].
4. Expected (by the rule the sibling route in this same crate already implements, and by the helper's own documentation that it covers keys "written or removed"): HTTP 400 BadRequestException with the same Message, with the directory untouched.
5. Actual: HTTP 204 success — src/ops/untag_resource.rs:198 calls `directory.lock().untag(...)` without ever asking `::service_common::chime_tags::mutates_a_system_tag`.
6. Repeat step 3 with mixed keys TagKeys=["aws:owner","team"] on a resource carrying tag "team": the ordinary key is still removed, where TagResource's all-or-nothing rule would have refused the whole list.
