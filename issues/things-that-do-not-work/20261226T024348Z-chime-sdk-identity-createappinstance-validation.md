Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: e0047f8cb68f620cfd9c79705e7c384a4c831529

# Create-time `Tags` bypass the reserved `aws:` tag-key refusal that TagResource applies

_Filed: 2026-12-26T02:43:48Z_
_Operation: CreateAppInstance | Class: validation_

> _Note: this issue was identified against the code base at commit `e0047f8cb68f620cfd9c79705e7c384a4c831529`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The three creates of this service that carry `Tags` (`CreateAppInstance`, `CreateAppInstanceUser`, `CreateAppInstanceBot`) write the caller's pairs into the SAME shared Chime tag directory that `TagResource` writes to, through the same crate helpers (`create_time_tag_pairs` -> `publish_created_resource` -> `write_tags`), but none of them asks `::service_common::chime_tags::mutates_a_system_tag` first. `TagResource` refuses such a request as a whole before the directory is touched. The result is that a key in the reserved `aws:` namespace is rejected on the tagging route yet accepted and persisted on the create route, and `ListTagsForResource` then reports it — the same directory ends up holding a system tag the service's own tagging route says an end user may not write. The check belongs with the one place the create-time list is resolved (crate::state::tagging_arn::create_time_tag_pairs), which all three creates already go through; no comment, test or doc in the crate justifies the divergence.

## Evidence

The crate's own statement that the creates and the tagging call are ONE write path:

* services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state/tagging_arn.rs:28-31 — "//! What a tag WRITE APPLIES is stated here once for the same reason ([`persisted_tag_pairs`]):\n//! the tagging call and every create that carries `Tags` hand the pairs to the one shared\n//! directory …"

The handler that enforces the rule:

* src/ops/tag_resource.rs:234-251 — "// The reserved tag-key namespace is the platform's own: a call that would write a key\n// in it is refused as a WHOLE — before the directory is touched — so an ordinary key sent\n// in the same list is not applied either." + `if ::service_common::chime_tags::mutates_a_system_tag(...) { … }`

The handlers that skip it while claiming to store the same way:

* src/ops/create_app_instance.rs:186-191 — "// The pairs this create APPLIES … a key the list repeats keeps the value\n// the request names LAST for it, exactly as `TagResource` stores it …\n        let tags = crate::state::create_time_tag_pairs(input.tags);" then `crate::state::publish_created_resource(&tag_directory, &arn, tags, …)` at create_app_instance.rs:289-303 — no key check in between.
* src/ops/create_app_instance_user.rs:194-199 and :351-360 — identical pattern.
* src/ops/create_app_instance_bot.rs:188-193 and :331-340 — identical pattern.
* A grep for `mutates_a_system_tag` over this crate matches exactly one line: src/ops/tag_resource.rs:239.

The rule's own text makes clear it is about the keys a CALLER supplies on any write, not about one route:

* services/common/src/chime_tags.rs:92-94 — "/// Not a constraint of any Chime model — every family model declares `TagKey` as a plain\n/// bounded string — but the account-wide tagging rule every AWS service enforces on the keys\n/// a caller supplies, so it is stated once for the family here rather than per member."
* services/common/src/chime_tags.rs:118-119 — "/// Whether `keys` asks for a SYSTEM tag to be written or removed, so the whole request is\n/// refused with [`SYSTEM_TAG_MUTATION_REFUSED`] before anything is written."

Neither the directory nor the framework filters the key: `ChimeTagDirectory::tag_within` (services/common/src/chime_tags.rs:407-427) merges whatever pairs it is handed, and `TagKey` carries no `@pattern` that would refuse the prefix at the boundary.

Test coverage: tests/all/reserved_tag_keys.rs sends reserved keys only to `"/tags?operation=tag-resource"` (reserved_tag_keys.rs:47-53); the create-time `Tags` member is exercised in src/ops/list_tags_for_resource.rs tests (`created_with`, lines 337-446) and src/ops/create_app_instance.rs tests (line 446) only with ordinary keys, so nothing pins the create path either way.

## Steps to Reproduce

1. POST /app-instances with {"Name":"reserved-create","ClientRequestToken":"tok-1","Tags":[{"Key":"aws:costcenter","Value":"x"}]}
2. Expected (by the rule src/ops/tag_resource.rs:239-250 applies to the same directory): 400 BadRequestException / "Caller is an end user and not allowed to mutate system tags", nothing created and nothing written
3. Actual: 201, and GET /tags?arn=<AppInstanceArn> reports {"Key":"aws:costcenter","Value":"x"}
4. POST /tags?operation=tag-resource with the same ARN and the same key — 400 with the system-tag sentence, demonstrating the two write paths of this service disagree
5. Repeat with POST /app-instance-users and POST /app-instance-bots carrying the same `Tags` member for the identical result
