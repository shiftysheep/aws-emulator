Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: aa7fbc1ac6aac1b601d6f2e72fca374c93d44654

# The resource-existence inventory's census claims "every ARN-addressed operation" and "every resource this service stores is taggable", while four ARN-addressed handlers resolve existence elsewhere and two stored resource kinds are not in the inventory

_Filed: 2026-12-28T21:57:31Z_
_Operation: ListTagsForResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `aa7fbc1ac6aac1b601d6f2e72fca374c93d44654`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` states, in four places, that `recorded_resource_kind` / `resource_tags` / `records_resource` is THE existence decision of every operation of this service that addresses a resource by ARN, and that it is complete because "Every resource this service stores is taggable". Both halves of that census are contradicted by this same crate.

1. REACH. The true membership of that resolver is the five operations keyed by the model's bare `ResourceArn` member — the tagging family (`TagResource`, `UntagResource`, `ListTagsForResource`) and the resource-policy family (`GetResourcePolicy`, `ListResourcePolicies`) — which is exactly how the crate's own suite for the rule scopes it (`tests/all/arn_addressed_resource_inventory.rs:3-5`). But the docs say "an operation addressing a resource by ARN", "Every ARN-addressed operation of this service", "every other ARN-addressed operation, whose existence decision is this resolution" and "the one existence resolver every ARN-addressed operation of this service shares". This service has many more ARN-addressed operations, and none of them goes through the inventory: `GetApprovalTeam` decides existence with `state.team(..)`, `GetIdentitySource` with `state.identity_source(..)`, `ListPolicyVersions` with `state.policy(..)` and `GetSession`/`CancelSession` with `visible_session(..)` (which does not even answer 404). A maintainer adding a resource kind to the one inventory — the exact scenario those docs are written for, and the one the already-fixed duplication issue `20261217T130535Z-mpa-tagresource-maintainability` left this wording behind from — is told by the census that all of those operations pick the kind up, when none of them reads the inventory at all.

2. COMPLETENESS. `records_resource`'s doc justifies collapsing "does this resource exist" into "where does it keep its tags" with "Every resource this service stores is taggable". The store's own field docs say otherwise: `sessions` is "Every approval session, keyed by its ARN" and `policies` is the policy catalog "keyed by each policy's ARN" — two resource kinds this store records under an ARN that `RecordedResourceKind` does not list, so neither is taggable and neither is found by the resolver whose doc says the kinds it lists "are the kinds all of them find".

Nothing behavioural follows today (the tagging and resource-policy families agree, and a session ARN sent to the tag family correctly resolves to nothing), so the fix is to state the membership once and scope it to the member it really covers — the operations keyed by `ResourceArn`, as the suite already does — and to drop the "every resource this service stores is taggable" justification in favour of naming the two taggable kinds. Every response and every existing test stays unchanged.

## Evidence

Claim 1 — `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:3439-3443` (the enum's own doc):
```
/// Every ARN-addressed operation of this service — the tagging family and the
/// resource-policy family, reads and writes alike — resolves a resource by dispatching
/// EXHAUSTIVELY on this enum, so the kinds it lists are the kinds all of them find, and a
/// kind added here is a compile error until each resolver says where a resource of that
/// kind keeps what it is being asked for.
```

Claim 2 — `src/state.rs:3877-3880` (`resource_tags`):
```
    /// which ARNs name a resource, and neither can every other ARN-addressed operation,
    /// whose existence decision is this resolution
    /// ([`ComAmazonawsMpaAwsfluffycoreserviceState::records_resource`]).
```

Claim 3 — `src/state.rs:3891-3903` (`records_resource`), which also carries the taggability justification:
```
    /// Whether this store records a RESOURCE under `arn`.
    ///
    /// The one place an operation addressing a resource by ARN decides whether it
    /// exists, so the tagging and the resource-policy operations agree on it. Every
    /// resource this service stores is taggable, so the decision IS the tag resolution
    ...
    /// anything else names no resource. A resource kind added to that inventory is
    /// therefore picked up by every operation that resolves a resource ARN, reading or
    /// writing, without a second inventory to keep in step.
```

Claim 4 — `src/state.rs:4029-4031` (`resource_policies`):
```
    /// Whether a resource exists is decided by the one existence resolver every
    /// ARN-addressed operation of this service shares
    /// ([`ComAmazonawsMpaAwsfluffycoreserviceState::records_resource`]), so a resource
```

The inventory it all points at lists TWO kinds — `src/state.rs:3444-3450`:
```
enum RecordedResourceKind {
    /// The approval team this service's primary resource is ([`ApprovalTeam`]).
    ApprovalTeam,
    /// The identity source a team's approvers authenticate through ([`IdentitySource`]).
    IdentitySource,
}
```

The ARN-addressed handlers that decide existence WITHOUT it:
- `src/ops/get_approval_team.rs:218` — `let Some(team) = state.team(&input.arn).cloned() else {` → `resource_not_found()` (404)
- `src/ops/get_identity_source.rs:248` — `let Some(source) = state.identity_source(&input.identity_source_arn) else {` → 404
- `src/ops/list_policy_versions.rs:229` — `let Some(policy) = state.policy(&input.policy_arn) else {` → 404
- `src/ops/get_session.rs:247-249` — `state.visible_session(&input.session_arn).map_err(GetSessionErrorModeled::AccessDeniedException)?` → 403

The stored kinds the inventory omits, from the store's own field docs — `src/state.rs:3374-3389`:
```
    /// The policy catalog, keyed by each policy's ARN — the stable ordering
    /// `ListPolicies` pages over.
    ...
    pub policies: BTreeMap<String, CatalogPolicy>,
    ...
    /// Every approval session, keyed by its ARN. Each of the three operations that put a
    /// request to a team's approvers records one here through [`Self::start_session`] and
```

The crate's own suite for this rule scopes it to `ResourceArn` alone — `tests/all/arn_addressed_resource_inventory.rs:3-5`:
```
//! End-to-end tests for the ONE existence decision every operation that addresses a
//! resource by `ResourceArn` shares — the tagging reads and the resource-policy reads
//! alike.
```
Test coverage a fix must leave untouched: `tests/all/arn_addressed_resource_inventory.rs`, `tests/all/taggable_resource_inventory_writes.rs`, `tests/all/resource_tags.rs` and `tests/all/resource_arn_reads.rs` pin the 404/200 answers of the five `ResourceArn`-keyed operations; a documentation-only consolidation changes no response and no assertion.

## Steps to Reproduce

1. Read `src/state.rs:3439-3443`, `3877-3880`, `3891-3903` and `4029-4031`: four statements that the one kind inventory is the existence decision of "every ARN-addressed operation of this service", justified by "Every resource this service stores is taggable".
2. Read `src/state.rs:3444-3450`: the inventory lists exactly two kinds, the approval team and the identity source.
3. Grep the handlers for the resolver: `grep -rn 'records_resource\|resource_tags' src/ops/` returns only `tag_resource.rs:209`, `untag_resource.rs:192`, `list_tags_for_resource.rs:195`, `get_resource_policy.rs:230` and `list_resource_policies.rs` — the five operations keyed by `ResourceArn`, and nothing else.
4. Read `src/ops/get_approval_team.rs:218`, `src/ops/get_identity_source.rs:248`, `src/ops/list_policy_versions.rs:229` and `src/ops/get_session.rs:247`: four more operations that address a resource by ARN and decide its existence through their own map lookup, none of them through the inventory the census says they all share.
5. Read `src/state.rs:3374-3389`: the store records approval sessions and catalog policies under ARNs too, so "Every resource this service stores is taggable" is false and the inventory's "the kinds it lists are the kinds all of them find" covers only two of the four kinds the store holds.
6. Read `tests/all/arn_addressed_resource_inventory.rs:3-5`: the suite written for this rule scopes it to the operations keyed by `ResourceArn`, which is the membership the four docs overstate.
