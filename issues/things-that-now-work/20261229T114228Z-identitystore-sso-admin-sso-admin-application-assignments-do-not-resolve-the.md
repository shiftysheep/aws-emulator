Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: identitystore__sso-admin.application-assignment-for-deleted-store-user-rejected identitystore__sso-admin.deleted-group-application-assignment-left-until-removed
Issue-Key: identitystore__sso-admin.application-assignment-for-deleted-store-user-rejected|_expect_aws_error#21|AssertionError|raise AssertionError(f"expected {' or '.join(codes)}, but the call succeeded: {result!r}")
Issue-Key: identitystore__sso-admin.deleted-group-application-assignment-left-until-removed|_first_refusal#29|AssertionError|raise AssertionError(f"still answered {budget_s:.0f}s after the delete: {result!r}")
Issue-Finder-Service: com.amazonaws.identitystore#AWSIdentityStore
Issue-Trace-Services: com.amazonaws.identitystore#AWSIdentityStore com.amazonaws.ssoadmin#SWBExternalService
Issue-Commit: 1153b5df512c3c95c5b10cc883246fcd85e2148a

# SSO Admin application assignments do not resolve the principal against the identity store: a deleted user is assigned and a deleted group still answers (2 causes)

> _Note: this issue was identified against the code base at commit `1153b5df512c3c95c5b10cc883246fcd85e2148a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApplicationAssignment

## Description
Two root causes in the sso-admin application-assignment surface, both of which let a principal that no longer exists in the instance's identity store be used as if it did. Both are grounded in failing cross-service behavioral checks of identitystore + sso-admin.

--- Cause 1 of 2: CreateApplicationAssignment accepts a PrincipalId that was deleted from the identity store ---
AWS: `CreateApplicationAssignment` resolves the `PrincipalId` of `PrincipalType=USER` in the identity store connected to the application's instance; a user whose DeleteUser has taken effect (DescribeUser already answers `ResourceNotFoundException`) is refused HTTP 404 `ResourceNotFoundException` with an EMPTY message (recorded behavior: the error carries code only, `Message` == ""), and the application lists no assignment for it.
Emulator: answers HTTP 200 with an empty body and records the assignment.
Why: an assignment is created for a principal that cannot be resolved, so the application grants access to a deleted identity; ListApplicationAssignments then reports a principal that does not exist, and a client that relies on the 404 to detect a stale principal never learns its user is gone.
Fix: CreateApplicationAssignment's handler — resolve the principal against the instance's identity store before storing the assignment and refuse on the operation's modelled ResourceNotFoundException channel.
Traces: identitystore__sso-admin.application-assignment-for-deleted-store-user-rejected.

--- Cause 2 of 2: ListApplicationAssignmentsForPrincipal does not refuse a principal deleted from the identity store ---
AWS: for a GROUP principal whose DeleteGroup has taken effect (DescribeGroup answers `ResourceNotFoundException` / `Group not found`), the EXISTING assignment is left in place — ListApplicationAssignments still lists it and DescribeApplicationAssignment still answers for it until DeleteApplicationAssignment removes it — but `ListApplicationAssignmentsForPrincipal`, which must RESOLVE the principal, is refused HTTP 404 `ResourceNotFoundException` with `Unable to find the group with groupId <groupId> in identity store <identityStoreId>.` — fixed text `Unable to find the group with groupId `, ` in identity store `, trailing `.`; the variable parts are the GroupId from the request and the instance's identity store id.
Emulator: keeps answering HTTP 200 with the assignment for the deleted group (polled for 28 s after the delete), never refusing.
Why: the operation is the one place a client learns the principal itself is gone; answering 200 makes a deleted group look live, so cleanup logic driven by this call never runs.
Fix: ListApplicationAssignmentsForPrincipal's handler — resolve the principal in the instance's identity store and refuse with the quoted message when it is absent (leaving the stored assignment itself untouched, which the emulator already gets right).
Traces: identitystore__sso-admin.deleted-group-application-assignment-left-until-removed.

## Evidence
Cause 1 — identitystore__sso-admin.application-assignment-for-deleted-store-user-rejected:
```
File "...application_assignment_for_deleted_store_user_rejected.py", line 170, in run
    refused = _expect_aws_error(
        lambda: sso.create_application_assignment(
            ApplicationArn=app_arn, PrincipalId=removed, PrincipalType="USER"),
        "ResourceNotFoundException")
AssertionError: expected ResourceNotFoundException, but the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
```
The user had already been deleted and confirmed gone (`DescribeUser` -> ResourceNotFoundException) before this call; expected 404 ResourceNotFoundException with Message "", actual HTTP 200.

Cause 2 — identitystore__sso-admin.deleted-group-application-assignment-left-until-removed:
```
File "...deleted_group_application_assignment_left_until_removed.py", line 182, in run
    unresolved = _first_refusal(
        lambda: sso.list_application_assignments_for_principal(
            InstanceArn=instance_arn, PrincipalId=leaving, PrincipalType="GROUP"), ...)
AssertionError: still answered 28s after the delete: {'ApplicationAssignments': [{'ApplicationArn': 'arn:aws:sso::000000000000:application/ssoins-9a3df35538526e4b/apl-e1eca7c7a06feead', 'PrincipalId': 'bfe05d00-cd00-4791-8e10-713539f3ebb5', 'PrincipalType': 'GROUP'}], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
```
DescribeGroup for that GroupId already answered ResourceNotFoundException / 'Group not found'; expected 404 ResourceNotFoundException 'Unable to find the group with groupId <gid> in identity store <store>.', actual HTTP 200 listing the assignment.

## Steps to Reproduce
1. sso-admin CreateInstance, poll DescribeInstance until Status=ACTIVE, note IdentityStoreId.
2. sso-admin CreateApplication with ApplicationProviderArn=arn:aws:sso::aws:applicationProvider/custom on that instance.
3. Cause 1: identitystore CreateUser in the store, then DeleteUser it and confirm DescribeUser answers ResourceNotFoundException. Call sso-admin CreateApplicationAssignment(ApplicationArn=<app>, PrincipalId=<deleted user id>, PrincipalType=USER) -> expect 404 ResourceNotFoundException with an empty message and no assignment listed; the emulator answers 200 and lists the assignment.
4. Cause 2: identitystore CreateGroup, assign it with CreateApplicationAssignment(PrincipalType=GROUP), then DeleteGroup it and confirm DescribeGroup answers ResourceNotFoundException / 'Group not found'. Call sso-admin ListApplicationAssignmentsForPrincipal(InstanceArn=<instance>, PrincipalId=<deleted group id>, PrincipalType=GROUP) -> expect 404 ResourceNotFoundException 'Unable to find the group with groupId <gid> in identity store <store>.'; the emulator answers 200 with the assignment. ListApplicationAssignments and DescribeApplicationAssignment must keep answering for that assignment until DeleteApplicationAssignment removes it (the emulator already does this correctly).
