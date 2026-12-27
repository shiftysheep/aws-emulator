Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: 79a5563cacfb01edb44f836cee5e8610cec9de4e

# UntagResource skips the reserved `aws:` tag-key rule its own helper's doc says covers removal, so one key is refused on write and accepted on remove

_Filed: 2026-12-26T18:14:00Z_
_Operation: UntagResource | Class: validation_

> _Note: this issue was identified against the code base at commit `79a5563cacfb01edb44f836cee5e8610cec9de4e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate keeps the prose-only AWS tag-key rule in one predicate, `crate::state::is_reserved_tag_key`, and that predicate's own documentation states it guards BOTH directions: "the keys AWS assigns itself and a client may not write ([`validate_tag_pair`]) or remove". The crate's module doc states the same thing ("they live in the reserved key namespace ([`is_reserved_tag_key`]), so a client can neither write nor remove one"), and `validate_tag_pair`'s own doc states the rule's scope as "whichever member targets the `TagKey` and `TagValue` shapes" — which is why the crate went on to apply it to a SECOND member outside `Tags` (`VmwareToAwsTagMapping$AwsTagKey`, through `validate_tag_mappings`, "so a pair this service would refuse as a resource tag is refused here too").

`UntagResourceInput$TagKeys` is a list whose element targets that very `com.amazonaws.backupgateway#TagKey` shape, yet it is the one member carrying a `TagKey` that no path consults the predicate for. `grep -rn 'is_reserved_tag_key' src/` returns exactly one caller — inside `validate_tag_pair` — so the "or remove" half of the predicate's contract has no implementation at all. The `UntagResource` handler goes straight from the ARN gate to `remove_resource_tags`, which removes by key and nothing else.

The result is that one and the same key is answered two incompatible ways by the two halves of the tagging surface: `TagResource` with `Tags: [{"Key": "aws:createdBy", ...}]` is refused 400 `ValidationException` with the crate's reserved-prefix clause, while `UntagResource` with `TagKeys: ["aws:createdBy"]` is answered 200 — a success that reports the resource ARN back while the `aws:createdBy` tag the record reports is still there on the very next `ListTagsForResource`. A client is told its removal of an AWS-assigned key succeeded when the service neither can nor does remove it, where the sibling write door states plainly that this namespace is not the client's to touch.

The fix is to run the reserved-key half of the rule over `TagKeys` before the store is consulted, the way `TagResource` runs `validate_tags` before its own ARN gate, so the one condition has one answer whichever tag door the key arrives at.

## Evidence

The predicate whose doc claims removal is guarded — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:1127-1135`:
```
/// Whether `key` lies in the reserved [`RESERVED_TAG_KEY_PREFIX`] namespace — the keys AWS
/// assigns itself and a client may not write ([`validate_tag_pair`]) or remove.
///
/// Matched case-insensitively, as the reservation is, so the one rule covers every
/// spelling of the prefix.
pub fn is_reserved_tag_key(key: &str) -> bool {
    key.to_ascii_lowercase()
        .starts_with(RESERVED_TAG_KEY_PREFIX)
}
```

The module doc stating the same two-way rule — `src/state.rs:180-183`:
```
//! tag read reports them AHEAD of the client's tags ([`reported_tags`]); they live in the
//! reserved key namespace ([`is_reserved_tag_key`]), so a client can neither write nor
//! remove one, and the client's own tags stay the map the tagging operations merge into
//! and remove from.
```

The rule's stated SCOPE — `src/state.rs:3442-3452` (`validate_tag_pair`):
```
/// Two rules, both from the model's docs rather than its traits — so the boundary
/// validator cannot have refused them already, whichever member targets the `TagKey` and
/// `TagValue` shapes:
///
/// * a tag key "can't start with `aws:`" (that prefix is reserved for AWS-generated
///   tags), which `TagKey`'s `@pattern` allows;
```

The crate already applying that scope to a member outside `Tags` — `src/state.rs:3493-3500` (`validate_tag_mappings`):
```
/// Check the AWS tag pairs a request's `VmwareToAwsTagMappings` carries, by the same
/// rules as every other AWS tag pair this service persists ([`validate_tag_pair`]).
///
/// `VmwareToAwsTagMapping$AwsTagKey` and `$AwsTagValue` target the very `TagKey` and
/// `TagValue` shapes `Tag$Key` and `Tag$Value` do, so a pair this service would refuse as
/// a resource tag is refused here too.
```

The model putting `TagKeys` inside that scope — `smithy_query(query="shape",shape="TagKeys,Tag")`:
```
"TagKeys": {"shape_id": "com.amazonaws.backupgateway#TagKeys", "type": "list",
            "member": {"target": "TagKey", "length": {"min": 1, "max": 128}, ...}}
"Tag": {... "Key": {"target": "TagKey", ... "doc": "<p>The key part of a tag's key-value pair. The key can't start with <code>aws:</code>.</p>"} ...}
```

The sibling write door that DOES apply it — `src/ops/tag_resource.rs:198-203`:
```
        crate::state::validate_tags(&input.tags).map_err(|message| {
            crate::state::uncoded_validation_refusal(
                message,
                TagResourceErrorModeled::ValidationException,
            )
        })?;
```

The removal door, which applies nothing — `src/ops/untag_resource.rs:174-223` (whole handler body; the first statement is the ARN gate, there is no tag-key rule above it):
```
    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        ...
        let kind = crate::state::resolve_resource_arn(
            &input.resource_arn,
            crate::state::MintedResource::EVERY_KIND,
            ctx.parts(),
            UntagResourceErrorModeled::ValidationException,
        )?;
        ...
        let removed = state.remove_resource_tags(
            &input.resource_arn,
            &input.tag_keys,
            ::std::time::SystemTime::now(),
        );
```

and the store method it calls — `src/state.rs:3079-3092`:
```
    pub fn remove_resource_tags(
        &mut self,
        arn: &str,
        keys: &[String],
        now: SystemTime,
    ) -> Option<String> {
        let (resource_arn, tags) = self.taggable_mut(arn, now)?;
        for key in keys {
            tags.remove(key);
        }
```

Test coverage: neither side of the removal case is pinned. `grep -n 'reserved\|aws:' tests/all/resource_untagging.rs` matches only an ARN format string (`tests/all/resource_untagging.rs:39`), and the suite that does span the reserved-prefix rule scopes itself to key/VALUE pairs only — `tests/all/aws_tag_rules_span_every_tag_pair.rs:3-5`:
```
//! End-to-end tests for the two tag rules this model states only in prose, over EVERY
//! member that carries an Amazon Web Services tag key/value pair — a resource's `Tags`
//! and a hypervisor property mapping's `AwsTagKey`/`AwsTagValue`.
```
so the one member that carries a bare `TagKey` is covered by no case in the crate.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:1127-1128` and read the predicate's contract: these are "the keys AWS assigns itself and a client may not write ([`validate_tag_pair`]) or remove".
2. Run `grep -rn 'is_reserved_tag_key' services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/` — exactly one caller, `src/state.rs:3462` inside `validate_tag_pair`, so nothing consults it for a removal.
3. Read `src/state.rs:3442-3452`: the rule's scope is "whichever member targets the `TagKey` and `TagValue` shapes", and `src/state.rs:3493-3500` shows the crate honouring that scope for `VmwareToAwsTagMapping$AwsTagKey`.
4. Ask the model which shape `UntagResourceInput$TagKeys` elements target: `smithy_query(query="shape",shape="TagKeys")` -> `{"member": {"target": "TagKey", ...}}`, the same shape `Tag$Key` targets, whose doc is "The key can't start with `aws:`".
5. Read `src/ops/untag_resource.rs:174-223`: the handler's first statement is `resolve_resource_arn`, followed by `remove_resource_tags`; no tag-key rule is applied, unlike `src/ops/tag_resource.rs:198-203`, which calls `validate_tags` before its own ARN gate.
6. Create a gateway, then send `TagResource` with `Tags: [{"Key": "aws:createdBy", "Value": "x"}]` for its ARN: refused 400 `ValidationException` with the reserved-prefix clause from `src/state.rs:3462-3470`.
7. Send `UntagResource` with the same ARN and `TagKeys: ["aws:createdBy"]`: answered 200 with the resource ARN echoed back, and a following `ListTagsForResource` still reports the `aws:createdBy` tag — the success claims a removal the service never performed.
