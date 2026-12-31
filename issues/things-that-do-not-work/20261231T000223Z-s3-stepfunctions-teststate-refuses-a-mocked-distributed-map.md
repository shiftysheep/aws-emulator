Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__stepfunctions.test-state-distributed-map-reading-s3-rejected-without-a-mock
Issue-Key: sfn|TestState|ValidationException
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: ce459e0900ae840a5c233e2f4bc74f3fe40391a1

# s3__stepfunctions: TestState refuses a mocked Distributed Map with ValidationException 'Mocked result must be an array.'

> _Note: this issue was identified against the code base at commit `ce459e0900ae840a5c233e2f4bc74f3fe40391a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestState

## Description
Cause 1 of 1: TestState rejects a Distributed Map state supplied with a `mock` result and `stateConfiguration.mapItemReaderData`, raising ValidationException instead of running the state on the mocked result.

AWS: recorded behavior only (the Smithy model constrains neither the mock payload nor the Map/Parallel restriction; reference https://docs.aws.amazon.com/step-functions/latest/apireference/API_TestState.html). The recording shows, for a Distributed Map whose ItemReader is `arn:aws:states:::s3:getObject` and whose ResultWriter is `arn:aws:states:::s3:putObject`:
  - without a mock, TestState refuses it with HTTP 400, error code `InvalidDefinition` and the message `TestState API does not support Map or Parallel states. Supported state types include: [Task, Wait, Pass, Succeed, Fail, Choice]` (entirely fixed text — no variable part), writing no objects under the ResultWriter prefix; the same refusal is given for the identical Map fed from its input instead of S3;
  - with `mock={'result': <JSON>}` and `stateConfiguration={'mapItemReaderData': <JSON array>}`, the SAME definition is ACCEPTED: TestState answers status `SUCCEEDED` and `output` equal to the mocked result.

Emulator: the mocked call raises `ValidationException` — `An error occurred (ValidationException) when calling the TestState operation: Mocked result must be an array.` The exception escapes the check (verdict: error), so the mocked Map is never run and no output is produced. The emulator demands the mock's result be an array for a Map state; AWS passes the mocked result through as given.

Why: a client using TestState to unit-test a Distributed Map with a mocked result and mocked item-reader data cannot run it at all — the request is refused for a reason AWS does not apply, so the state's output is never returned and a caller branching on `status`/`output` gets an exception instead.

Fix: the TestState handler's mock validation / state-execution path for Map states — a `mock.result` must be accepted as supplied (no array requirement) and the state run against `stateConfiguration.mapItemReaderData`.

Traces: s3__stepfunctions.test-state-distributed-map-reading-s3-rejected-without-a-mock (the check also grades the unmocked InvalidDefinition refusal wording quoted above and that the refused Map writes no objects; those assertions precede the escaping exception).

## Evidence
botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the TestState operation: Mocked result must be an array.
raised from the check's final call:
  sfn.test_state(definition=<the Distributed Map with ItemReader s3:getObject and ResultWriter s3:putObject>, roleArn=<role>, input='{}', mock={'result': json.dumps({'settled': ['a-1','b-7']})}, stateConfiguration={'mapItemReaderData': json.dumps(<items>)})
Expected: status 'SUCCEEDED' with json.loads(output) == {'settled': ['a-1','b-7']}.
Actual: 400 ValidationException 'Mocked result must be an array.'

## Steps to Reproduce
1. Create an S3 bucket, write input/items.json holding a JSON array, and create a role states.amazonaws.com may assume with s3:GetObject/PutObject/ListBucket on that bucket.
2. Call stepfunctions.test_state with a Distributed Map definition (ItemReader arn:aws:states:::s3:getObject on that key, ItemProcessor ProcessorConfig Mode=DISTRIBUTED, ResultWriter arn:aws:states:::s3:putObject), roleArn=<role>, input='{}', mock={'result': '{"settled": ["a-1", "b-7"]}'}, stateConfiguration={'mapItemReaderData': '<the items array>'}.
Expected: status SUCCEEDED and output == {'settled': ['a-1','b-7']}.
Actual: ValidationException 'Mocked result must be an array.'
