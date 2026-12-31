Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: 1baede1a3f500f34068e22398cc2f77be2dff9d0

# CreateAppInstanceUser stores reserved `aws:` tag keys from its create-time `Tags`, bypassing the refusal TagResource applies

_Filed: 2026-12-30T18:43:50Z_
_Operation: CreateAppInstanceUser | Class: validation_

> _Note: this issue was identified against the code base at commit `1baede1a3f500f34068e22398cc2f77be2dff9d0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateAppInstanceUser` resolves its `Tags` through the crate's shared `create_time_tag_pairs` and writes them into the family's shared tag directory via `publish_created_resource`, with no check for keys in the reserved `aws:` namespace — the check the crate's own `TagResource` handler makes of the same member before any write. A user created with `Tags: [{"Key":"aws:..."}]` therefore persists a key the tagging route refuses, and the handler's own comment asserts the create stores the list the way `TagResource` stores it.

## Evidence

The unchecked create-time write — services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/create_app_instance_user.rs:194-199:
```
        // The pairs this create APPLIES, through the one statement of the create-time `Tags`
        // rule every create of this service that carries the member goes through
        // ([`crate::state::create_time_tag_pairs`]): a key the list repeats keeps the value
        // the request names LAST for it, exactly as `TagResource` stores it, and the result
        // is in key order.
        let tags = crate::state::create_time_tag_pairs(input.tags);
```
followed by create_app_instance_user.rs:373-382 (`crate::state::publish_created_resource(&tag_directory, &arn, tags, ...)`).

The check the sibling tagging handler in the same crate makes — .../src/ops/tag_resource.rs:239-247:
```
        if ::service_common::chime_tags::mutates_a_system_tag(
            input.tags.iter().map(|tag| tag.key.as_str()),
        ) {
```
The shared helper's documented scope — services/common/src/chime_tags.rs:143-144: "Whether `keys` asks for a SYSTEM tag to be written or removed, so the whole request is refused with [`SYSTEM_TAG_MUTATION_REFUSED`] before anything is written."

Test coverage: `tests/all/create_time_tags.rs` (RULE at line 5: "a create that carries `Tags` persists them in the family's shared ...") has no reserved-key row; `tests/all/reserved_tag_keys.rs` covers `TagResource` only.

## Steps to Reproduce

1. POST /app-instances to mint an AppInstance.
2. POST /app-instance-users with {"AppInstanceArn":<arn>,"AppInstanceUserId":"u1","Name":"u1","ClientRequestToken":"tok-u1","Tags":[{"Key":"aws:owner","Value":"platform"}]}.
3. Observe 201 and the user ARN.
4. GET /tags?arn=<user arn> and observe `aws:owner` stored, where POST /tags?operation=tag-resource with the same pair answers 400 "Caller is an end user and not allowed to mutate system tags".
