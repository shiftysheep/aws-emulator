Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__lambda.stream-mapping-at-timestamp-starting-position-rejected
Issue-Key: lambda|DeleteEventSourceMapping|ResourceInUseException
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 3f9268096d7ce99affe2f9b97bb0c7ca7932a35d

# dynamodb__lambda: DeleteEventSourceMapping refuses a steady-state mapping with ResourceInUseException, so a DynamoDB-stream mapping can never be removed

> _Note: this issue was identified against the code base at commit `3f9268096d7ce99affe2f9b97bb0c7ca7932a35d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteEventSourceMapping

## Description
THIS BUNDLE CONTAINS 1 CAUSE.

Cause 1 of 1: DeleteEventSourceMapping refuses a mapping that is in a steady (non-transitional) state, answering ResourceInUseException, so an event source mapping created over a DynamoDB stream can never be deleted and the check aborts before it reaches its own subject (the AT_TIMESTAMP refusal).
Failing check ids: dynamodb__lambda.stream-mapping-at-timestamp-starting-position-rejected.

AWS: Smithy: DeleteEventSourceMapping is DELETE /2015-03-31/event-source-mappings/{UUID} with success code 202 and output EventSourceMappingConfiguration (carrying State); its modeled errors are InvalidParameterValueException (400), ResourceConflictException (409), ResourceInUseException (400), ResourceNotFoundException (404), ServiceException (500) and TooManyRequestsException (429). ResourceInUseException is the refusal for a mapping that is BUSY — one whose State is a transitional value (Creating, Enabling, Disabling, Updating, Deleting). Recorded behavior: a mapping created with Enabled=False over a DynamoDB LatestStreamArn settles in the steady state Disabled, and DeleteEventSourceMapping(UUID=<uuid>) is accepted with 202, after which GetEventSourceMapping answers ResourceNotFoundException and ListEventSourceMappings(FunctionName, EventSourceArn) no longer lists it.
Emulator: that delete is refused with HTTP 400 ResourceInUseException and the message "Cannot delete the event source mapping because it is in use." — the fixed text of a busy-mapping refusal, raised for a mapping that is not busy. The mapping therefore stays listed forever, and the check dies on its cleanup/teardown path instead of grading the AT_TIMESTAMP rejection that follows.
Why: a client can create a DynamoDB-stream event source mapping but never remove it. CloudFormation/CDK/SAM/Terraform stack deletes and any update that replaces a mapping can never converge; a client that correctly retries ResourceInUseException (a transitional-state code) retries forever, because the state it waits to leave is already steady. It also masks every downstream behavior a check wants to exercise after tearing a control mapping down.
Fix: the DeleteEventSourceMapping handler in the lambda service and the event-source-mapping state machine it reads — the in-use refusal must be raised only while the mapping's State is transitional; otherwise the handler must mark the mapping Deleting, answer 202 with the configuration, and remove it so Get answers ResourceNotFoundException and List stops reporting it. The open issue 20261223T035447Z-iam-lambda-logs-sqs-lambda-updateeventsourcemapping-always-refuses-with-resourceinuseexception-so-a.md reports the same unconditional in-use gate on UpdateEventSourceMapping and does not carry this check's replay key; fixing the Update gate alone leaves Delete refused.
Traces: dynamodb__lambda.stream-mapping-at-timestamp-starting-position-rejected.

## Evidence
Behavioral suite replay, service dynamodb__lambda: 36/38 (95%), 2 failed (the other failure is owned by an open issue).

[error] dynamodb__lambda.stream-mapping-at-timestamp-starting-position-rejected
  botocore.errorfactory.ResourceInUseException: An error occurred (ResourceInUseException) when calling the DeleteEventSourceMapping operation: Cannot delete the event source mapping because it is in use.
  What matched first: CreateTable with StreamSpecification {StreamEnabled: true, StreamViewType: NEW_IMAGE}; the role, inline stream-read policy and python3.12 function were created and the function reached Active; CreateEventSourceMapping(FunctionName=<fn>, EventSourceArn=<LatestStreamArn>, BatchSize=10, Enabled=False, StartingPosition="TRIM_HORIZON") was accepted and echoed StartingPosition TRIM_HORIZON.
  failing step: DeleteEventSourceMapping(UUID=<uuid of that control mapping>)
  expected: HTTP 202, then GetEventSourceMapping(UUID) answering ResourceNotFoundException and ListEventSourceMappings(FunctionName=<fn>, EventSourceArn=<stream>) returning [].
  actual:   400 ResourceInUseException "Cannot delete the event source mapping because it is in use." The mapping had been created Enabled=False and had never left its steady state.
  Blocked behind it (not graded): CreateEventSourceMapping with StartingPosition="AT_TIMESTAMP" must be refused InvalidParameterValueException with message "Unsupported starting position for arn type: <stream arn>" and must leave no mapping on the stream.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. CreateTable(TableName=<t>, BillingMode=PAY_PER_REQUEST, KeySchema=[{pk, HASH}], StreamSpecification={StreamEnabled: true, StreamViewType: NEW_IMAGE}); read LatestStreamArn from DescribeTable.
3. Create an execution role Lambda may assume with dynamodb:DescribeStream/GetRecords/GetShardIterator on that stream, and a python3.12 function; wait for State Active.
4. CreateEventSourceMapping(FunctionName=<fn>, EventSourceArn=<LatestStreamArn>, BatchSize=10, Enabled=False, StartingPosition="TRIM_HORIZON") — accepted.
5. DeleteEventSourceMapping(UUID=<uuid from step 4>) — observe 400 ResourceInUseException "Cannot delete the event source mapping because it is in use." instead of 202 followed by the mapping disappearing from GetEventSourceMapping and ListEventSourceMappings.
