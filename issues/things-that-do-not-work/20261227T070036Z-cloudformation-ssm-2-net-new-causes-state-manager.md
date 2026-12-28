Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ssm.deploy-association-id-getatt-is-the-id-state-manager-minted cloudformation__ssm.deploy-association-instance-id-change-replaces-the-association cloudformation__ssm.deploy-maintenance-window-target-id-getatt-survives-an-in-place-update cloudformation__ssm.deploy-maintenance-window-task-type-change-replaces-the-task cloudformation__ssm.deploy-maintenance-window-task-type-replacement-denied-by-stack-policy
Issue-Key: cloudformation__ssm.deploy-association-id-getatt-is-the-id-state-manager-minted|_settle#7|AssertionError|raise AssertionError(f"stack never reached a terminal status; last seen {status!r}")
Issue-Key: cloudformation__ssm.deploy-association-instance-id-change-replaces-the-association|_until#16|AssertionError|raise AssertionError(f"{what} never happened; last read {value!r}")
Issue-Key: cloudformation__ssm.deploy-maintenance-window-target-id-getatt-survives-an-in-place-update|_await_stack#8|AssertionError|raise AssertionError(f"stack not terminal after {budget:.0f}s; last {seen!r}")
Issue-Key: cloudformation__ssm.deploy-maintenance-window-task-type-change-replaces-the-task|_stack_status#6|AssertionError|raise AssertionError(f"stack status still {last!r} when the wait ran out")
Issue-Key: cloudformation__ssm.deploy-maintenance-window-task-type-replacement-denied-by-stack-policy|_stack_status#6|AssertionError|raise AssertionError(f"stack status still {last!r} when the wait ran out")
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ssm#AmazonSSM
Issue-Commit: 81bea19b6f9f1c44d5664e812d6324873596ebf6

# cloudformation__ssm: 2 net-new causes — State Manager association stacks and Maintenance Window target/task stacks never settle; the whole check budget is consumed before the first DescribeStacks poll, so no stack status is ever returned

> _Note: this issue was identified against the code base at commit `81bea19b6f9f1c44d5664e812d6324873596ebf6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two net-new root causes in the cloudformation__ssm surface. Both have the same signature — the emulator consumes the check's entire wall-clock budget inside the calls that precede the first poll, so the polling helper's first iteration never runs and it raises with `last seen None` / `last None` / `still None`, and in one case with a NEGATIVE remaining budget (`stack not terminal after -2s`). No stack status, no error code and no error message is ever returned, which is itself the divergence: on AWS every one of these reads answers with a terminal value well inside the same budget, and sibling checks in neighbouring service groups do return concrete answers inside it. Each cause must be closed separately before this issue is submitted.

The open issue 20261120T094145Z-cloudformation-ec2-ssm-cloudformation-ssm-on-ec2-flows-never-settle-the.md records the same never-settles shape for two checks under the `cloudformation__ec2__ssm` service token (cfn-deploy-ssm-document-association-ec2-positive, cli-script-cfn-update-stack-security-group-blocks-ssm-negative). It does not carry the replay keys of the five checks below, so they are filed here and that issue is named rather than duplicated; a fixer should treat them together.

=== Cause 1 of 2: a stack declaring AWS::SSM::Document + AWS::SSM::Association never reaches a terminal stack status — the create path alone exhausts the check budget ===

AWS: recorded behavior only; no Smithy trait governs stack settling. A CreateStack over a template with an AWS::SSM::Document (DocumentType Command) and an AWS::SSM::Association (targeted by tag, or by InstanceId with a schema 1.2 command document) settles to `CREATE_COMPLETE` promptly; DescribeStacks then publishes `Fn::GetAtt Assoc.AssociationId` and `Ref Assoc` as one and the same lowercase UUID, DescribeStackResource reports that UUID as the association's PhysicalResourceId, ssm DescribeAssociation(AssociationId=<that uuid>) returns the template's AssociationName and document Name, ListAssociations filtered by that AssociationName returns exactly that one id, and after DeleteStack settles DELETE_COMPLETE, DescribeAssociation on the id is refused with code `AssociationDoesNotExist` and message `Association <id> does not exist.` (fixed text `Association ` + ` does not exist.` around the association id from the request). For the replacement check, RunInstances(MinCount=2) must reach State `running` on both instances before the stack is created at all.

Emulator: nothing settles. In deploy-association-id-getatt-is-the-id-state-manager-minted the poll that follows CreateStack is entered with under 60 s of budget left, so its loop body never executes and it raises `stack never reached a terminal status; last seen None` — the CreateStack call itself (plus client setup) absorbed the whole budget. In deploy-association-instance-id-change-replaces-the-association the budget is already gone before the stack exists, at the wait for `both instances running` that follows DescribeInstanceTypeOfferings / GetParameter / CreateSecurityGroup / RunInstances, so it raises `both instances running never happened; last read None`.

Why: a client that waits on `stack_create_complete` (or on DescribeInstanceStatus/DescribeInstances for the nodes an association targets) gets neither a success nor a failure. Retry, rollback, alarm and timeout paths never fire, the deploy is indistinguishable from a hang, and the association identity contract that every downstream read depends on (GetAtt == Ref == PhysicalResourceId == the id State Manager minted) can never be observed.

Fix: the AWS::SSM::Document and AWS::SSM::Association resource handlers in the cloudformation service together with the stack's progress accounting that must drive the stack to a terminal status, and the ec2 service's RunInstances/DescribeInstances state transition that must take a launched instance to `running` — the latency of these paths, not just their results, is the defect.

Traces: cloudformation__ssm.deploy-association-id-getatt-is-the-id-state-manager-minted, cloudformation__ssm.deploy-association-instance-id-change-replaces-the-association.

=== Cause 2 of 2: a stack declaring AWS::SSM::MaintenanceWindow with a MaintenanceWindowTarget or MaintenanceWindowTask never reaches a terminal stack status, on create and on update ===

AWS: recorded behavior only. A CreateStack over AWS::SSM::MaintenanceWindow (Schedule cron, Duration 1, Cutoff 0, AllowUnassociatedTargets false) plus AWS::SSM::MaintenanceWindowTarget (ResourceType INSTANCE, tag Targets, OwnerInformation) settles `CREATE_COMPLETE`; `Ref Window` is an `mw-` id, `Fn::GetAtt Target.WindowTargetId` and `Ref Target` are the same lowercase UUID, and ssm DescribeMaintenanceWindowTargets(WindowId=<mw id>) lists exactly that WindowTargetId with the declared OwnerInformation. A following UpdateStack that changes only OwnerInformation settles `UPDATE_COMPLETE` in place, keeping the same WindowTargetId. The analogous MaintenanceWindowTask stacks settle CREATE_COMPLETE and then UPDATE_COMPLETE (type change = replacement, new WindowTaskId) or, under a stack policy denying Replace on the task, fail the update with the policy refusal while the original task survives.

Emulator: every one of these stacks hangs. deploy-maintenance-window-target-id-getatt-survives-an-in-place-update enters its post-CreateStack poll with a NEGATIVE budget and raises `stack not terminal after -2s; last None`; deploy-maintenance-window-task-type-change-replaces-the-task and deploy-maintenance-window-task-type-replacement-denied-by-stack-policy both raise `stack status still None when the wait ran out` at the post-update poll. DescribeStacks is never called even once, so no StackStatus, no error code and no message is produced.

Why: Maintenance Window estates are provisioned by stack and then driven by the window id and target/task ids the stack publishes. A client gets no terminal stack status for the create or the update, so it cannot tell a succeeded deploy from a failed one, cannot learn the WindowTargetId/WindowTaskId it must pass to SSM, and a stack policy that is supposed to block a destructive task replacement never produces the refusal that proves it blocked anything.

Fix: the AWS::SSM::MaintenanceWindow, AWS::SSM::MaintenanceWindowTarget and AWS::SSM::MaintenanceWindowTask resource handlers in the cloudformation service (Create and Update) plus the stack progress accounting that must reach a terminal status — a stack must settle rather than absorb the caller's whole budget.

Traces: cloudformation__ssm.deploy-maintenance-window-target-id-getatt-survives-an-in-place-update, cloudformation__ssm.deploy-maintenance-window-task-type-change-replaces-the-task, cloudformation__ssm.deploy-maintenance-window-task-type-replacement-denied-by-stack-policy.

## Evidence
All five failing checks are graded [mismatch] and report that the poll never produced a value, because the emulator consumed the budget before the first iteration.

Cause 1:
- cloudformation__ssm.deploy-association-id-getatt-is-the-id-state-manager-minted, at the check's line 96 -> _settle() line 32:
    AssertionError: stack never reached a terminal status; last seen None
  `_settle` computes `deadline = now + min(300.0, ctx.time_left() - 60.0)` immediately after CreateStack and never enters its `while` body, so `status` is still None — i.e. fewer than 60 s of the check budget remained once CreateStack returned.
  Template: AWS::SSM::Document{DocumentType Command, schemaVersion 2.2 aws:runShellScript} + AWS::SSM::Association{Name: !Ref Doc, AssociationName, Targets tag:…, ScheduleExpression cron(0 4 ? * SUN *), ApplyOnlyAtCronInterval true}; Outputs GetAtt Assoc.AssociationId and Ref Assoc.
  Expected (AWS): DescribeStacks -> StackStatus CREATE_COMPLETE; both outputs the same lowercase UUID; DescribeStackResource PhysicalResourceId the same UUID; ssm DescribeAssociation returns that AssociationName and document Name; ListAssociations by AssociationName returns exactly that id; after DeleteStack settles DELETE_COMPLETE, DescribeAssociation is refused with code AssociationDoesNotExist and message `Association <id> does not exist.`
  Actual (emulator): no StackStatus was ever read.
- cloudformation__ssm.deploy-association-instance-id-change-replaces-the-association, at the check's line 185 -> _until() line 39:
    AssertionError: both instances running never happened; last read None
  The wait is for `ec2.describe_instances(InstanceIds=[two ids from RunInstances])` to report State.Name `running` for both; `value` is still None, so the loop body never ran.
  Expected (AWS): both instances reach `running`, then the AWS::SSM::Document + AWS::SSM::Association(InstanceId) stack settles CREATE_COMPLETE, a Parameters-only change set is planned as an in-place Modify and an InstanceId change is planned and performed as a Replace, leaving one association on the new instance and none on the old.
  Actual (emulator): the preamble (DescribeInstanceTypeOfferings, GetParameter, CreateSecurityGroup, RunInstances) absorbed the whole budget; no instance state was ever read.

Cause 2:
- cloudformation__ssm.deploy-maintenance-window-target-id-getatt-survives-an-in-place-update, at the check's line 104 -> _await_stack() line 34:
    AssertionError: stack not terminal after -2s; last None
  The remaining budget at the first post-CreateStack poll was NEGATIVE, so DescribeStacks was never called.
  Template: AWS::SSM::MaintenanceWindow{Schedule cron(0 4 ? * SUN *), Duration 1, Cutoff 0, AllowUnassociatedTargets false} + AWS::SSM::MaintenanceWindowTarget{WindowId: !Ref Window, ResourceType INSTANCE, OwnerInformation 'first-owner', tag Targets}; Outputs Ref Window, GetAtt Target.WindowTargetId, Ref Target.
  Expected (AWS): CREATE_COMPLETE; Ref Window matches an `mw-` id; GetAtt WindowTargetId and Ref Target are the same lowercase UUID; DescribeMaintenanceWindowTargets(WindowId) == {<that uuid>: 'first-owner'}; the OwnerInformation-only UpdateStack settles UPDATE_COMPLETE and keeps the same WindowTargetId with 'second-owner'.
  Actual (emulator): no StackStatus was ever read.
- cloudformation__ssm.deploy-maintenance-window-task-type-change-replaces-the-task, at the check's line 173 -> _stack_status() line 36:
    AssertionError: stack status still None when the wait ran out
- cloudformation__ssm.deploy-maintenance-window-task-type-replacement-denied-by-stack-policy, at the check's line 160 -> _stack_status() line 36:
    AssertionError: stack status still None when the wait ran out
  Both expect the post-UpdateStack DescribeStacks to return a terminal status (UPDATE_COMPLETE for the task-type replacement, and the stack-policy refusal with the original task intact for the denied one); neither ever obtained a status.

The timings quoted (-2s, the 60 s head-room, the budget) are properties of this run's harness, but the requirement they fail is AWS's: every one of these calls answers with a terminal value, and none of them absorbs the caller's whole budget.

## Steps to Reproduce
Cause 1:
1. CreateStack with AWS::SSM::Document (DocumentType Command, schemaVersion 2.2, aws:runShellScript) + AWS::SSM::Association (Name: !Ref Doc, an AssociationName, tag Targets, ScheduleExpression cron(0 4 ? * SUN *), ApplyOnlyAtCronInterval true), Outputs = Fn::GetAtt Assoc.AssociationId and Ref Assoc.
2. Poll DescribeStacks by StackId. Observe the call does not return a terminal status inside the caller's budget — the CreateStack round trip alone consumes it. AWS settles CREATE_COMPLETE promptly.
3. On AWS, continue: both outputs equal one lowercase UUID, DescribeStackResource's PhysicalResourceId equals it, ssm DescribeAssociation/ListAssociations resolve it, and after DeleteStack -> DELETE_COMPLETE, DescribeAssociation is refused with AssociationDoesNotExist / `Association <id> does not exist.`
4. Separately: ec2 RunInstances(MinCount=2, MaxCount=2) into the harness network, then poll DescribeInstances for State.Name == 'running' on both. Observe the poll never gets a reading inside the budget; AWS reports both running.

Cause 2:
1. CreateStack with AWS::SSM::MaintenanceWindow (Schedule cron(0 4 ? * SUN *), Duration 1, Cutoff 0, AllowUnassociatedTargets false) + AWS::SSM::MaintenanceWindowTarget (WindowId: !Ref Window, ResourceType INSTANCE, OwnerInformation 'first-owner', tag Targets).
2. Poll DescribeStacks by StackId: observe no terminal status is ever returned inside the caller's budget. AWS settles CREATE_COMPLETE, publishes an mw- Ref and a UUID WindowTargetId, and ssm DescribeMaintenanceWindowTargets lists exactly that target with 'first-owner'.
3. UpdateStack changing only OwnerInformation to 'second-owner' and poll again: AWS settles UPDATE_COMPLETE keeping the same WindowTargetId.
4. Repeat with AWS::SSM::MaintenanceWindowTask: change the task Type (a replacement) and poll the update; then repeat with a stack policy denying Update:Replace on the task and poll the update. AWS returns UPDATE_COMPLETE with a new WindowTaskId in the first case and the policy refusal with the original task intact in the second; the emulator returns no stack status at all.

Re-replay: cloudformation__ssm.deploy-association-id-getatt-is-the-id-state-manager-minted, cloudformation__ssm.deploy-association-instance-id-change-replaces-the-association, cloudformation__ssm.deploy-maintenance-window-target-id-getatt-survives-an-in-place-update, cloudformation__ssm.deploy-maintenance-window-task-type-change-replaces-the-task, cloudformation__ssm.deploy-maintenance-window-task-type-replacement-denied-by-stack-policy.
