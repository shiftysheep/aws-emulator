Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes__sqs__stepfunctions.pipes-enrichment-standard-state-machine-rejected-express-accepted
Issue-Key: pipes__sqs__stepfunctions.pipes-enrichment-standard-state-machine-rejected-express-accepted|run#33|AssertionError|assert error_record.get("messageType") == "EnrichmentInvocationFailed", (
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes com.amazonaws.sfn#AWSStepFunctions com.amazonaws.sqs#AmazonSQS
Issue-Commit: 0569627ea2c54297932d4c6b9fa2f4f88aa35d6b

# pipes__sqs__stepfunctions: the enrichment-failure execution-log record names its messageType ENRICHMENT_INVOCATION_FAILED instead of EnrichmentInvocationFailed

> _Note: this issue was identified against the code base at commit `0569627ea2c54297932d4c6b9fa2f4f88aa35d6b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
One net-new root cause (Cause 1 of 1) under the service heading pipes__sqs__stepfunctions.

Cause 1 of 1: when a pipe's enrichment invocation is refused by Step Functions, the pipe writes an execution-log record whose `messageType` is rendered in SCREAMING_SNAKE_CASE (`ENRICHMENT_INVOCATION_FAILED`) instead of the PascalCase name AWS uses (`EnrichmentInvocationFailed`). Failing check id: pipes__sqs__stepfunctions.pipes-enrichment-standard-state-machine-rejected-express-accepted.

AWS: the Smithy model (services/service-com-amazonaws-pipes-pipes/smithy-model/com-amazonaws-pipes-pipes.json) models the log destination and level only — `LogConfiguration.Level` -> `LogLevel` (OFF|ERROR|INFO|TRACE), `CloudwatchLogsLogDestination`, `IncludeExecutionData` -> `IncludeExecutionDataOption (ALL)` — and says nothing about record content, so the record vocabulary is recorded behavior only (documented at https://docs.aws.amazon.com/eventbridge/latest/userguide/eb-pipes-logs.html). A record logged for a failed enrichment carries `messageType: "EnrichmentInvocationFailed"` — fixed text — alongside the per-run `resourceArn`, `timestamp`, `executionId`, `logLevel: "ERROR"`, the `error` sub-object naming the downstream service and its refusal, and `payload`. The surrounding scenario is correct in the emulator: CreatePipe accepts a STANDARD state machine as Enrichment, every record then fails enrichment with the Step Functions refusal and never reaches the target, and the identical wiring with an EXPRESS twin delivers.

Emulator: the record is written, at the right logLevel, with the right executionId/resourceArn/payload and an `error` sub-object that does name the Step Functions refusal — but `messageType` reads `'ENRICHMENT_INVOCATION_FAILED'`. The check asserts on `messageType` and stops there, so the remainder of the scenario's grading (the error sub-object's own members, and the EXPRESS positive leg's delivery assertions) is never reached.

Why: a client that reads pipe execution logs to distinguish an enrichment failure from a target failure selects on `messageType` by its exact AWS name. Against this emulator that selector matches nothing, so an enrichment that is in fact failing every record looks, to any log query, metric filter or alarm, like a pipe with no logged failures at all — while the records sit in the log group under names no AWS-shaped consumer looks for.

Fix: the pipes execution-log record serializer — the `messageType` member must carry the service's PascalCase event names rather than a SCREAMING_SNAKE_CASE rendering of the internal enum variant. This is the same serializer reached from the S3 destination under the `pipes` heading (filed separately there because an issue carries one service token), so the two must be closed together or by one change to that serializer.

Related already-filed work, named rather than relied on: 20261216T220230Z-pipes-sqs-stepfunctions-createpipe-accepts-lambdafunctionparameters-for-a.md and 20261220T104110Z-pipes-sqs-stepfunctions-createpipe-s-wrong-target-parameter.md are open under this same heading but concern CreatePipe parameter refusals, carry neither this check's replay key nor the log-record vocabulary, and do not cover it.

Traces: pipes__sqs__stepfunctions.pipes-enrichment-standard-state-machine-rejected-express-accepted.

## Evidence
Check: pipes__sqs__stepfunctions.pipes-enrichment-standard-state-machine-rejected-express-accepted [mismatch]

Expected (AWS, recorded): the pipe's CloudWatch Logs execution log holds a record with
  messageType == "EnrichmentInvocationFailed"
for each record whose STANDARD state-machine enrichment was refused.

Actual (emulator):
  AssertionError: the logged failure for a STANDARD enrichment must be EnrichmentInvocationFailed, got 'ENRICHMENT_INVOCATION_FAILED'
and the full record the emulator served (ids, arns, timestamps and request ids below are per-run values, not requirements):
  {'resourceArn': 'arn:aws:pipes:<region>:<account>:pipe/<pipe>', 'timestamp': '<ts>', 'executionId': '<uuid>',
   'logLevel': 'ERROR', 'messageType': 'ENRICHMENT_INVOCATION_FAILED',
   'error': {'awsService': 'states', 'httpStatusCode': 400, 'exceptionType': 'BadRequest',
             'resourceArn': 'arn:aws:states:<region>:<account>:stateMachine:<sm>', 'requestId': '<uuid>',
             'message': 'Enrichment invocation failed with error from States: This operation is not supported by this type of state machine …'},
   'payload': '{"Records":[{"messageId":…,"body":…,"eventSource":"aws:sqs",…}]}'}

Only the messageType member diverges: the record is present, at the right level, with the right execution identity and a payload that does carry the source record. No HTTP status or error code diverges anywhere in this check — CreatePipe, CreateStateMachine, CreateLogGroup and the SQS calls all succeed. Because the assertion fires here, the check's later legs (the EXPRESS twin's delivery and the STANDARD pipe's non-delivery to its target) are ungraded.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. sqs:CreateQueue a source queue (VisibilityTimeout 30) and a target queue; sfn:CreateStateMachine one STANDARD state machine; logs:CreateLogGroup a group named /aws/vendedlogs/pipes/<name>.
3. pipes:CreatePipe with Source=<source arn>, Enrichment=<STANDARD state machine arn>, Target=<target arn>, DesiredState=RUNNING, SourceParameters={'SqsQueueParameters':{'BatchSize':1}}, and LogConfiguration={'Level':'ERROR' or 'TRACE','CloudwatchLogsLogDestination':{'LogGroupArn':<log group arn>},'IncludeExecutionData':['ALL']}.
4. Poll pipes:DescribePipe until CurrentState=RUNNING, then sqs:SendMessage one JSON body to the source queue.
5. logs:FilterLogEvents / GetLogEvents on the log group and parse the JSON records.
   Expected: a record with messageType == "EnrichmentInvocationFailed" (logLevel ERROR) describing the Step Functions refusal.
   Actual: the record is there but its messageType reads 'ENRICHMENT_INVOCATION_FAILED'.
6. Re-replay pipes__sqs__stepfunctions.pipes-enrichment-standard-state-machine-rejected-express-accepted.
