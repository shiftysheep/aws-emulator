Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__lambda__logs.e2e-diagnose-onyx-lambda-processing-failure-lifecycle
Issue-Key: dynamodb__lambda__logs.e2e-diagnose-onyx-lambda-processing-failure-lifecycle|_reap_log_group#10|Timeout|return
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 806c094990d1f283e6b86a26d7b0d5dec326a86c

# dynamodb__lambda__logs: the onyx Lambda-processing-failure diagnose lifecycle reaches no verdict — the deploy/solve scenario is cut off at the 60 s harness cap

> _Note: this issue was identified against the code base at commit `806c094990d1f283e6b86a26d7b0d5dec326a86c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: the end-to-end diagnose lifecycle for a DynamoDB-stream-driven Lambda never produces a verdict — it is still working when the harness cuts it off at 60 s, so none of its phases (deploy, setup, pre_invoke, solve, cleanup, destroy) is ever observed.
AWS: recorded behavior only. The check deploys the onyx-stream-handler CloudFormation template (an IAM role, a Lambda function and two DynamoDB-stream event source mappings over two tables), polls the stack to a terminal state, waits for the LATEST stream mappings to arm, invokes, and then walks a frozen SDK trajectory (lambda GetFunction, GetFunctionConfiguration, ListEventSourceMappings, DynamoDB DescribeTable on both tables) to diagnose the OldImage guard. Against the recording every one of those steps answers, and the estate converges well inside the scenario's own budgets (_STACK_DEADLINE_S 600 s for stack create/delete, _ARMING_DEADLINE_S 420 s for the stream mapping to reach the shard tip).
Emulator: the check produces no assertion result at all; the harness reports 'Check timed out after 60.0s'. Everything the emulator serves up to that point is indistinguishable from 'still deploying', so the specific stalled call is not visible from the replay output — but an emulated control plane has no real provisioning to wait on, and every other phase of this scenario is gated behind the stack reaching a terminal state, so the lifecycle must settle in seconds, not minutes.
Why: every behaviour this scenario covers (stream-driven invocation, the OldImage guard diagnosis, the stream view types the two tables report, the stack's own create/delete) is unobservable. A client driving the same estate — a CDK/CloudFormation deploy of a stream handler, then an invoke, then a teardown — gets no terminal stack state and no delivery in the window any SDK waiter or CI job allows, so the deployment reads as hung rather than failed.
Why this is filed and not deferred as a harness artifact: this project already carries a family of open issues of exactly this shape for other estates (e.g. 20261118T133637Z-cloudwatch-dynamodb-lambda-the-lambda-logging-permission-boundary.md, 20261208T182706Z-dynamodb-glue-iam-the-dynamodb-target-createcrawler-permission.md, 20261220T044428Z-dynamodb-lambda-lambda-function-packaging-its-own-vendored-boto3-never.md). None of them carries this check's replay key and the suite does not mark this failure owned, so it is net-new. Related but distinct: 20261029T180026Z-dynamodb-lambda-logs-cloudwatch-logs-subscription-filter-never-invokes-its-lambda.md covers a Logs subscription filter, not this stack.
Fix: whichever leg of this estate does not converge — the CloudFormation provider set that creates this template's AWS::IAM::Role / AWS::Lambda::Function / AWS::Lambda::EventSourceMapping and the stack state machine that must reach a terminal status, and the DynamoDB-stream event source mapping arming that must start delivering once the mapping is ENABLED. The first step for a fixer is to deploy deployments/onyx-stream-handler/template.json by hand and record which call stops answering.
Traces: dynamodb__lambda__logs.e2e-diagnose-onyx-lambda-processing-failure-lifecycle.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1), service heading '### dynamodb__lambda__logs':

[mismatch] dynamodb__lambda__logs.e2e-diagnose-onyx-lambda-processing-failure-lifecycle
  Error: Check timed out after 60.0s

Expected: the scenario walks its six declared phases (deploy, setup, pre_invoke, solve, cleanup, destroy) and asserts its frozen SDK trajectory — lambda GetFunction, lambda GetFunctionConfiguration, lambda ListEventSourceMappings, dynamodb DescribeTable on the requests and regression tables. Actual: no phase reports a result; the run is terminated at the 60 s cap with no assertion having been reached, so every claim in the scenario is unproven. The scenario's own budgets (_STACK_DEADLINE_S = 600, _ARMING_DEADLINE_S = 420, _ARMING_ROUND_S = 20) show it expects a converging estate, not a stalled one.

## Steps to Reproduce
1. Boot the emulator.
2. Deploy services/.../checks deployments/onyx-stream-handler/template.json via CloudFormation CreateStack (IAM role, Lambda function, two AWS::Lambda::EventSourceMapping resources over two DynamoDB stream-enabled tables) and poll DescribeStacks for a terminal status. Record how long it takes and which resource, if any, never leaves its in-progress state.
3. Once (if) the stack is CREATE_COMPLETE, write an item to the requests table and wait for the LATEST stream mapping to deliver to the function; record whether a delivery ever happens.
4. Replay dynamodb__lambda__logs.e2e-diagnose-onyx-lambda-processing-failure-lifecycle and observe 'Check timed out after 60.0s' with no phase result.
5. After the fix, re-replay that check: it must reach its deploy/setup/pre_invoke/solve/cleanup/destroy phases and assert its SDK trajectory inside the harness cap.
