Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: c2dfbefcb44520dd5c4a421283fc80243418c103

# Drop the duplicate deleted-AppInstance guard in DescribeAppInstanceAdmin

_Filed: 2026-12-25T08:11:49Z_
_Operation: DescribeAppInstanceAdmin | Class: maintainability_

> _Note: this issue was identified against the code base at commit `c2dfbefcb44520dd5c4a421283fc80243418c103`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`DescribeAppInstanceAdmin` states the rule "a read of a promotion over an AppInstance this service no longer holds is the permanent refusal" TWICE in the same handler, and the second statement already covers the first.

The first copy is an explicit pre-check against `UnresolvedArn::DeletedAppInstance` that returns `ForbiddenException`. The second copy is the directory lookup immediately below it, whose own comment enumerates "named over an app instance this service does not hold" as one of the ways it answers, and which returns the identical `ForbiddenException` built from the same two crate constants.

The first copy can never change the answer, because `DeleteAppInstance` drops every promotion the instance scoped before it returns (`forget_admins_of`), and `CreateAppInstanceAdmin` refuses to promote under an instance the store does not hold — so by the time the pre-check could fire, `directory.record(..)` is already `None` and the lookup answers the same 403 with the same `Code` and the same sentence. Worse, the justification written above the pre-check ("rather than answered from a record the delete left behind") is contradicted by the delete handler's own comment, which says exactly that no such record is left behind.

Two branches stating one rule are two places a future change to that rule has to be made, and the comment above the redundant one documents a state the crate guarantees cannot exist. Removing the pre-check leaves every response byte-identical.

## Evidence

Copy 1 — services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/describe_app_instance_admin.rs:177-191:

    // The `AppInstance` an administrator is an identity OF is what serves a read of
    // that promotion, so once that instance has been deleted the read is refused as a
    // request this caller may no longer make rather than answered from a record the
    // delete left behind. A reporting operation: nothing here writes.
    if store.unresolved_arn(&input.app_instance_arn)
        == crate::state::UnresolvedArn::DeletedAppInstance
    {
        return Err(
            DescribeAppInstanceAdminErrorModeled::ForbiddenException(ForbiddenException {
                code: Some(crate::state::FORBIDDEN_CODE.to_string()),
                message: Some(crate::state::FORBIDDEN_REQUEST_MESSAGE.to_string()),
            })
            .into(),
        );
    }

Copy 2 — the same file, describe_app_instance_admin.rs:199-212, whose comment says the SAME case is already covered here:

    // ... Every way the grant can be missing is the same answer: never promoted,
    // demoted again, or named over an app instance this service does not hold.
    let record = directory
        .lock()
        .record(&input.app_instance_arn, &input.app_instance_admin_arn)
        .cloned()
        .ok_or_else(|| {
            DescribeAppInstanceAdminErrorModeled::ForbiddenException(ForbiddenException {
                code: Some(crate::state::FORBIDDEN_CODE.to_string()),
                message: Some(crate::state::FORBIDDEN_REQUEST_MESSAGE.to_string()),
            })
        })?;

The sibling handler that falsifies copy 1's justification — services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/delete_app_instance.rs:277-286:

    // And the promotions the instance SCOPED: an `AppInstanceAdmin` is an administrator
    // OF this app instance, so the role lasts exactly as long as the instance granting
    // it. Left behind, the record would outlive its instance in a directory this
    // service shares with the sibling that READS the role ... and would still be there for a
    // reader here to be served from.
    let _dropped_promotions = admin_directory
        .lock()
        .forget_admins_of(&input.app_instance_arn);

and services/common/src/chime_app_instance_admins.rs:163-174, which shows `forget_admins_of` drops EVERY promotion keyed by the instance:

    pub fn forget_admins_of(&mut self, app_instance_arn: &str) -> usize {
        let dropped: Vec<(String, String)> = self
            .admins
            .keys()
            .filter(|(instance, _)| instance == app_instance_arn)
            .cloned()
            .collect();
        for (instance, admin) in &dropped {
            self.demote(instance, admin);
        }
        dropped.len()
    }

The other side that makes the pre-check unreachable — create_app_instance_admin.rs:202-208 refuses a promotion whose app instance the store does not hold:

    if !store.app_instances.contains_key(&input.app_instance_arn) {
        return Err(refuse(crate::state::unresolved_arn_refusal(
            &store,
            crate::state::AddressedResource::AppInstance,
            &input.app_instance_arn,
        )));
    }

Test coverage that must stay unchanged: services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/tests/all/app_instance_admin_absent_grant.rs:157-162 drives exactly this case —

    AbsentGrantCase {
        label: "a promoted identity whose app instance was then deleted",
        setup: Setup::PromotedThenInstanceDeleted,
        ...
    },

and asserts `(403, Some("Forbidden"), Some(FORBIDDEN_MESSAGE))` at line 238. That row is served identically by copy 2 alone, so deleting copy 1 keeps it green.

## Steps to Reproduce

1. Open services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/describe_app_instance_admin.rs and read lines 177-212: two branches, each returning ForbiddenException with crate::state::FORBIDDEN_CODE and crate::state::FORBIDDEN_REQUEST_MESSAGE, for the same request class.
2. Read delete_app_instance.rs:277-286 and services/common/src/chime_app_instance_admins.rs:163-174: DeleteAppInstance drops every promotion scoped to the instance before returning, so no record survives for the pre-check's stated 'record the delete left behind' to exist.
3. Read create_app_instance_admin.rs:202-208: a promotion can never be recorded over an AppInstance the store does not hold, so the directory can hold no (deleted-instance, admin) pair at all.
4. Conclude the pre-check at lines 181-191 is unreachable as a distinguishing branch: delete it and the directory-miss path at lines 203-212 answers every such request with the identical status, Code and Message.
5. Run the integration suite tests/all/app_instance_admin_absent_grant.rs (row 'a promoted identity whose app instance was then deleted', assertion at line 238) — it passes either way, confirming responses are unchanged.
