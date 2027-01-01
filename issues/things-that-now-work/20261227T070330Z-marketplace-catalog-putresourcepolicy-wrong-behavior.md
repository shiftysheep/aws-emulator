Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Commit: 4671659c23d23fbc0d82a00eaa9fbfc3ef62577a

# PutResourcePolicy treats absence from the store as proof the ARN names no resource, which the helper it calls, the sibling handler and the suite header all say it is not

_Filed: 2026-12-27T07:03:30Z_
_Operation: PutResourcePolicy | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `4671659c23d23fbc0d82a00eaa9fbfc3ef62577a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The resource-policy surface of this crate states one rule in three places: a resource ARN of this catalog is refused 404 only when the catalog holds a CONTRADICTING record under that id (another resource kind, or another entity type), and an id the catalog holds no record of at all is still served, because the records are only the resources this emulator's own run created.

`GetResourcePolicy` and `DeleteResourcePolicy` implement exactly that: they resolve `store.policy_key_for(&resource)` and refuse only when it answers `None`. `PutResourcePolicy` resolves the same key through the same helper and then adds a SECOND gate, `if !store.holds_resource(&resource)`, which refuses with 404 precisely the case the helper's own documentation says is not evidence of absence. So one of the three operations answers 404 for an ARN its two siblings answer 200 for, and the crate's own statement of the rule no longer describes the code beneath it.

The divergence is also baked into the test suite, whose module header declares the rule for all three operations while the body of the same file asserts the opposite for one of them — so a reader of this crate cannot tell from its own text which of the two is intended. Either the three statements of the rule or the extra gate has to move; the defect is that they disagree.

## Evidence

The rule, stated on the helper all three handlers call —
`services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:2622-2630` (doc of `policy_key_for`):
  "A policy is recorded per resource in [`Self::resource_policies`] rather than on this catalog's own record of the resource, and the records here are only the resources this emulator's own change sets created — an account's catalog holds entities no change set of this run created — so absence from them is not evidence that an ARN names no resource. What IS such evidence: an id this catalog holds a record of under a DIFFERENT resource kind or entity type"

The same rule in the sibling handler —
`services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/delete_resource_policy.rs:165-171`:
  "... the catalog's own record of a resource is NOT what a policy is attached to, so an id no change set of this emulator created is not an ARN to refuse."
and its code refuses on `policy_key_for` alone (`delete_resource_policy.rs:172-177`), as `get_resource_policy.rs:175-180` does.

The code that contradicts it —
`services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/put_resource_policy.rs:197-202`:
```
        if !store.holds_resource(&resource) {
            return Err(PutResourcePolicyErrorModeled::ResourceNotFoundException(
                crate::state::resource_not_found(&resource),
            )
            .into());
        }
```
(`holds_resource` is `self.held_record(resource).is_some()` — `src/state/held_record.rs:91-93` — i.e. exactly "absence from the store".)

The suite that states the rule and then contradicts it in its own body —
`services/service-com-amazonaws-marketplacecatalog-awsmpseymour/tests/all/resource_policy_held_kind_contradiction.rs:16-18` (module header):
  "An id the catalog holds NO record of contradicts nothing — these records are the resources this run created, not every resource an account holds — so it is still served, whatever form that id has."
`...:584-588` (doc of the second test):
  "The ids the catalog holds NO record of contradict nothing, so every resource-policy operation still serves them whatever form the id has"
yet `...:651-653` and `...:672-681` require the opposite of one of them:
```
        // An attach writes state, so it is served only for a resource this catalog really
        // holds; the report and the clear are served for either.
...
            assert_eq!(
                (attached.status, attached.error_code()),
                (404, "ResourceNotFoundException"),
                "case {case:?}: attaching to an entity this catalog does not hold must be \
                 refused 404 ResourceNotFoundException, ..."
```

Test coverage: `tests/all/resource_policy_held_kind_contradiction.rs` (both tests above), `tests/all/resource_policy_lifecycle.rs`, `tests/all/resource_policy_reads.rs`, `tests/all/resource_policy_entity_only.rs`.

## Steps to Reproduce

1. Start the emulator with only this service mounted (as `tests/all/resource_policy_held_kind_contradiction.rs::emulator` does).
2. Build a resource ARN for an entity id the catalog holds no record of, e.g. `arn:aws:aws-marketplace:eu-west-1:000000000000:AWSMarketplace/AmiProduct/prod-b2c3d4e5f6g7h` (the row `an AmiProduct id nothing created` in that test).
3. `GET /GetResourcePolicy?resourceArn=<arn>` — answered 200 with `Policy` = `{}` (served, per the stated rule).
4. `DELETE /DeleteResourcePolicy?resourceArn=<arn>` — answered 200 with an empty document (served, per the stated rule).
5. `POST /PutResourcePolicy` with `{"ResourceArn":"<arn>","Policy":"{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\"Principal\":\"*\",\"Action\":\"aws-marketplace:DescribeEntity\"}]}"}` — answered 404 `ResourceNotFoundException`, the case `state.rs:2626` says is "not evidence that an ARN names no resource" and the suite header says "is still served".
6. Read `src/state.rs:2622-2630`, `src/ops/delete_resource_policy.rs:165-171` and `tests/all/resource_policy_held_kind_contradiction.rs:16-18` beside `src/ops/put_resource_policy.rs:197-202`: the rule and the code disagree.
