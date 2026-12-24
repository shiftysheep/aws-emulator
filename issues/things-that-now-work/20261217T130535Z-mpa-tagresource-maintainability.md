Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 776c1df7ba92e6cc312486b44b3b48dcf6b5af8a

# The taggable-resource-kind inventory is written twice — resource_tags_mut is the "second inventory" records_resource's own doc says does not exist

_Filed: 2026-12-17T13:05:35Z_
_Operation: TagResource | Class: maintainability_

> _Note: this issue was identified against the code base at commit `776c1df7ba92e6cc312486b44b3b48dcf6b5af8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` states, in two places, that there is exactly ONE resolver deciding which resource kinds this service records under a `ResourceArn`, and that every ARN-addressed operation (the tagging family and the resource-policy family) picks a new kind up from that one function with no second list to keep in step.

That is true of the three READS: `ListTagsForResource` calls `resource_tags`, and `ListResourcePolicies` / `GetResourcePolicy` call `records_resource`, which is literally `self.resource_tags(arn).is_some()`.

It is NOT true of the two WRITES. `TagResource` and `UntagResource` resolve the resource through `resource_tags_mut`, which re-implements the kind inventory — the same two kinds, in the same order, with the same fallthrough — rather than deriving it from `resource_tags`. Its doc even asserts the opposite of what its body does ("Same resolution as `resource_tags`"), so the duplication is invisible at the call sites.

The two copies can drift: adding a third taggable resource kind to `resource_tags` makes `ListTagsForResource`, `ListResourcePolicies` and `GetResourcePolicy` find it while `TagResource` and `UntagResource` keep answering 404 for it, which is exactly the divergence `records_resource`'s doc promises cannot happen. Nothing holds the two in step — the suite that exists for this rule, `tests/all/arn_addressed_resource_inventory.rs`, exercises only the three read paths and never `TagResource` or `UntagResource`.

There is NO behavioural divergence today (both copies list `approval_teams` then `identity_sources`), so a fix must leave every response and every existing test unchanged: it only has to make the mutable resolution derive its kind list from the one place the immutable one states it.

## Evidence

The crate's claim that there is only one inventory — services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:3739-3753:
```
    /// Whether this store records a RESOURCE under `arn`.
    ///
    /// The one place an operation addressing a resource by ARN decides whether it
    /// exists, so the tagging and the resource-policy operations agree on it. Every
    /// resource this service stores is taggable, so the decision IS the tag resolution
    /// ([`ComAmazonawsMpaAwsfluffycoreserviceState::resource_tags`]): whatever resource
    /// kinds that one resolver holds — the approval team and the identity source — are
    /// exactly the ones an ARN-addressed operation finds, and an ARN naming anything else
    /// names no resource. A resource kind added to that resolver is therefore picked up
    /// by every operation that resolves a resource ARN without a second inventory to keep
    /// in step.
    #[must_use]
    pub fn records_resource(&self, arn: &str) -> bool {
        self.resource_tags(arn).is_some()
    }
```
and state.rs:3724-3730, which names `TagResource` as one of the two operations reading it:
```
    /// The one place a tagging operation resolves a resource ARN, so `TagResource` and
    /// `ListTagsForResource` agree on which resources exist and read the same map. The
    /// resources this service stores are the approval team and the identity source, so
    /// an ARN naming anything else is not found; when another resource is added here,
    /// both operations pick it up from this one function — and so does every other
    /// ARN-addressed operation, whose existence decision is this resolution
```
COPY 1 — state.rs:3732-3737:
```
    pub fn resource_tags(&self, arn: &str) -> Option<&BTreeMap<String, String>> {
        if let Some(team) = self.team(arn) {
            return Some(&team.tags);
        }
        self.identity_source(arn).map(|source| &source.tags)
    }
```
COPY 2 — the second inventory, state.rs:3755-3763:
```
    /// The tags of the resource `arn` names, for update. Same resolution as
    /// [`ComAmazonawsMpaAwsfluffycoreserviceState::resource_tags`].
    pub fn resource_tags_mut(&mut self, arn: &str) -> Option<&mut BTreeMap<String, String>> {
        if self.approval_teams.contains_key(arn) {
            return self.team_mut(arn).map(|team| &mut team.tags);
        }
        self.identity_source_mut(arn)
            .map(|source| &mut source.tags)
    }
```
The two write paths that go through COPY 2 rather than COPY 1 — services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/tag_resource.rs:209:
```
        let Some(tags) = state.resource_tags_mut(&input.resource_arn) else {
```
and services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/untag_resource.rs:192:
```
        let Some(tags) = state.resource_tags_mut(&input.resource_arn) else {
```
against the read that goes through COPY 1 — services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/list_tags_for_resource.rs:195:
```
        let Some(tags) = state.resource_tags(&input.resource_arn) else {
```
Test coverage: services/service-com-amazonaws-mpa-awsfluffycoreservice/tests/all/arn_addressed_resource_inventory.rs:3-5 states it is the suite for this very rule —
```
//! End-to-end tests for the ONE existence decision every operation that addresses a
//! resource by `ResourceArn` shares — the tagging reads and the resource-policy reads
//! alike.
```
and its three tests call only `list_tags` (line 61), `list_resource_policies` (line 68) and `get_resource_policy` (imported line 40); neither `TagResource` nor `UntagResource` appears in the file, so no test pins COPY 2 against COPY 1. `tests/all/resource_tags.rs` and `tests/all/tag_write_rule_order.rs` exercise the write paths against the two kinds that exist today, and both copies agree on those, so both suites pass unchanged either way.

## Steps to Reproduce

1. Read services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:3739-3753 and note the claim that a resource kind added to `resource_tags` is 'picked up by every operation that resolves a resource ARN without a second inventory to keep in step'.
2. Read state.rs:3732-3737 (`resource_tags`) and state.rs:3757-3763 (`resource_tags_mut`) and note that the kind inventory — approval team first, identity source second — is written out in both, and that `resource_tags_mut` does not call `resource_tags`.
3. Grep the handlers for the two resolvers: `ops/list_tags_for_resource.rs:195` uses `resource_tags`, while `ops/tag_resource.rs:209` and `ops/untag_resource.rs:192` use `resource_tags_mut`, so the operations named in `resource_tags`' own doc as agreeing read two different inventories.
4. Add a hypothetical third taggable resource kind to `resource_tags` only: `ListTagsForResource`, `ListResourcePolicies` and `GetResourcePolicy` (all routed through `records_resource`) begin finding it, while `TagResource` and `UntagResource` keep answering `ResourceNotFoundException` for it.
5. Grep tests/all/arn_addressed_resource_inventory.rs for `TagResource` / `UntagResource`: there is no occurrence, so the suite written for this exact rule cannot catch the drift.
