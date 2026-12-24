Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__lambda__logs.e2e-diagnose-onyx-lambda-processing-failure-lifecycle
Issue-Key: dynamodb__lambda__logs.e2e-diagnose-onyx-lambda-processing-failure-lifecycle|_reap_log_group#10|Timeout|return
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 0b816a176df30b6c3a6f0c4d2d329beb428a65da

# dynamodb__lambda__logs: the CloudFormation-deployed Onyx DynamoDB-Streams→Lambda lifecycle still grades no phase — the check is killed at the 60 s cap with no verdict (1 cause)

> _Note: this issue was identified against the code base at commit `0b816a176df30b6c3a6f0c4d2d329beb428a65da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
ONE root cause, grounded in 1 failing check. This replay key has now been filed and closed four times (20261106T020636Z-dynamodb-lambda-logs-the-cloudformation-create-of-the.md, 20261117T213136Z-dynamodb-lambda-logs-the-two-stream-onyx-stream.md, 20261127T090406Z-dynamodb-lambda-logs-the-cloudformation-deployed-onyx-dynamodb.md, 20261206T073912Z-dynamodb-lambda-logs-the-cloudformation-deployed-onyx-dynamodb--r2.md — all status fixed). A resolved issue never covers a failure, and this replay marks the check neither ALREADY FILED nor OWNED, so the still-failing key is reported again. The open issue 20261119T000000Z-cloudformation-independent-stack-resources-come-up-one-window-apart.md names a measured contributor but carries no replay key for this check, so it does not cover it either.

Cause 1 of 4 is the only cause: the six-phase Onyx lifecycle (deploy, setup, pre_invoke, solve, cleanup, destroy) still completes NO phase inside the per-check budget — correction for clarity: this issue carries exactly ONE cause, numbered below as Cause 1 of 1.

Cause 1 of 1: a CloudFormation stack of two stream-enabled DynamoDB tables, an execution role, a Lambda function and two LATEST DynamoDB-Streams event source mappings never progresses far enough for the check to grade a single phase; the harness kills it inside a poll loop. Failing check for this cause: dynamodb__lambda__logs.e2e-diagnose-onyx-lambda-processing-failure-lifecycle.

AWS: the chain real AWS completes end to end is — CreateStack (Smithy: CreateStackInput{StackName required; TemplateBody @length min 1; Capabilities; Parameters; Tags @length 0..50}; errors AlreadyExistsException/InsufficientCapabilitiesException/LimitExceededException/TokenAlreadyExistsException, all httpError 400) followed by DescribeStacks (Smithy: DescribeStacksInput{StackName}, output Stacks, no modeled errors) polled until StackStatus reaches the terminal CREATE_COMPLETE with the template's Outputs published (function name, log group, both table names, both stream ARNs); lambda ListEventSourceMappings reporting exactly the two declared mappings, each with StartingPosition=LATEST (Smithy: EventSourceMappingConfiguration.StartingPosition -> EventSourcePosition enum), BatchSize=1 (@range 1..10000) and MaximumRetryAttempts=3 (@range -1..10000); a write to either table delivering a DynamoDB-Streams record to the function, whose stdout lands in /aws/lambda/<function> so FilterLogEvents reads it back (on a NEW_AND_OLD_IMAGES stream a MODIFY record carries OldImage, an INSERT carries none); UpdateEventSourceMapping(Enabled=false) driving both mappings to State="Disabled" (Smithy: EventSourceMappingConfiguration.State documented as one of Creating/Enabling/Enabled/Disabling/Disabled/Updating/Deleting); DeleteStack reaching DELETE_COMPLETE; and DescribeStackResources on the deleted stack then being refused with error code ValidationError. Timings are recorded behavior only: the check budgets 600 s for stack convergence and 420 s for LATEST-mapping arming, i.e. on AWS each of these stages CONVERGES rather than hangs.

Emulator: the replay reaches none of those assertions. Verdict [mismatch] whose entire detail is "Error: Check timed out after 60.0s" — the check is killed while still inside a poll loop, so the deploy phase's stack-convergence poll, the arming poll (a fresh key per 20 s round), the two re-probes, the live-log diagnosis, the mapping quiesce and the destroy are ALL ungraded. No status, error code or message is produced at all: there is no response to compare. Hypothesis (neither the model nor the recording states it, and the replay output does not narrow it): the long pole is one of the two polls the check enters first — DescribeStacks not reaching a terminal CREATE_COMPLETE with Outputs for this template, or the two LATEST DynamoDB-Streams mappings not arming so no stream record ever reaches the handler's log group — compounded by the per-resource transition windows the previous resolution measured on create and on each dependency level of teardown. Stack, table, function and UUID values and timestamps are per-run and are not the requirement; standing the declared estate up, delivering through it and tearing it down inside a client-sized budget is.

Why: a client deploying this shape gets no usable emulator. A deploy loop polling DescribeStacks for CREATE_COMPLETE, or a stream consumer waiting on its first DynamoDB-Streams record, makes no progress inside the time a client allows, and a hang is strictly worse than a wrong answer because there is no error code to branch on and no partial result to inspect.

Fix: the CloudFormation stack-progression state machine for this resource set (AWS::DynamoDB::Table with StreamSpecification, AWS::IAM::Role, AWS::Lambda::Function, AWS::Lambda::EventSourceMapping) — its per-resource transition windows and the point at which it publishes stack Outputs — together with the Lambda DynamoDB-Streams poller that must arm a LATEST mapping and deliver shard records to the function with the handler's output reaching its CloudWatch Logs group. Three previous fixes closed this key without the check passing, so pin the stage first: re-run this one check with a cap above its own budgets and keep the per-phase journal it registers, then change only the stage the journal names.

Traces: dynamodb__lambda__logs.e2e-diagnose-onyx-lambda-processing-failure-lifecycle ([mismatch], "Check timed out after 60.0s"); template deployments/onyx-stream-handler/template.json.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the booted emulator: 2730/2829 passed (96.5%), 87 mismatched, 12 errored, bootstrap_signal false. Service heading dynamodb__lambda__logs: 8/9 (89%), 1 failed:

  #### [mismatch] dynamodb__lambda__logs.e2e-diagnose-onyx-lambda-processing-failure-lifecycle
  Error: Check timed out after 60.0s

Expected (AWS): all six phases complete and are graded — CreateStack reaches CREATE_COMPLETE and publishes its Outputs; ListEventSourceMappings reports the two declared mappings with (StartingPosition, BatchSize, MaximumRetryAttempts) == (LATEST, 1, 3) for both; both LATEST mappings arm, so each seeded BAT request is processed (MODIFY record carrying OldImage) and each directly-inserted IN_PROGRESS regression request is skipped (INSERT record with no OldImage, handler logging "Skipping record - no OldImage present (event type: INSERT)"); DescribeTable reports StreamViewType NEW_AND_OLD_IMAGES for both tables; UpdateEventSourceMapping(Enabled=false) drives both mappings to State "Disabled"; DeleteStack reaches DELETE_COMPLETE and DescribeStackResources on the deleted stack is then refused with error code ValidationError; a second destroy is a clean no-op.

Actual (emulator): no phase completes, no assertion is reached and no response is returned to compare — the harness kills the check at its 60 s cap while it is still inside a poll loop. The check's own budgets are 600 s for stack convergence and 420 s for mapping arming, so it is sitting in one of those two polls; the phase journal it registers first is the artifact that names which.

Smithy consulted: cloudformation CreateStack (StackName required, TemplateBody @length min 1, Tags @length 0..50, errors AlreadyExists/InsufficientCapabilities/LimitExceeded/TokenAlreadyExists @ 400), DescribeStacks (no modeled errors, paginated on NextToken/Stacks), DescribeStackResources; lambda EventSourceMappingConfiguration (StartingPosition -> EventSourcePosition enum, BatchSize @range 1..10000, MaximumRetryAttempts @range -1..10000, State value set Creating/Enabling/Enabled/Disabling/Disabled/Updating/Deleting).

Prior closures of this same replay key that did not make it pass: 20261106T020636Z, 20261117T213136Z, 20261127T090406Z, 20261206T073912Z (all status fixed).

## Steps to Reproduce
1. Boot the emulator and replay simparity-behavioral-aws-v1.
2. Run the single check dynamodb__lambda__logs.e2e-diagnose-onyx-lambda-processing-failure-lifecycle (template deployments/onyx-stream-handler/template.json) with a cap ABOVE the check's own budgets (> ~1100 s) so it can reach a real verdict instead of the 60 s harness cap, and keep the per-phase journal the check registers first.
3. Deploy phase: CreateStack with the Onyx template (Capabilities=[CAPABILITY_IAM], Parameters Prefix and MetricNamespace), then poll DescribeStacks for a terminal StackStatus. Time how long CREATE_COMPLETE plus the published Outputs take.
4. Arming: write a fresh arm key into each of the two stream-enabled tables and poll /aws/lambda/<function> with FilterLogEvents until a record from BOTH stream ARNs has reached the handler. Time it.
5. Whichever of steps 3 and 4 does not converge inside a client-sized budget is the stage to fix; the printed journal names it.
6. Also exercise the tail the check never reaches: UpdateEventSourceMapping(Enabled=false) on both mappings until State == "Disabled", DeleteStack to DELETE_COMPLETE, then DescribeStackResources on the deleted stack (must be refused with error code ValidationError).
7. Re-replay the id in trace_ids to confirm the fix.
