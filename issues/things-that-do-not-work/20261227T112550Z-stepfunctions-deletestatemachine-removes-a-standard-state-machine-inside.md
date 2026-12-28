Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.redrive-and-express-sync-start-rejected-while-state-machine-deleting
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: sfn|DescribeStateMachine|StateMachineDoesNotExist
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 69e137ad8296741ecd0a9c9447070408db167b73

# stepfunctions: DeleteStateMachine removes a STANDARD state machine inside the call — DescribeStateMachine immediately answers StateMachineDoesNotExist instead of status DELETING, so no mid-deletion refusal (ExecutionNotRedrivable / StateMachineDeleting) can ever be observed

> _Note: this issue was identified against the code base at commit `69e137ad8296741ecd0a9c9447070408db167b73`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteStateMachine

## Description
One net-new root cause under the suite heading `### stepfunctions`, grounded in the failing check in trace_ids, which the replay did not mark ALREADY FILED or OWNED.

=== Cause 1 of 1: DeleteStateMachine is applied synchronously instead of setting the machine's status to DELETING ===
AWS: DeleteStateMachine is documented in the model itself as asynchronous — "Deletes a state machine. This is an asynchronous operation. It sets the state machine's status to DELETING and begins the deletion process. A state machine is deleted only when all its executions are completed." (Smithy: DeleteStateMachine returns an empty output; StateMachineStatus is the enum ACTIVE|DELETING; DescribeStateMachine$status carries it, and its errors include StateMachineDoesNotExist, HTTP 400). So between the delete call and the reaping, DescribeStateMachine answers HTTP 200 with status=DELETING, and operations against the machine are refused with their mid-deletion errors: RedriveExecution on one of its FAILED executions answers ExecutionNotRedrivable (HTTP 400) with message "Execution <executionArn> invalid for redrive as: State machine is DELETING", and StartSyncExecution on a version or alias ARN of a deleting EXPRESS machine answers StateMachineDeleting (HTTP 400) with message "State Machine is being deleted: '<the ARN as supplied>'". In both messages the sentence is fixed text and only the ARN comes from the request.
Emulator: DeleteStateMachine takes the record away inside the call. The very next DescribeStateMachine on the same unqualified ARN raises StateMachineDoesNotExist (HTTP 400) with message "State Machine Does Not Exist: '<arn>'", so status DELETING is never observable and the two mid-deletion refusals above cannot be served at all — the deleting state simply does not exist as a state. The check fails on that Describe before it can even reach its RedriveExecution and StartSyncExecution assertions.
Why: a client that deletes a state machine and then polls DescribeStateMachine for the documented DELETING→gone transition (the standard way to wait out a delete, and what CloudFormation/CDK teardown and the AWS console do) gets a 400 StateMachineDoesNotExist where AWS gives 200/DELETING, and cannot distinguish "already reaped" from "never existed". Any client that relies on in-flight calls being refused ExecutionNotRedrivable / StateMachineDeleting while a delete is in progress instead sees StateMachineDoesNotExist, a different error code with a different message.
Fix: the Step Functions crate's DeleteStateMachine handler and the state machine record's lifecycle in state — the delete must mark the record DELETING (keeping it describable, with its versions and aliases resolving to the mid-deletion refusals) and reap it afterwards, rather than removing it in the handler.
Traces (check ids): stepfunctions.redrive-and-express-sync-start-rejected-while-state-machine-deleting.

No open issue carries this replay key. Several open issues report the OPPOSITE direction for CloudFormation-managed machines — a machine resting in DELETING forever after its stack is gone (20261206T211420Z-cloudformation-stepfunctions-a-deleted-or-rolled-back-stack.md, 20261206T211420Z-cloudformation-lambda-stepfunctions-after-deletestack-the-stack-s.md, 20261206T203807Z-cloudformation-kms-stepfunctions-a-cmk-encrypted-state-machine.md) — and none of them covers a directly deleted machine skipping DELETING entirely.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 1580/1650 passed (95.8%); `### stepfunctions` scored 1029/1047 and this is the only one of its 18 failures that is neither ALREADY FILED nor OWNED.

- redrive-and-express-sync-start-rejected-while-state-machine-deleting [error]: botocore.errorfactory.StateMachineDoesNotExist: An error occurred (StateMachineDoesNotExist) when calling the DescribeStateMachine operation: State Machine Does Not Exist: 'arn:aws:states:us-west-2:000000000000:stateMachine:sim2real-behav-sfn-std-<hex>'. The call is the first probe of a poll that waits up to 60 s for DescribeStateMachine(...)['status'] == 'DELETING', issued immediately after DeleteStateMachine on a STANDARD machine that had one FAILED execution; on AWS that poll returns status 'DELETING'.
- The check then expects RedriveExecution(executionArn=<failed exec>) → {'Code': 'ExecutionNotRedrivable', 'Message': "Execution <executionArn> invalid for redrive as: State machine is DELETING"}, and StartSyncExecution on the version ARN and on the alias ARN of a deleting EXPRESS machine → {'Code': 'StateMachineDeleting', 'Message': "State Machine is being deleted: '<that ARN>'"}. Neither arm was reached. ARNs and the name suffix are per-run values.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the check id in trace_ids.
2. CreateStateMachine(type='STANDARD') with a definition whose only state is a Fail state; StartExecution and wait for status FAILED.
3. DeleteStateMachine(stateMachineArn=<that ARN>), then DescribeStateMachine(stateMachineArn=<that ARN>). AWS answers 200 with status='DELETING'; the emulator raises StateMachineDoesNotExist (400) "State Machine Does Not Exist: '<arn>'".
4. While it reads DELETING, RedriveExecution(executionArn=<the failed execution>) must be refused ExecutionNotRedrivable with "Execution <executionArn> invalid for redrive as: State machine is DELETING".
5. Repeat with an EXPRESS machine that has a published version and an alias: after DeleteStateMachine on the unqualified ARN, StartSyncExecution on the version ARN and on the alias ARN must each be refused StateMachineDeleting with "State Machine is being deleted: '<the ARN supplied>'".
