Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__lambda__s3__sqs.e2e-reconciliation-no-output-lifecycle
Issue-Key: ec2__lambda__s3__sqs.e2e-reconciliation-no-output-lifecycle|phase#4|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS
Issue-Commit: 197bd17188aa05c32f66cde91859fb986581c53f

# ec2__lambda__s3__sqs: the reconciliation estate stack now ends ROLLBACK_COMPLETE, so the lifecycle still stops in its deploy phase

> _Note: this issue was identified against the code base at commit `197bd17188aa05c32f66cde91859fb986581c53f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CreateStack for the reconciliation estate rolls back instead of reaching CREATE_COMPLETE, so phase 1 of 6 fails and no later phase of the scenario is reached. The earlier filing for this check, 20261110T153718Z-ec2-lambda-s3-sqs-the-reconciliation-estate-lifecycle.md (status fixed), recorded the same check never completing a phase as a 60s timeout; the failure has moved from 'never settles' to 'settles in rollback', so the estate is still undeployable and the lifecycle is still ungradable.

AWS: recorded behaviour only - the CloudFormation model states shapes, not which resource types resolve. CreateStack on the reconciliation estate template (the EC2 network facts the scenario asserts on, the Lambda reconciler, the archive S3 bucket declared with a plain DeletionPolicy Delete, and the SQS queues it seeds and drains) reaches CREATE_COMPLETE and publishes its Outputs; the scenario then seeds it, drives two independent reconciliation trials through it, derives the cross-region fault from live reads in a fixed operation sequence, empties the archive bucket in its cleanup phase, and destroys the stack to DELETE_COMPLETE.
Emulator: the stack settles in ROLLBACK_COMPLETE - "[phase 1/6 deploy] stack <name> reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE - read its stack events for the resource that failed" - so the estate never exists and phases 2 through 6 are unreached. The replay output does not name the resource that failed. Hypothesis: an AWS::S3::Bucket resource in the template fails to create, the same shape of failure already reported for many other stacks under open issues such as 20261227T075343Z-cloudformation-s3-a-stack-declaring-an-aws-s3.md; none of those carries this check's replay key, so it is reported here rather than assumed covered.
Why: a client cannot deploy this estate at all. Every resource it declares is rolled back, the failure surfaces only as a rollback with no actionable refusal on any single API call, and none of the reconciliation behaviour the scenario grades is observable.
Fix: the stack-execution path for this resource set - the resource providers the estate depends on must each create successfully so the stack reaches CREATE_COMPLETE, and where a resource genuinely cannot be created its stack event must name it, so a rollback is attributable.
Traces: ec2__lambda__s3__sqs.e2e-reconciliation-no-output-lifecycle.

## Evidence
Check ec2__lambda__s3__sqs.e2e-reconciliation-no-output-lifecycle, verdict [mismatch].

Expected: CreateStack for the reconciliation estate reaches CREATE_COMPLETE and DescribeStacks returns its Outputs, after which the remaining five phases (seed, two trials, the cross-region fault derivation, cleanup and destroy) run in order and the stack reaches DELETE_COMPLETE with nothing left behind.

Actual: AssertionError: [phase 1/6 deploy] stack sim2real-scn-e2erec-<suffix> reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE - read its stack events for the resource that failed. The stack name suffix is a per-run value; the divergence is the terminal ROLLBACK_COMPLETE and the absence of a named failing resource.

## Steps to Reproduce
1. CreateStack with the reconciliation estate template (EC2 network, Lambda reconciler, archive S3 bucket with DeletionPolicy Delete, SQS queues).
2. Poll DescribeStacks: the emulator settles the stack at ROLLBACK_COMPLETE instead of CREATE_COMPLETE.
3. DescribeStackEvents to see which resource failed - the replay output names none.
4. Re-replay ec2__lambda__s3__sqs.e2e-reconciliation-no-output-lifecycle to confirm the fix.
