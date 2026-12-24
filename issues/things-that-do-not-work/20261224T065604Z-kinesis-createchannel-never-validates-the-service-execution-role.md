Issue-Source: trace-sweep-divergence
Issue-Trace: kinesis-channel-lifecycle-to-s3
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesis-channel-lifecycle-to-s3
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|CreateChannel|4xx->4xx|$.__type
Issue-Key: kinesis|CreateChannel|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 5e74bbd1258f0c9dda4f0472a497e9dfdc61c56c

# kinesis CreateChannel never validates the service execution role, blaming the stream instead

> _Note: this issue was identified against the code base at commit `5e74bbd1258f0c9dda4f0472a497e9dfdc61c56c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChannel

## Description
One root cause, in CreateChannel's input validation.

Cause 1 of 1: CreateChannel does not check that ServiceExecutionRoleARN names a role it can assume, and refuses the call by blaming the stream named in StreamConfigurationList instead.
  AWS:      400 with __type 'ValidationException' and message 'Unable to assume the service execution role. Verify that the role exists and the trust policy allows Kinesis service principal and sts:AssumeRole permissions.' The whole sentence is fixed text — it has no variable part, and in particular it names neither the role nor the stream. Smithy (model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json, query=operation operation=CreateChannel): ServiceExecutionRoleARN is required, @length 1..512, pattern ^arn:aws[-a-z0-9]*:iam::\d{12}:role/[a-zA-Z_0-9+=,.@\-_/]+$, and both ValidationException and ResourceNotFoundException are modelled errors of the operation (client kind, httpError 400 defaulted). The model does not state which check runs first; the recorded response does: with a channel request whose service execution role is not assumable, AWS answers the role ValidationException and says nothing about the stream, so the role check is reached and wins.
  Emulator: 400 with __type 'ResourceNotFoundException' and message 'Stream <streamName> under account <accountId> not found.' — fixed text 'Stream ' / ' under account ' / ' not found.' with the stream name taken from the request's StreamConfigurationList and the account id from the emulator's ambient account state. The service execution role is evidently not validated at all; the handler goes straight to resolving the stream.
  Why:      a client is told the wrong thing to fix. It keys on __type ResourceNotFoundException, which for a channel request means 'create or name the stream correctly', and an orchestrator will loop re-creating or re-resolving a stream while the actual defect is the role's trust policy; a client matching ValidationException (the class that signals 'repair the request, do not retry') never sees it and may retry a permanently failing call. Worse, because the role is never checked, a CreateChannel whose stream DOES exist is accepted with an unassumable ServiceExecutionRoleARN, so the channel is created in a state AWS refuses outright and its delivery then fails later and out of band.
  Fix:      CreateChannel's handler validation — validate ServiceExecutionRoleARN (role exists, and its trust policy admits the Kinesis service principal with sts:AssumeRole) and raise ValidationException with AWS's fixed sentence BEFORE resolving the stream ARNs in StreamConfigurationList; the stream-not-found refusal stays as the later check.
  Traces:   kinesis-channel-lifecycle-to-s3#task#1 (cluster of 1).

Not covered by an open issue carrying this replay key. The open channel-related kinesis issues (20261202T123100Z-cloudformation-kinesis-5-net-new-causes-a-tag.md, 20261103T071946Z-kinesis-4-net-new-root-causes-listchannels-misclassifies.md) concern channel tag updates, resource policies and ListChannels pagination, not CreateChannel's role validation, and none of them carries this fixture/step.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout (134 fixtures, 1061 steps, 1039 passed, 22 mismatched, score 97.9%).

kinesis-channel-lifecycle-to-s3#task#1, divergence key service=kinesis|CreateChannel|status=400->400|keys=$.__type,$.message, verdict 'mismatch', expected_status 400 / actual_status 400:
  $.__type:   value_mismatch (expected 'ValidationException', got 'ResourceNotFoundException')
  $.message:  value_mismatch (expected 'Unable to assume the service execution role. Verify that the role exists and the trust policy allows Kinesis service principal and sts:AssumeRole permissions.', got 'Stream sim2real-probe-kinesis-kinesis-stream-ea479c47 under account 000000000000 not found.')

The status (400) matches; the error code and the message are both wrong. AWS's message is entirely fixed text. In the emulator's message the fixed text is 'Stream ' / ' under account ' / ' not found.'; the stream name (sim2real-probe-kinesis-kinesis-stream-ea479c47) comes from the request and the account id (000000000000) from emulator state — those two values are this run's values, not part of any requirement, and the defect is that this message class is produced at all for a request AWS refuses on the role.

Model evidence: smithy_query query=operation operation=CreateChannel on services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json — input ChannelName (required, @length 1..128, pattern ^[a-zA-Z0-9_.-]+$), ServiceExecutionRoleARN (required, @length 1..512, pattern ^arn:aws[-a-z0-9]*:iam::\d{12}:role/[a-zA-Z_0-9+=,.@\-_/]+$), StreamConfigurationList (required, @length 1..10000); errors include ValidationException and ResourceNotFoundException.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Call CreateChannel with a well-formed ChannelName, an S3DestinationConfiguration, a StreamConfigurationList naming a stream, and a ServiceExecutionRoleARN that is syntactically valid but names a role that cannot be assumed by the Kinesis service principal (no such role, or a role whose trust policy does not allow kinesis + sts:AssumeRole).
3. Expect HTTP 400 with __type 'ValidationException' and message 'Unable to assume the service execution role. Verify that the role exists and the trust policy allows Kinesis service principal and sts:AssumeRole permissions.'
4. Observe HTTP 400 with __type 'ResourceNotFoundException' and a 'Stream <name> under account <account> not found.' message — the role is never examined.
5. Repeat with a stream that DOES exist and the same unassumable role: the call succeeds instead of being refused, confirming the role check is absent rather than merely mis-ordered.
6. Equivalently replay fixture kinesis-channel-lifecycle-to-s3 (task#1).
