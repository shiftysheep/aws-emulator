Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: e0047f8cb68f620cfd9c79705e7c384a4c831529

# UntagResource does not refuse removal of reserved `aws:` tag keys

_Filed: 2026-12-26T02:43:48Z_
_Operation: UntagResource | Class: validation_

> _Note: this issue was identified against the code base at commit `e0047f8cb68f620cfd9c79705e7c384a4c831529`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`TagResource` in this crate refuses, as a whole and before the directory is touched, any request whose `Tags` name a key in the reserved `aws:` namespace, using the family's one statement of that rule (`::service_common::chime_tags::mutates_a_system_tag`). `UntagResource`, the sibling handler in the same crate serving the other half of the same shared `/tags` route, never asks that question: it goes from the shared `tagging_arn_refusal` verdict straight to `tags.untag(...)` and answers 204 for `TagKeys` such as `["aws:costcenter"]`. The helper the sibling calls is documented as covering removal, not only writing, so one of the two mutating tagging routes of this service enforces the rule and the other does not — an end user can strip a platform tag key through this emulator even though the identical key cannot be written through TagResource.

## Evidence

The rule's own statement, which explicitly covers removal:

* services/common/src/chime_tags.rs:89-90 — "/// The tag-key PREFIX reserved for the tags the platform itself sets on a resource, which\n/// no end user writes or removes: a key carrying it names a SYSTEM tag."
* services/common/src/chime_tags.rs:118-119 — "/// Whether `keys` asks for a SYSTEM tag to be written or removed, so the whole request is\n/// refused with [`SYSTEM_TAG_MUTATION_REFUSED`] before anything is written."

The sibling handler in THIS crate that applies it:

* services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/tag_resource.rs:234-251 — "// The reserved tag-key namespace is the platform's own: a call that would write a key\n// in it is refused as a WHOLE — before the directory is touched …" followed by `if ::service_common::chime_tags::mutates_a_system_tag(input.tags.iter().map(|tag| tag.key.as_str())) { … BadRequestException { code: Some("BadRequest"), message: Some(SYSTEM_TAG_MUTATION_REFUSED…) } }`

The handler that skips it:

* services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/untag_resource.rs:225-230 — "// Untagging is stated by what the resource carries AFTERWARDS: a key the\n// resource does not have is nothing to remove …\n        tags.untag(&input.resource_arn, &input.tag_keys);\n\n        Ok(UntagResourceOutput)" — no `mutates_a_system_tag` call anywhere in the file (grep for `mutates_a_system_tag` in this crate matches only `src/ops/tag_resource.rs:239`).

The shared directory does not make up for it either: `ChimeTagDirectory::untag` (services/common/src/chime_tags.rs:435-446) removes whatever keys it is handed and filters nothing.

Test coverage: tests/all/reserved_tag_keys.rs exercises only the tag route — its one helper posts to `"/tags?operation=tag-resource"` (reserved_tag_keys.rs:47-53) and the rule it states in its header is scoped to "a `TagResource` call" (reserved_tag_keys.rs:11). No test in the crate sends a reserved key to `?operation=untag-resource`, so this path is unpinned.

## Steps to Reproduce

1. POST /app-instances with {"Name":"reserved","ClientRequestToken":"tok-1"} and note the returned AppInstanceArn
2. POST /tags?operation=tag-resource with {"ResourceARN":<arn>,"Tags":[{"Key":"aws:costcenter","Value":"x"}]} — refused 400 BadRequestException / "Caller is an end user and not allowed to mutate system tags" (tag_resource.rs:239-250)
3. POST /tags?operation=untag-resource with {"ResourceARN":<arn>,"TagKeys":["aws:costcenter"]}
4. Expected (by the rule the sibling handler enforces and `mutates_a_system_tag` documents for keys "written or removed"): 400 BadRequestException with the same sentence, nothing changed
5. Actual: 204 — the removal is admitted and `ChimeTagDirectory::untag` drops the key if the resource carries one
