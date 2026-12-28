Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: 7a373dd72ab6e7fd4b8ea50bc13f6bf486bb7c5d

# The unresolved-ARN rule's "Every caller" census omits the create/mount publication, which the sibling module says reads that very decision

_Filed: 2026-12-28T04:48:43Z_
_Operation: CreateAppInstance | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `7a373dd72ab6e7fd4b8ea50bc13f6bf486bb7c5d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state/unresolved_arn.rs` is the crate's single statement of which class and which `Code` an ARN this service holds no live resource under earns, and the doc on `classify_unresolved_arn` is its census of who reads it. It is an explicit universal — "Every caller of this rule" — and it names two groups: the operations addressed by an ARN of their own (`unresolved_refusal`) and the three generic tagging routes (`tagging_arn::tagging_arn_refusal`), with the publication half narrowed to one end of a resource's life: "which also PUBLISHES it on a delete".

There is a THIRD caller, and it publishes at the OTHER two ends. `tagging_arn::absent_resource_refusal` calls `classify_unresolved_arn(UnresolvedArn::NeverExisted, …)` directly, and it is what a CREATE publishes in the family's shared tag directory (`publish_created_resource` -> `publish_live_resource`, which all three creates of this service go through) and what the service publishes as it is MOUNTED (`publish_owned_resource_kinds` -> `publish_resource_kind`, from `EmulatedService::new`). The sibling module's own header states exactly that — it enumerates three publication directions (mount, create, delete) and says they read the class and the `Code` "from the crate's single statement of that decision ([`super::unresolved_arn::classify_unresolved_arn`])". So the two module headers of this crate disagree about who reads the rule: one says a create and the mount publish it, the other's exhaustive caller list attributes publication to the delete alone.

It is the census a reader consults before changing the class/code decision, and the caller it leaves out is the one whose verdict a SIBLING family member serves for this service's ARNs — the half the crate has already had to fix once (see the fixed issue `20261216T192548Z-chime-sdk-identity-createappinstance-wrong-behavior--r3`, creates never published the app-instance ARN space, and `20261224T123709Z-chime-sdk-identity-createappinstance-wrong-behavior--r4`, the kinds were not published at mount).

## Evidence

The census — services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state/unresolved_arn.rs:213-219:
```
/// Every caller of this rule — the operations addressed by an ARN of their own
/// ([`unresolved_refusal`]) and the three generic tagging routes
/// ([`super::tagging_arn::tagging_arn_refusal`], which also PUBLISHES it on a delete) —
/// reads the class and the code from here and only wraps them in its own reporting enum, so
/// a tagging call and a describe/update/delete cannot answer the same unresolvable ARN with
/// different `Code`s.
```
The caller it omits — src/state/tagging_arn.rs:246-253:
```
pub fn absent_resource_refusal(resource_arn: &str) -> Withdrawal {
    published_withdrawal(
        classify_unresolved_arn(UnresolvedArn::NeverExisted, || {
            absent_resource_message(resource_arn)
        })
        .into(),
    )
}
```
and the two places that read it, neither of which is a tagging route nor a delete — src/state/tagging_arn.rs:320-325 (the CREATE's publication, reached by all three creates through `publish_created_resource`):
```
        let mut directory = directory.lock();
        match write_tags(&mut directory, resource_arn, pairs) {
            Ok(()) => {
                directory.publish_live_resource(resource_arn, absent_resource_refusal);
                return Ok(());
            }
```
and src/state/tagging_arn.rs:370-375 (the MOUNT's publication, reached from `EmulatedService::new`):
```
pub fn publish_owned_resource_kinds(directory: &::engine::ServiceState<ChimeTagDirectory>) {
    let mut directory = directory.lock();
    for kind in owned_resource_kinds() {
        directory.publish_resource_kind(&kind, absent_resource_refusal);
    }
}
```
The sibling header that states the contradictory half — src/state/tagging_arn.rs:52-72:
```
//! The same rule read the other way round is what this service PUBLISHES in that directory,
//! from both ends of a resource's life ...
//! * the service states, as it is MOUNTED, which resource KINDS it mints at all
//!   ([`publish_owned_resource_kinds`]) ...
//! * a CREATE publishes the resource as a live one of its KIND, with the way this service
//!   words the refusal for an ARN of that kind naming none of the resources it holds
//!   ([`absent_resource_refusal`]) ...
//! * a DELETE withdraws the one ARN it has just stopped holding ... ([`withdrawal_for`]).
//!
//! Both read the class and the `Code` from the crate's single statement of that decision
//! ([`super::unresolved_arn::classify_unresolved_arn`], which every operation addressed by
//! an ARN of this service reads too) ...
```
The handler that reaches it first — src/ops/create_app_instance.rs:289-303 (`crate::state::publish_created_resource(&tag_directory, &arn, tags, …)`), and the mount seam — src/service.rs:125-128:
```
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        if let Some(directory) = crate::state::chime_tags(&*engine) {
            crate::state::publish_owned_resource_kinds(&directory);
        }
```
Test coverage of the behaviour (which is correct and must not change): tests/all/owners_published_refusal.rs, tests/all/published_identity_resource_kinds.rs and tests/all/mounted_identity_resource_kinds.rs pin the published refusal served off a create and off the mount; src/state/unresolved_arn.rs:342 onward pins the two entry points the census does name.

## Steps to Reproduce

1. Read services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state/unresolved_arn.rs:213-219 — the doc on `classify_unresolved_arn` enumerates "Every caller of this rule" as the ARN-addressed operations plus the three generic tagging routes, with publication attributed to a delete
2. grep -n 'classify_unresolved_arn(' services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state/*.rs — four call sites: unresolved_arn.rs:289, unresolved_arn.rs:339, tagging_arn.rs:248, tagging_arn.rs:463
3. grep -n 'absent_resource_refusal' services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state/tagging_arn.rs — the tagging_arn.rs:248 caller is read at :324 (a CREATE's publication) and :373 (the MOUNT's publication), neither of which is a tagging route or a delete
4. Read src/state/tagging_arn.rs:52-72 — the sibling header states that the mount and a CREATE publish that very decision and read the class and the `Code` from `classify_unresolved_arn`
5. Expected (by the census's own "Every caller"): the enumeration names every reader of the rule, so the audit it anchors is complete. Actual: the create's and the mount's publication of the refusal is absent from it, and publication is attributed to the delete alone — contradicting src/state/tagging_arn.rs:52-72 in the same crate
