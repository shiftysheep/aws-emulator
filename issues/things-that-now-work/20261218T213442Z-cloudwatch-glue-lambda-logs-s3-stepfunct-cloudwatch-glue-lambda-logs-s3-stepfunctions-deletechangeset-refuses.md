Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__glue__lambda__logs__s3__stepfunctions.cdk-bootstrapped-sfn-etl-workflow cloudwatch__glue__lambda__logs__s3__stepfunctions.cdk-bootstrapped-sfn-etl-workflow-alarm-echoes-one-minute-period
Issue-Key: cloudwatch__glue__lambda__logs__s3__stepfunctions.cdk-bootstrapped-sfn-etl-workflow|verdict#19|AssertionError|raise AssertionError(self._summary(leg, evidence))
Issue-Key: cloudwatch__glue__lambda__logs__s3__stepfunctions.cdk-bootstrapped-sfn-etl-workflow-alarm-echoes-one-minute-period|verdict#19|AssertionError|raise AssertionError(self._summary(leg, evidence))
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.glue#AWSGlue com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 909e4e0bcf3820693b625b2fee561d7c4359823e

# cloudwatch__glue__lambda__logs__s3__stepfunctions: DeleteChangeSet refuses a change set in execution status EXECUTE_COMPLETE, so the CDK ETL workflow's asset-rebuild redeploy exits 1 and the republished asset never lands

> _Note: this issue was identified against the code base at commit `909e4e0bcf3820693b625b2fee561d7c4359823e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteChangeSet

## Description
Cause 1 of 1: DeleteChangeSet on a change set whose execution has already finished (ExecutionStatus EXECUTE_COMPLETE) is refused with HTTP 400 InvalidChangeSetStatus instead of succeeding with an empty 200. Every `cdk deploy` of an ALREADY-deployed stack begins by deleting the change set the previous deploy left behind, so the second deploy of the CDK Step Functions ETL stack aborts before it submits any change, and the rebuild leg of both long-horizon workflow checks fails (11/12 legs pass; rebuild=FAIL).
Failing check ids: cloudwatch__glue__lambda__logs__s3__stepfunctions.cdk-bootstrapped-sfn-etl-workflow, cloudwatch__glue__lambda__logs__s3__stepfunctions.cdk-bootstrapped-sfn-etl-workflow-alarm-echoes-one-minute-period.

AWS: Smithy (com.amazonaws.cloudformation#CloudFormation): DeleteChangeSet takes ChangeSetName (ChangeSetNameOrId, @required, @length 1..1600) plus optional StackName; DeleteChangeSetOutput has NO members, i.e. an empty 200 body. The operation models exactly one error, InvalidChangeSetStatusException (httpError 400, awsQueryError code InvalidChangeSetStatus), documented as "The specified change set can't be used to update the stack. For example, the change set status might be CREATE_IN_PROGRESS, or the stack status might be UPDATE_IN_PROGRESS" — i.e. the modelled refusal is for a change set that is still IN FLIGHT. The operation's own documentation: "Deletes the specified change set. Deleting change sets ensures that no one executes the wrong change set. If the call successfully completes, CloudFormation successfully deleted the change set." Nothing in the model makes a terminal ExecutionStatus undeletable (the enum is UNAVAILABLE | AVAILABLE | EXECUTE_IN_PROGRESS | EXECUTE_COMPLETE | EXECUTE_FAILED | OBSOLETE). So AWS answers 200 with an empty DeleteChangeSetResult for an executed change set, and `cdk deploy` of an existing stack proceeds to create and execute its new change set.

Emulator: answers HTTP 400 InvalidChangeSetStatus with the message "Cannot delete ChangeSet in execution status EXECUTE_COMPLETE". Fixed text: "Cannot delete ChangeSet in execution status "; the trailing token is the stored ExecutionStatus value taken from the emulator's own change-set state. This wording is the emulator's, not AWS's — AWS returns no error at all for this call. The CDK CLI surfaces that 400 verbatim and exits rc=1 before submitting the rebuilt asset: `cdk deploy <prefix>-main rc=1: Cannot delete ChangeSet in execution status EXECUTE_COMPLETE`.

Why: create / execute / delete is the normal change-set lifecycle and is exactly what every deploy wrapper performs. A client redeploying an existing stack can never make progress: the stack keeps its previous template and status, the republished Lambda directory asset (transformer 2.0.0 in these checks) is never picked up by the state machine, and a client that classifies InvalidChangeSetStatus as "stack busy, retry later" loops forever on a request that can never succeed.

Fix: the DeleteChangeSet handler's execution-status gate and the discardability predicate it applies to the stored change set (CloudFormation crate, ops/delete_change_set.rs, see Traces). A change set whose execution has reached a terminal state (EXECUTE_COMPLETE, EXECUTE_FAILED, OBSOLETE, and AVAILABLE/UNAVAILABLE once creation has settled) must be removed from the change-set store and answered 200 with the empty DeleteChangeSetOutput; the modelled InvalidChangeSetStatusException must be kept only for a change set that is still in flight (creation not settled, or EXECUTE_IN_PROGRESS).

Related open issues that do NOT carry these two checks' replay keys (neither failing check is marked ALREADY FILED or OWNED in this replay): 20261120T150300Z-cloudformation-deletechangeset-refuses-an-executed-change-set-so.md, 20261120T150929Z-cloudformation-s3-deletechangeset-refuses-a-change-set-in.md and 20261121T003214Z-cloudformation-deletechangeset-refuses-an-executed-change-set-so-b908f3.md report the same refusal under the `cloudformation` and `cloudformation__s3` headings; this issue carries the two cross-service CDK ETL workflow checks.

Traces: cloudwatch__glue__lambda__logs__s3__stepfunctions.cdk-bootstrapped-sfn-etl-workflow and cloudwatch__glue__lambda__logs__s3__stepfunctions.cdk-bootstrapped-sfn-etl-workflow-alarm-echoes-one-minute-period, both failing at the `rebuild` leg; handler to inspect: services/service-com-amazonaws-cloudformation-cloudformation/src/ops/delete_change_set.rs.

## Evidence
Behavioral suite replay against the emulator, service heading `cloudwatch__glue__lambda__logs__s3__stepfunctions` (neither check is marked ALREADY FILED or OWNED):

[mismatch] cloudwatch__glue__lambda__logs__s3__stepfunctions.cdk-bootstrapped-sfn-etl-workflow
  AssertionError: LEGS 11/12 PASS | bootstrap=PASS deploy=PASS assets=PASS wiring=PASS logs=PASS metrics=PASS alarm=PASS denial=PASS drift=PASS rebuild=FAIL teardown=PASS toolkit=PASS
  WORKFLOW FAILED at rebuild: cdk deploy <prefix>-main rc=1: Cannot delete ChangeSet in execution status EXECUTE_COMPLETE

[mismatch] cloudwatch__glue__lambda__logs__s3__stepfunctions.cdk-bootstrapped-sfn-etl-workflow-alarm-echoes-one-minute-period
  AssertionError: LEGS 11/12 PASS | bootstrap=PASS deploy=PASS assets=PASS wiring=PASS logs=PASS metrics=PASS alarm=PASS denial=PASS drift=PASS rebuild=FAIL teardown=PASS toolkit=PASS
  WORKFLOW FAILED at rebuild: cdk deploy <prefix>-main rc=1: Cannot delete ChangeSet in execution status EXECUTE_COMPLETE

Expected (AWS): DeleteChangeSet(ChangeSetName=<the executed change set>, StackName=<the stack>) answers HTTP 200 with an empty DeleteChangeSetResult and removes the record, so the redeploy continues: the rebuilt Lambda directory asset is republished, a new change set is created and executed, and the post-rebuild Step Functions execution ends SUCCEEDED with transform.transformer == "2.0.0".
Actual (emulator): HTTP 400 InvalidChangeSetStatus, message "Cannot delete ChangeSet in execution status EXECUTE_COMPLETE"; `cdk deploy` exits 1 and the stack keeps its first-deploy template, so the rebuild leg of the 12-leg workflow fails.

Stack-name prefixes, account, region and request ids are per-run values; the requirement is the empty 200 for DeleteChangeSet on a change set whose execution has reached a terminal status.

## Steps to Reproduce
1. `cdk bootstrap` and `cdk deploy <prefix>-main` the Step Functions ETL app (two Lambda directory assets, a Glue database/table, an S3 data bucket, a CloudWatch metric and alarm). The first deploy succeeds: CreateChangeSet -> ExecuteChangeSet -> stack CREATE_COMPLETE, leaving that change set at ExecutionStatus EXECUTE_COMPLETE.
2. Change one Lambda asset (bump the transformer to 2.0.0) and `cdk deploy <prefix>-main` again.
3. The CLI first calls DeleteChangeSet on the change set left by step 1. AWS answers HTTP 200 with an empty DeleteChangeSetResult; the emulator answers HTTP 400 InvalidChangeSetStatus "Cannot delete ChangeSet in execution status EXECUTE_COMPLETE", so `cdk deploy` exits 1 and nothing is republished.
4. Equivalent minimal path: CreateChangeSet(ChangeSetType=CREATE) -> poll DescribeChangeSet to Status=CREATE_COMPLETE/ExecutionStatus=AVAILABLE -> ExecuteChangeSet -> wait for CREATE_COMPLETE -> DeleteChangeSet on that change set.
5. Re-replay cloudwatch__glue__lambda__logs__s3__stepfunctions.cdk-bootstrapped-sfn-etl-workflow and cloudwatch__glue__lambda__logs__s3__stepfunctions.cdk-bootstrapped-sfn-etl-workflow-alarm-echoes-one-minute-period and confirm the `rebuild` leg passes (12/12 legs).
