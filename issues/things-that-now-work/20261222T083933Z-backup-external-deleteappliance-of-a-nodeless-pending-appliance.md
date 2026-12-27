Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup-external.pending-appliance-force-delete-rejected
Issue-Shape-Id: com.amazonaws.backupexternal#BackupExternal
Issue-Key: backup-external.pending-appliance-force-delete-rejected|run#40|AssertionError|assert deleted["ApplianceManagementStatus"] == "DELETED", (
Issue-Finder-Service: com.amazonaws.backupexternal#BackupExternal
Issue-Trace-Services: com.amazonaws.backupexternal#BackupExternal
Issue-Commit: 7c8d884368ea30827a5418b144f65352bf7e69b5

# backup-external DeleteAppliance of a nodeless PENDING appliance answers DELETING instead of DELETED

> _Note: this issue was identified against the code base at commit `7c8d884368ea30827a5418b144f65352bf7e69b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteAppliance

## Description
One cause.

Cause 1 of 1: DeleteAppliance unconditionally starts a timed DELETING transition, even for an appliance that has no deployed nodes and therefore has nothing to confirm the deletion. Failing check: backup-external.pending-appliance-force-delete-rejected.

AWS: Smithy: DeleteAppliance input `ApplianceArn` (@required, @httpLabel) + `Force` (Boolean, @httpQuery "force"); output `ApplianceArn` (@required) and `ApplianceManagementStatus` (@required, enum ApplianceManagementStatus = PENDING | AVAILABLE | DELETING | DELETED | UPDATING | DELETE_FAILED | DISCONNECTED | SUSPENDED); HTTP DELETE /appliances/appliance/{ApplianceArn}, success 200, @idempotent. The model documents `Force` as "Specifies whether to delete the appliance without waiting for the appliance to confirm the deletion. You can force deletion only when the appliance management status is DISCONNECTED or DELETE_FAILED" — i.e. the DELETING wait exists only because a deployed appliance has to confirm. The model does not state the status returned for an appliance that never had a node, so for that case: recorded behavior only — the recording shows that DeleteAppliance (no Force) of an appliance created moments earlier, still in ApplianceManagementStatus PENDING / ApplianceOperationMode PENDING, with zero nodes, answers 200 with ApplianceManagementStatus = "DELETED" directly, and the subsequent GetAppliance reads the DELETED record carrying DeletedAt. Hypothesis: with no node deployed there is nothing to wait for a confirmation from, so the service completes the deletion in the call rather than entering DELETING.

Emulator: the same plain DeleteAppliance answers 200 with ApplianceManagementStatus = "DELETING". The replay asserts on the response body of that call and fails with: "DeleteAppliance of an appliance with no nodes answered 'DELETING'". The emulator reaches DELETED only later, when a clock-owed transition is materialised by a following read, so the deletion's terminal status is never observable in the delete response itself. (Everything earlier in the same check passes, including the Force refusal on a PENDING appliance with ValidationException "Cannot force delete appliance <appliance id>: force is only allowed when the appliance is in DISCONNECTED or DELETE_FAILED state, but it is in state PENDING." — where the fixed text is that sentence and the variable parts are the appliance's 36-character id and its current status — so only the nodeless plain-delete status diverges.)

Why: a client that deletes a never-activated appliance and reads ApplianceManagementStatus from the DeleteAppliance response sees a non-terminal DELETING where AWS reports the deletion already complete. Clients and waiters that treat DELETING as "keep polling" will poll an appliance AWS considers gone; clients that branch on the terminal status (tear down the IAM role, release the ARN, report success) take the wrong branch or stall for the emulator's artificial span. Idempotent re-deletes and ListAppliances summaries disagree with AWS over the same window.

Fix: the DeleteAppliance handler's lifecycle decision and the appliance state transition it calls — services/service-com-amazonaws-backupexternal-backupexternal/src/ops/delete_appliance.rs and the Appliance deletion transitions in services/service-com-amazonaws-backupexternal-backupexternal/src/state.rs. A delete of an appliance with no nodes (nothing to confirm) must take the complete-now path that sets DELETED and stamps DeletedAt, not the begin-DELETING-with-pending-transition path; the deferred DELETING path belongs only to an appliance that actually has nodes to confirm the deletion.

Traces: backup-external.pending-appliance-force-delete-rejected (assertion "DeleteAppliance of an appliance with no nodes answered 'DELETING'").

## Evidence
Check backup-external.pending-appliance-force-delete-rejected, after CreateAppliance (EnvironmentType EC2, NodeFaultTolerance 1, no nodes ever deployed), a refused Force delete, and GetAppliance still reading PENDING:

  resp = bke.delete_appliance(ApplianceArn=arn)
  assert resp["ApplianceManagementStatus"] == "DELETED"

Expected (AWS, recorded): 200, ApplianceArn echoed, ApplianceManagementStatus = "DELETED"; the following GetAppliance returns the DELETED record with DeletedAt >= CreatedAt.
Actual (emulator): 200, ApplianceArn echoed, ApplianceManagementStatus = "DELETING".
AssertionError: DeleteAppliance of an appliance with no nodes answered 'DELETING'

Source: services/service-com-amazonaws-backupexternal-backupexternal/src/ops/delete_appliance.rs:193-203 calls appliance.begin_deletion(now, now_at) for every non-Force delete; src/state.rs:616-623 sets management_status = DELETING and schedules a pending DELETED transition unconditionally, with no consideration of whether the appliance has any nodes.

## Steps to Reproduce
1. CreateRole with a trust policy for backup-external.amazonaws.com and the backup-external:AppliancePlatform permission.
2. CreateAppliance(ApplianceName=<unique>, EnvironmentType="EC2", ApplianceIamRoleArn=<that role>, NodeFaultTolerance=1, NetworkConfiguration=<a valid subnet/mask/dns/ntp>, Tags={...}). Deploy no nodes.
3. GetAppliance(ApplianceArn=<arn>) -> ApplianceManagementStatus "PENDING".
4. DeleteAppliance(ApplianceArn=<arn>, Force=True) -> refused with ValidationException (this part matches AWS).
5. DeleteAppliance(ApplianceArn=<arn>) with no Force.
   Observed: ApplianceManagementStatus "DELETING". Expected: "DELETED".
