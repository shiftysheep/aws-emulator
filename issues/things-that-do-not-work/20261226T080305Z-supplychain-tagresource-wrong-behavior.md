Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: d695f3e7c669b72c475d4b6d70e29f86ded1191c

# The IAM tagging-gate module's census names two of the three operations that take its decision, omitting UntagResource — contradicted by its own test and by untag_resource.rs

_Filed: 2026-12-26T08:03:05Z_
_Operation: TagResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d695f3e7c669b72c475d4b6d70e29f86ded1191c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/service/authorization.rs` is the single home of the IAM decision every tagging call of this service takes, and its module header states WHICH operations take it: `TagResource` and `ListTagsForResource`. Three handlers of this crate actually call `crate::service::authorization::refusal` — `TagResource`, `ListTagsForResource` and `UntagResource` — and the module's own unit test enumerates all three. The census in the header is therefore one operation short of the surface the module governs.

This matters for the same reason the crate states each rule in exactly one place: a reader checking whether the tag REMOVAL path is IAM-decided is told by the governing module that it is not one of the operations the decision covers, while `untag_resource.rs` both calls the gate and claims in its own comment to be asking "the same gate, in the same order, as the tag write and the tag read". The two sides of the crate disagree about the size of the surface the gate covers, so a later edit that trims the gate to the operations the header lists would silently drop IAM enforcement from `UntagResource` without failing the header's own statement.

## Evidence

The census, naming two operations:

services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/service/authorization.rs:3-4
```
//! Whether IAM lets the CALLING principal perform a tagging action of this service — the
//! decision `TagResource` and `ListTagsForResource` take before they touch a tag.
```

The third caller, in the same crate:

services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/ops/untag_resource.rs:154-162
```
        // IAM decides the call BEFORE anything is read or written, and against the ARN the
        // REQUEST carried — the same gate, in the same order, as the tag write and the tag
        // read, so a refused call tells an unauthorized caller nothing about the resource.
        if let Some(refusal) = crate::service::authorization::refusal(
            &*self.engine,
            ctx,
            Self::NAME,
```

And the module's OWN test, which counts three:

services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/service/authorization.rs:280
```
        for operation in ["TagResource", "ListTagsForResource", "UntagResource"] {
```

For comparison, the mount point words the same surface without a count — `src/service.rs:53-54`: "the authorization decision the tag operations take before they touch a tag".

Test coverage of the omitted operation's gate: `tests/all/resource_tagging.rs:1143` (`untag_as(ACCOUNT_KEY_ID, ...)`) and `tests/all/tag_writes_are_bounded_and_iam_decided.rs:478` (the `tagKeys=` removal row) both drive `UntagResource` through this decision.

## Steps to Reproduce

1. Read services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/service/authorization.rs:3-4 — the module says the decision is the one `TagResource` and `ListTagsForResource` take.
2. Grep the crate for `crate::service::authorization::refusal` — three handlers call it: tag_resource.rs:160, untag_resource.rs:157, list_tags_for_resource.rs:156.
3. Read the same module's test at authorization.rs:275-293 — it iterates `["TagResource", "ListTagsForResource", "UntagResource"]`, three operations.
4. Observe that the header's enumeration of the operations it governs is one short of both the handler set and its own test table.
