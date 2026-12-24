Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__pipes__sqs.deploy-pipes-missing-role-negative
Issue-Key: lambda__pipes__sqs.deploy-pipes-missing-role-negative|run#18|Timeout|resp = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.pipes#Pipes com.amazonaws.sqs#AmazonSQS
Issue-Commit: 8337eca6af8a50042d40570b3efbc019dd48602c

# lambda__pipes__sqs: a CloudFormation-deployed AWS::Pipes::Pipe never delivers from its SQS source to its Lambda target, so the missing-role negative reaches no verdict

> _Note: this issue was identified against the code base at commit `8337eca6af8a50042d40570b3efbc019dd48602c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
One root cause, grounded in the single net-new failing check under the `lambda__pipes__sqs` heading. It is not marked ALREADY FILED or OWNED in the replay report; the sibling check deploy-pipes-filter-pattern-config-positive is OWNED by 20261222T005020Z-lambda-pipes-sqs-a-cloudformation-deployed-aws-pipes--r6.md, which does not carry this check's replay key.

Cause 1 of 1: the positive control of the pipe-role differential never produces a delivery, so the scenario cannot be graded.
AWS:      recorded behavior only. The scenario deploys one stack holding two SQS source queues, two result queues, two forwarder functions and two pipe roles: the GOOD role grants sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on its source plus lambda:InvokeFunction on its target, the BAD role grants only sqs:GetQueueAttributes. On AWS the good pipe polls its source and invokes its target, so the forwarded body lands in the good result queue, while the bad pipe — unable to receive from its source — delivers nothing; the differential is the two outcomes side by side.
Emulator: the check never reaches either outcome. It is killed at its 60 s budget with no AWS call result graded ("Check timed out after 60.0s"): the good pipe's forwarded message never appears in its result queue, so the negative half can never be judged against a working control. Other checks in the same report complete well inside the same budget against this emulator, so the budget is reached because the awaited delivery never arrives.
Why:      a client that wires an SQS source to a Lambda target through EventBridge Pipes gets no delivery at all, and an operator debugging a pipe whose role lacks sqs:ReceiveMessage cannot tell a permission fault from a pipe that never runs — both look identical (nothing arrives).
Fix:      the EventBridge Pipes execution path — a pipe in RUNNING state must poll its SQS source under its roleArn and invoke its Lambda target — together with whatever in the CloudFormation deployment of AWS::Pipes::Pipe leaves the pipe non-operational.
Traces:   lambda__pipes__sqs.deploy-pipes-missing-role-negative

## Evidence
Check lambda__pipes__sqs.deploy-pipes-missing-role-negative:
  Verdict: mismatch. Error: "Check timed out after 60.0s".
  Stack under test: SourceQueueGood/Bad, ResultQueueGood/Bad, LambdaExecRole, ForwarderFunctionGood/Bad, PipeRoleGood (ReceiveMessage+DeleteMessage+GetQueueAttributes+InvokeFunction) and PipeRoleBad (GetQueueAttributes only).
  Expected: the good pipe forwards a message body into ResultQueueGood; the bad pipe forwards nothing into ResultQueueBad.
  Actual:   nothing is delivered before the budget expires, so neither half of the differential is graded.

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite.
2. Replay lambda__pipes__sqs.deploy-pipes-missing-role-negative: deploy the two-pipe stack, send a message to SourceQueueGood and one to SourceQueueBad, then poll ResultQueueGood and ResultQueueBad.
3. Observe that ResultQueueGood never receives the forwarded body, so the scenario is killed at its budget with no verdict.
