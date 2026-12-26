Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: 13c45ef7bba9ac3610331366f30972021c096b60

# UntagResource never applies the reserved `aws:` tag-key refusal its sibling TagResource applies, although the shared helper covers removal too

_Filed: 2026-12-26T00:58:10Z_
_Operation: UntagResource | Class: validation_

> _Note: this issue was identified against the code base at commit `13c45ef7bba9ac3610331366f30972021c096b60`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The family helper this crate uses for the reserved tag-key namespace is documented as covering BOTH directions — "Whether `keys` asks for a SYSTEM tag to be written **or removed**, so the whole request is refused … before anything is written". `TagResource` calls it over the keys of its `Tags` list. `UntagResource`, the sibling route in the same crate that mutates the same ARN-keyed directory, calls it over nothing: it goes straight from the shared ARN verdict to `tags.untag(&input.resource_arn, &input.tag_keys)`, so a caller may name `aws:`-prefixed keys in `TagKeys` and have them removed (or silently accepted as no-ops) where the write of the same key is refused 400.

This is the removal half of the same rule, skipped on the one route that performs removals. Fix: ask `mutates_a_system_tag` of `input.tag_keys` before touching the directory and refuse with the same modelled `BadRequestException` payload `TagResource` serves.

## Evidence

Sibling in the same crate applies the rule — services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/ops/tag_resource.rs:190-197:
```
if ::service_common::chime_tags::mutates_a_system_tag(
    input.tags.iter().map(|tag| tag.key.as_str()),
) {
    return Err(TagResourceErrorModeled::BadRequestException(
        crate::state::bad_request(::service_common::chime_tags::SYSTEM_TAG_MUTATION_REFUSED),
    )
    .into());
}
```

This handler does not — services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/ops/untag_resource.rs:186-192 (the only code between the shared ARN verdict and the response):
```
// Untagging is stated by what the resource carries AFTERWARDS: as this
// operation's own documentation puts it, no error is raised when a key the
// resource does not carry is named, so repeating the call answers the same as
// making it once.
tags.untag(&input.resource_arn, &input.tag_keys);

Ok(UntagResourceOutput {})
```

The helper's contract names removal explicitly — services/common/src/chime_tags.rs:118-119:
```
/// Whether `keys` asks for a SYSTEM tag to be written or removed, so the whole request is
/// refused with [`SYSTEM_TAG_MUTATION_REFUSED`] before anything is written.
```
and services/common/src/chime_tags.rs:89-91: "The tag-key PREFIX reserved for the tags the platform itself sets on a resource, which no end user writes or removes".

The directory's `untag` applies no filter of its own — services/common/src/chime_tags.rs:435-440:
```
pub fn untag(&mut self, resource_arn: &str, keys: &[String]) -> usize {
    let Some(tags) = self.tags.get_mut(resource_arn) else {
        return 0;
    };
    let before = tags.len();
    tags.retain(|key, _| !keys.iter().any(|dropped| dropped == key));
```

Test coverage: tests/all/resource_tagging.rs exercises untag over ordinary keys (`tags_round_trip_through_the_shared_tagging_routes`, line 308; `untag` helper at line 192) and pins no reserved-key behaviour for either route; grep for `system tag|reserved tag|RESERVED_TAG` in the crate matches only src/ops/tag_resource.rs:185, so nothing states a reason for the asymmetry.

## Steps to Reproduce

1. POST /meetings to create a meeting and note its MeetingArn
2. POST /tags?operation=tag-resource with that ARN and Tags: [{"Key": "aws:owner", "Value": "platform"}] — refused 400 "Caller is an end user and not allowed to mutate system tags"
3. POST /tags?operation=untag-resource with the same ARN and TagKeys: ["aws:owner"] — accepted with the modelled 204, the reserved key reaching tags.untag unchecked
4. The write of the reserved key is refused while the removal of the same reserved key is served, although the helper both routes share documents 'written or removed'
