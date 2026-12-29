Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: 40a267c3b0665e0820b5542e063fe2642696fa70

# UnresolvedArn::NeverExisted is returned for an identity this store demonstrably held, contradicting its own doc and the two-case census above it

_Filed: 2026-12-28T18:40:13Z_
_Operation: DescribeAppInstanceUser | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `40a267c3b0665e0820b5542e063fe2642696fa70`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate routes every "this ARN resolves to no live resource" decision through `ComAmazonawsChimesdkidentityChimeidentityserviceState::unresolved_arn`, which answers in a two-variant vocabulary whose meanings are stated on the variants themselves: `DeletedAppInstance` ("the instance that would have served the request is gone") and `NeverExisted` ("No resource of this service ever carried this ARN"). `unresolved_arn`'s own doc restates that census as exactly two reasons: "because the `AppInstance` it belongs to has been deleted, or because nothing here ever named it".

The code under those statements admits a THIRD reason the census excludes. `remove_user` and `remove_bot` record nothing anywhere — only `remove_app_instance` calls `record_app_instance_deletion`, and `deleted_app_instances` is documented as "The ARN of every `AppInstance` this store has deleted". `unresolved_arn` consults nothing but that set. So after `DeleteAppInstanceUser` (or `DeleteAppInstanceBot`, or the expiry collection in `state::user_expiration`) removes an identity whose parent `AppInstance` is still LIVE, that identity's ARN is classified `NeverExisted` — the variant whose doc says nothing here ever carried it — even though this store minted the resource, served reads of it, and then deleted it itself.

The consequence is observable on every operation resolved through the rule: `DescribeAppInstanceUser` answers a just-deleted user with the modelled `BadRequestException`, `Code` `NotFound`, `AppInstanceUser <arn> does not exist` — byte-for-byte the answer for an ARN this emulator never minted — while the sibling case the census does name (a user whose parent instance was deleted) answers the permanent 403. Either the two variant docs and the `unresolved_arn` census must name the deleted-child case they currently exclude, or the classifier must distinguish it; as written the module's statement of its own vocabulary is false for a case its callers reach on every child delete.

## Evidence

The vocabulary, with the meaning the code breaks — services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state.rs:377-384:
```
pub enum UnresolvedArn {
    /// The ARN is a deleted `AppInstance`'s own ARN, or the ARN of a resource that hung
    /// off one: the instance that would have served the request is gone, so the request
    /// is one this caller may no longer make.
    DeletedAppInstance,
    /// No resource of this service ever carried this ARN.
    NeverExisted,
}
```

The same two-case census restated over the classifier — src/state.rs:683-685:
```
    /// Why `arn` resolves to no live resource of this service: because the `AppInstance`
    /// it belongs to has been deleted, or because nothing here ever named it.
```
and its body, which consults ONLY the deleted-instance set — src/state.rs:690-699:
```
    pub fn unresolved_arn(&self, arn: &str) -> UnresolvedArn {
        if self
            .deleted_app_instances
            .keys()
            .any(|deleted| arn_is_at_or_under(arn, deleted))
        {
            return UnresolvedArn::DeletedAppInstance;
        }
        UnresolvedArn::NeverExisted
    }
```

That set holds app instances and nothing else — src/state.rs:398-400:
```
    /// The ARN of every `AppInstance` this store has deleted -> the sequence number of
    /// that deletion, so the oldest can be dropped once the set holds
    /// [`MAX_DELETED_APP_INSTANCES`].
```

And the child removals record nothing — src/state.rs:616-625:
```
    /// Remove a user from its parent instance and from the index.
    pub fn remove_user(&mut self, user_arn: &str) -> Option<AppInstanceUserRecord> {
        let instance_arn = self.users_by_arn.remove(user_arn)?;
        let removed = self
            .app_instances
            .get_mut(&instance_arn)
            .and_then(|instance| instance.users.remove(user_arn))?;
        self.forget_idempotency_for(&[user_arn]);
        Some(removed)
    }
```
(`remove_bot`, src/state.rs:606-614, is the same; only `remove_app_instance`, src/state.rs:638-651, calls `self.record_app_instance_deletion(arn)`.)

The delete that reaches it — src/ops/delete_app_instance_user.rs:204 `if state.remove_user(&input.app_instance_user_arn).is_none() {` — and the read that reports the verdict — src/ops/describe_app_instance_user.rs:152-161:
```
        let Some(record) = state.user(&input.app_instance_user_arn) else {
            ...
            return Err(match crate::state::unresolved_arn_refusal(
                &state,
                crate::state::AddressedResource::AppInstanceUser,
                &input.app_instance_user_arn,
            ) {
```
which src/state/unresolved_arn.rs:241-245 turns into the ABSENCE class:
```
        UnresolvedArn::NeverExisted => UnresolvedDecision {
            class: UnresolvedClass::Absence,
            code: NOT_FOUND_CODE,
            message: absent_resource_sentence(),
        },
```
with the sentence from src/state/unresolved_arn.rs:251-253: `format!("{} {arn} does not exist", addressed.shape_name())`.

Test coverage: src/state/unresolved_arn.rs:342-359's suite header says its rows span "WHY the ARN resolves to no live resource (nothing here ever carried it, or the `AppInstance` it hangs off has been deleted)" — the same two cases — and its fixture store (src/state/unresolved_arn.rs:393-399) only ever inserts and deletes an `AppInstance`, never a child, so no test exercises or justifies the third case. tests/all/token_reuse_and_deleted_refusals.rs and tests/all/app_instance_lifecycle.rs exercise deleted-child reads but state no reason for the classification; no comment, doc or test in the crate reconciles the census with the code.

## Steps to Reproduce

1. POST /app-instances with {"Name":"inst","ClientRequestToken":"tok-1"} — note AppInstanceArn A.
2. POST /app-instance-users with {"AppInstanceArn":A,"AppInstanceUserId":"u1","Name":"u1","ClientRequestToken":"tok-2"} — note AppInstanceUserArn U = A + "/user/u1".
3. GET /app-instance-users/{U} — 200, so this store demonstrably carried U.
4. DELETE /app-instance-users/{U} — 204. The parent AppInstance A is still live.
5. GET /app-instance-users/{U} again. The handler reaches state.unresolved_arn(U), which finds U under no deleted AppInstance and answers UnresolvedArn::NeverExisted — the variant documented as "No resource of this service ever carried this ARN" — so the response is 400 BadRequestException, Code NotFound, "AppInstanceUser <U> does not exist".
6. GET /app-instance-users/{A}/user/absent for an id never created: identical 400/NotFound answer, confirming the deleted child and the never-created ARN are indistinguishable in a vocabulary whose own doc says the second variant is reserved for the latter.
7. Contrast with the one case the census does name: delete the whole instance (DELETE /app-instances/{A}) and read a child — that path records the deletion (record_app_instance_deletion) and answers 403 Forbidden.
