Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__lambda__logs__sqs.esm-scaling-config-floor-and-overflow-then-clear
Issue-Key: lambda|UpdateEventSourceMapping|ResourceInUseException
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 24af5a461932c8ea5269c68dc50c2f890291b1c3

# lambda: UpdateEventSourceMapping always refuses with ResourceInUseException, so a mapping's ScalingConfig can never be raised or cleared

> _Note: this issue was identified against the code base at commit `24af5a461932c8ea5269c68dc50c2f890291b1c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateEventSourceMapping

## Description
One root cause under the suite's `iam__lambda__logs__sqs` heading.

Cause 1 of 1: UpdateEventSourceMapping refuses a mapping that is not in any transitional state, answering ResourceInUseException, so no property of an existing event source mapping can be updated.
  AWS: Smithy: `UpdateEventSourceMapping` is `PUT /2015-03-31/event-source-mappings/{UUID}` with success code 202 and output `EventSourceMappingConfiguration`, which carries `ScalingConfig`; its modeled errors are `InvalidParameterValueException` (400), `ResourceConflictException` (409), `ResourceInUseException` (400), `ResourceNotFoundException` (404), `ServiceException` (500) and `TooManyRequestsException` (429). ResourceInUseException is the refusal for a mapping that is BUSY — i.e. whose `State` is one of the transitional values (Creating, Enabling, Disabling, Updating, Deleting). Recorded behavior: a mapping created with `Enabled=false` settles in the steady state `Disabled` and accepts updates: `UpdateEventSourceMapping(UUID=<uuid>, ScalingConfig={'MaximumConcurrency': 777})` answers 202 with `ScalingConfig.MaximumConcurrency == 777`, a subsequent `GetEventSourceMapping` reports the same, and `UpdateEventSourceMapping(UUID=<uuid>, ScalingConfig={})` clears the member so neither the response nor a later Get carries `MaximumConcurrency`. (The numbers 777/2 are the replay's values; the requirement is that a steady-state mapping accepts the update and that an empty ScalingConfig clears the member.)
  Emulator: the first UpdateEventSourceMapping against that freshly created, never-enabled mapping is refused `ResourceInUseException: Cannot update the event source mapping because it is in use.` The emulator reaches the in-use refusal for a mapping in a steady state, so the raise-and-clear lifecycle is unreachable. Everything before this point matched: the create echoed the floor `MaximumConcurrency` 2, `MaximumConcurrency=1001` was refused ValidationException with AWS's exact constraint message, and ListEventSourceMappings returned only the floor mapping.
  Why: UpdateEventSourceMapping is how every client changes a live mapping — batch size, batching window, filter criteria, scaling concurrency, enable/disable. If it is permanently refused as in-use, a CloudFormation/CDK/SAM/Terraform update of an `AWS::Lambda::EventSourceMapping` can never converge, and a client that correctly retries ResourceInUseException (a transitional-state code) retries forever because the state it is waiting to leave is already steady.
  Fix: the UpdateEventSourceMapping handler and the event-source-mapping state machine it reads — the in-use refusal must be raised only while the mapping's `State` is transitional, and the handler must otherwise apply the requested members to mapping state (including setting ScalingConfig.MaximumConcurrency and clearing it on an empty ScalingConfig) and answer 202 with the updated configuration. The open issues 20261029T072224Z-lambda-s3-sqs-an-sqs-event-source-mapping.md and 20261029T183635Z-lambda-sns-sqs-sqs-event-source-mappings-never.md are about mappings never INVOKING their function and do not carry this check's replay key.
  Traces: iam__lambda__logs__sqs.esm-scaling-config-floor-and-overflow-then-clear

## Evidence
iam__lambda__logs__sqs.esm-scaling-config-floor-and-overflow-then-clear
  setup that matched AWS: CreateEventSourceMapping(FunctionName=<fn>, EventSourceArn=<queue arn>, Enabled=False, ScalingConfig={'MaximumConcurrency': 2}) accepted and echoed 2; CreateEventSourceMapping with MaximumConcurrency=1001 refused ValidationException with "1 validation error detected: Value '1001' at 'scalingConfig.maximumConcurrency' failed to satisfy constraint: Member must have value less than or equal to 1000"; ListEventSourceMappings returned only the floor mapping.
  failing step: UpdateEventSourceMapping(UUID=<floor uuid>, ScalingConfig={'MaximumConcurrency': 777})
  expected: HTTP 202, response ScalingConfig.MaximumConcurrency == 777, GetEventSourceMapping reflecting it, then UpdateEventSourceMapping(UUID=<uuid>, ScalingConfig={}) dropping MaximumConcurrency
  actual:   botocore.errorfactory.ResourceInUseException: An error occurred (ResourceInUseException) when calling the UpdateEventSourceMapping operation: Cannot update the event source mapping because it is in use.
  (ResourceInUseException is modeled on this operation, but as the refusal for a mapping in a transitional State; the mapping here was created Enabled=false and never left its steady state.)

## Steps to Reproduce
1. Create an SQS queue, an execution role Lambda may assume, and a python3.12 function; wait for the function to reach State 'Active'.
2. CreateEventSourceMapping(FunctionName=<fn>, EventSourceArn=<queue arn>, Enabled=False, ScalingConfig={'MaximumConcurrency': 2}) — accepted, echoes 2.
3. UpdateEventSourceMapping(UUID=<uuid from step 2>, ScalingConfig={'MaximumConcurrency': 777}) — observe ResourceInUseException 'Cannot update the event source mapping because it is in use.' instead of a 202 carrying MaximumConcurrency 777.
4. (Blocked by step 3) UpdateEventSourceMapping(UUID=<uuid>, ScalingConfig={}) must clear MaximumConcurrency from both the response and a later GetEventSourceMapping.
