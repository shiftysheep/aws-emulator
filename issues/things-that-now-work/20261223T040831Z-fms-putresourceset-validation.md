Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: 39e0d8ab64bee9ecdfbfa5b8666c61040fc20916

# PutResourceSet's CREATE branch never weighs the administrator's RegionScope, so a resource set is created already OUT_OF_ADMIN_SCOPE and cannot be edited or deleted

_Filed: 2026-12-23T04:08:31Z_
_Operation: PutResourceSet | Class: validation_

> _Note: this issue was identified against the code base at commit `39e0d8ab64bee9ecdfbfa5b8666c61040fc20916`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The same split as PutPolicy's, one resource kind over: PutResourceSet refuses a rewrite of a resource set the governing administrative scope does not cover (`resource_set_mutation_refusal`), and DeleteResourceSet refuses its removal on the same rule — but the CREATE branch mints the `Id`, the ARN and the record without consulting `admin_scope_manages_region` at all.

With the calling account onboarded as a delegated administrator whose `RegionScope` does not cover the Region the request is signed for, PutResourceSet answers 200 and its own response carries `ResourceSetStatus = OUT_OF_ADMIN_SCOPE` — the value the model defines as "The administrator can view the resource set, but they can't edit or delete the resource set." The set is therefore immutable and undeletable from the instant it is created: a later PutResourceSet (put_resource_set.rs:255), BatchAssociateResource/BatchDisassociateResource (batch_associate_resource.rs:273) and DeleteResourceSet (delete_resource_set.rs:203) all refuse it. `AdminScope$RegionScope` says that scope "Defines the Amazon Web Services Regions that the specified Firewall Manager administrator can perform actions in", and creating a resource set in a Region is performing an action in it.

## Evidence

Smithy (via smithy_query shape=com.amazonaws.fms#AdminScope, com.amazonaws.fms#ResourceSet):
  `AdminScope$RegionScope` — "Defines the Amazon Web Services Regions that the specified Firewall Manager administrator can perform actions in."
  `ResourceSet$ResourceSetStatus` — "`OUT_OF_ADMIN_SCOPE` - The administrator can view the resource set, but they can't edit or delete the resource set."

The scope is applied on the UPDATE path — services/service-com-amazonaws-fms-awsfms-20180101/src/ops/put_resource_set.rs:255-259:
```
                if let Some(refusal) = store.resource_set_mutation_refusal(existing, now) {
                    return Err(
                        PutResourceSetErrorModeled::InvalidOperationException(refusal).into(),
                    );
                }
```
and on the delete path — src/ops/delete_resource_set.rs:203-211:
```
        if let Some(refusal) = store
            .resource_sets
            .get(&input.identifier)
            .and_then(|existing| store.resource_set_mutation_refusal(existing, now))
```
but NOT on create; put_resource_set.rs:318-322 and 344-348 are the whole create branch's gating:
```
            // CREATE: mint the identifiers and the ARN.
            None => {
                // "Update tokens are not allowed when creating a resource set" —
...
                let id = crate::state::mint_base62_id();
                crate::state::ResourceSetRecord {
                    arn: crate::state::resource_set_arn(&region, &id),
```
The same handler then reports the new set as out of scope — put_resource_set.rs:364-367:
```
        let resource_set_status = store.resource_set_status(&record, now);
        let output = PutResourceSetOutput {
            resource_set: record.resource_set(resource_set_status),
```
The helper the create path skips is in this crate: src/state.rs:3229 `pub fn admin_scope_manages_region(...)`, reached by src/state.rs:2252 `pub fn resource_set_status(...)`.

Test coverage: tests/all/resource_set_mutation_admin_scope.rs:154-166 creates the out-of-scope set as setup and asserts PutResourceSet answers 200 ("expected PutResourceSet to create the resource set with 200"), with no stated reason for allowing the out-of-scope create; the sibling widening_the_administrative_scope_makes_the_resource_set_editable_again (same file, :444) shows the supported way to obtain an out-of-scope set — create it while the default administrator governs, then narrow the scope.

## Steps to Reproduce

1. Boot the emulator; as the organization's management account, call AssociateAdminAccount for ANOTHER account so a default administrator exists that is not the caller.
2. Call PutAdminAccount for the CALLING account with an AdminScope whose RegionScope names only us-west-2, and wait out the onboarding so the scope is in force.
3. Call PutResourceSet signed for us-east-1 with a new ResourceSet document (no Id, no UpdateToken).
4. Observe HTTP 200 and ResourceSet.ResourceSetStatus = OUT_OF_ADMIN_SCOPE in the create's own response.
5. Call DeleteResourceSet (and BatchAssociateResource) with the minted Id: both are refused 400 InvalidOperationException, so the set just created can never be changed or removed by its creator.
