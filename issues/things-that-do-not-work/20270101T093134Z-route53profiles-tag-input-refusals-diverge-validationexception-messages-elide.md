Issue-Source: trace-sweep-divergence
Issue-Trace: route53profiles-tag-resource-tag-value-length-bound
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53profiles-tag-resource-tag-value-length-bound tag-resource-tag-count-bound route53profiles-associate-profile-tag-count-bound route53profiles-associate-profile-tag-value-length-bound route53profiles-create-profile-tag-value-length-bound route53profiles-untag-resource-tag-keys-count-bound
Issue-Shape-Id: com.amazonaws.route53profiles#Route53Profiles
Issue-Key: route53profiles|TagResource|4xx->4xx|$.message
Issue-Key: route53profiles|TagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: route53profiles|AssociateProfile|4xx->4xx|$.message
Issue-Key: route53profiles|CreateProfile|4xx->4xx|$.message
Issue-Key: route53profiles|UntagResource|4xx->4xx|$.message
Issue-Key: route53profiles|UntagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: route53profiles|TagResource|4xx->2xx|$
Issue-Key: route53profiles|TagResource|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: route53profiles|TagResource|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.route53profiles#Route53Profiles
Issue-Trace-Services: com.amazonaws.route53profiles#Route53Profiles
Issue-Commit: deeb0857dcc345907db5cf43876809bec3dd7baa

# route53profiles tag-input refusals diverge: ValidationException messages elide the offending value and no 50-user-tag resultant ceiling is enforced

> _Note: this issue was identified against the code base at commit `deeb0857dcc345907db5cf43876809bec3dd7baa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Every recorded tag-input boundary probe of this service diverges. Three causes sit in how a constraint refusal is WORDED (the rejected value is truncated, and a map-value violation is blamed on the wrong path with the wrong constraint sentence) and one is a missing check (the resultant-tag-set ceiling AWS enforces at 50 user tags is not enforced at all, so an over-ceiling TagResource succeeds).

Cause 1 of 3 — the echoed value is elided at 256 bytes instead of being reproduced in full (representative: fixture route53profiles-create-profile-tag-value-length-bound, step task#1, CreateProfile; same defect drives route53profiles-associate-profile-tag-count-bound#task#1 (AssociateProfile) and route53profiles-untag-resource-tag-keys-count-bound#task#2 (UntagResource)).
  AWS: Smithy: TagValue @length 0..256 (CreateProfile.Tags → TagList, member Tag$Value), TagList/TagKeyList @length 0..200; the framework-rendered refusal is HTTP 400 with lowercase `$.message`. The recording shows the rejected value quoted IN FULL: `1 validation error detected: Value '<the 257-character value exactly as sent>' at 'tags.1.member.value' failed to satisfy constraint: Member must have length less than or equal to 256`. Message rule: fixed text is `<N> validation error detected: Value '` … `' at '` … `' failed to satisfy constraint: Member must have length less than or equal to <max>`; the variable parts are N (violation count), the value exactly as the request carried it, the dotted member path, and the modelled bound. The list-valued probes show the same shape with the whole collection rendered as its value — a list as `[Tag(key=<key>, value=<value>), …]`, a key list as `[<key>, <key>, …]` — again never truncated.
  Emulator: answers 400 with the right status and shape but renders the value as a 256-byte prefix plus an elision marker, e.g. `Value 'qqqq…qqq... [257 bytes]' at 'tags.1.member.value' failed to satisfy constraint: Member must have length less than or equal to 256`. For the two collection probes the replay likewise reports `$.message` value_mismatch against a recorded message whose rendered collection runs far past 256 bytes.
  Why: a client (or a human reading the error) cannot see which value was refused — the marker text `... [N bytes]` is characters the caller never sent, and anything asserting on, diffing or re-submitting the echoed value sees a different string from AWS's.
  Fix: the shared constraint-message renderer, not this service — vendor/smithy-schema-server/src/constraints.rs:406 (`MAX_ECHOED_VALUE = 256`) and :417-427 (`echoed()` formatting `"{prefix}... [{len} bytes]"`), reached from `Violation::message` for every service.
  Traces: route53profiles-create-profile-tag-value-length-bound#task#1, route53profiles-associate-profile-tag-count-bound#task#1, route53profiles-untag-resource-tag-keys-count-bound#task#2.

Cause 2 of 3 — a TagResource map-value violation is blamed on the offending ENTRY instead of the map member, with the single-member constraint sentence (fixture route53profiles-tag-resource-tag-value-length-bound, step task#2).
  AWS: Smithy: TagResource.Tags → TagMap (@length 0..200, key TagKey @length 1..128, value TagValue @length 0..256). The recording is HTTP 400 with `$.message` = `1 validation error detected: Value '{owner=<value>, empty=}' at 'addedTags' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0]`. Message rule: fixed text is the envelope plus the literal member path `addedTags` (the name the service's own request shape uses for this map) and the aggregated clause `Map value must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0]`; the variable part is the whole map rendered `{<key>=<value>, …}` with the caller's keys and values (the `owner`/`empty` keys above are this run's values filling that slot).
  Emulator: `1 validation error detected: Value 'vvvv…vvv... [257 bytes]' at 'tags.owner' failed to satisfy constraint: Member must have length less than or equal to 256` — a per-entry path (`tags.<key>`), only the offending entry's value (elided, per Cause 1), and only the upper bound of the map-value constraint pair. The replay also reports `$headers.x-amzn-errortype` shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException').
  Why: a client keying off the reported member path is told `tags.owner` where AWS reports `addedTags`, and never sees the full map it sent or the complete constraint it broke, so error handling written against AWS does not match here.
  Fix: the map-constraint rendering in the centralized validating walk (vendor/smithy-schema-server/src/constraints.rs — the map-entry path step and the per-element violation it pushes instead of one collection-level violation), plus the member path this service's TagResource request shape advertises for `Tags`.
  Traces: route53profiles-tag-resource-tag-value-length-bound#task#2 (cluster also covers tag-resource-tag-count-bound#task#6).

Cause 3 of 3 — TagResource accepts a tag set past AWS's 50-user-tag ceiling (fixture tag-resource-tag-count-bound, step task#2).
  AWS: recorded behavior only (the model declares only TagMap @length 0..200 and no limit-specific error, so the ceiling is a service rule, not a modelled constraint). The recording is HTTP 400 with body `{"message": "The resultant tag set must not have more than 50 user tags."}` and a shaped `x-amzn-errortype` header. Message rule: the sentence is entirely FIXED text — no part of it is taken from the request or from state.
  Emulator: HTTP 204 with an empty body — the write is accepted. The crate caps a resource at `MAX_TAGS_PER_RESOURCE = 200` (src/state.rs:933), taken from the modelled TagMap @length rather than the service's resultant-tag-set rule, and the refusal it would eventually give reads `A resource can have at most 200 tags.` (src/state.rs:1019-1025), which is not AWS's sentence either.
  Why: a client is told 50+ tags were stored when AWS refuses the call, so its view of the resource's tags silently diverges from what any real account would hold, and a caller relying on the refusal to cap its own tagging never sees it.
  Fix: this service's tag state — the resultant-tag-set check behind TagResource (src/state.rs `merge_tags` / `MAX_TAGS_PER_RESOURCE`) must refuse a merge whose RESULT exceeds 50 user tags, with the recorded ValidationException sentence.
  Traces: tag-resource-tag-count-bound#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 (120 steps, 104 passed, 16 mismatched):

1. route53profiles-tag-resource-tag-value-length-bound#task#2 (TagResource), expected 400 / actual 400:
   $.message: value_mismatch — expected "1 validation error detected: Value '{owner=vvvv…vvw, empty=}' at 'addedTags' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0]", got "1 validation error detected: Value 'vvvv…vvv... [257 bytes]' at 'tags.owner' failed to satisfy constraint: Member must have length less than or equal to 256"
   $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException'). Cluster also covers tag-resource-tag-count-bound#task#6.

2. route53profiles-create-profile-tag-value-length-bound#task#1 (CreateProfile), 400/400:
   $.message: value_mismatch — expected "1 validation error detected: Value 'qqqq… (257 q's in full)' at 'tags.1.member.value' failed to satisfy constraint: Member must have length less than or equal to 256", got the same sentence with the value rendered "qqqq…qqq... [257 bytes]".

3. route53profiles-associate-profile-tag-count-bound#task#1 (AssociateProfile), 400/400: $.message value_mismatch — expected "1 validation error detected: Value '[Tag(key=key-000, value=val), Tag(key=key-001, value=val), … ]' at … failed to satisfy constraint: …" (the whole 200+ element list rendered, far past 256 bytes). Cluster also covers route53profiles-associate-profile-tag-value-length-bound#task#1.

4. route53profiles-untag-resource-tag-keys-count-bound#task#2 (UntagResource), 400/400: $.message value_mismatch — expected "1 validation error detected: Value '[dropped-tag, absent-key-000, absent-key-001, … ]' …" (the whole key list rendered), plus $headers.x-amzn-errortype.

5. tag-resource-tag-count-bound#task#2 (TagResource): status expected 400, got 204; body expected {'message': 'The resultant tag set must not have more than 50 user tags.'}, got {} (empty_body); $headers.x-amzn-errortype missing.

Model: TagMap @length 0..200 (key TagKey 1..128, value TagValue 0..256), TagList/TagKeyList @length 0..200, Tag$Value → TagValue 0..256; TagResource/UntagResource model ValidationException (HTTP 400) and success 204. Code: vendor/smithy-schema-server/src/constraints.rs:401-427 (MAX_ECHOED_VALUE = 256 and the "... [N bytes]" elision); services/service-com-amazonaws-route53profiles-route53profiles/src/state.rs:890-909 (merge_tags), :927-933 (MAX_TAGS_PER_RESOURCE = 200), :1011-1025 (tag_limit_exceeded wording); src/ops/tag_resource.rs:175-183 (the ceiling call site).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay fixture `route53profiles-tag-resource-tag-value-length-bound`, step `task#2`: TagResource on a Profile ARN with a tag map holding a 257-character value (and an empty-valued key). Compare $.message: AWS blames 'addedTags' with the full map rendered and the paired map-value constraint; the emulator blames 'tags.<key>' with the value elided at 256 bytes.
3. Replay `route53profiles-create-profile-tag-value-length-bound#task#1` (CreateProfile, one 257-character tag value) — the echoed value comes back as a 256-byte prefix plus `... [257 bytes]`.
4. Replay `route53profiles-associate-profile-tag-count-bound#task#1` and `route53profiles-untag-resource-tag-keys-count-bound#task#2` — the rendered collection value diverges from the recorded, unelided rendering.
5. Replay `tag-resource-tag-count-bound#task#2`: TagResource adding enough tags to take the resource past 50 user tags → emulator answers 204 with an empty body; AWS answers 400 {"message": "The resultant tag set must not have more than 50 user tags."}.
