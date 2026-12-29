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
Issue-Commit: 50f741634ae7620b36cbcb33132165675792988a

# CreateChannel never validates the service execution role, answering ResourceNotFoundException for the stream instead of ValidationException

> _Note: this issue was identified against the code base at commit `50f741634ae7620b36cbcb33132165675792988a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChannel

## Description
Cause 1 of 1: CreateChannel with a ServiceExecutionRoleARN that cannot be assumed by the Kinesis service principal.
  AWS:      400, __type 'ValidationException', message "Unable to assume the service execution role. Verify that the role exists and the trust policy allows Kinesis service principal and sts:AssumeRole permissions." — the whole sentence is FIXED text; nothing from the request or from state is interpolated into it. AWS evaluates the channel's service execution role before it reports anything about the streams named in StreamConfigurationList. (Smithy: CreateChannel.ServiceExecutionRoleARN required, @length 1..512, @pattern ^arn:aws[-a-z0-9]*:iam::\d{12}:role/[a-zA-Z_0-9+=,.@\-_/]+$, documented as "The Amazon Resource Name (ARN) of the IAM role that Amazon Kinesis Data Streams assumes to write records to the destination"; CreateChannel's error list includes ValidationException and ResourceNotFoundException, both 400 client errors. The message text is recorded behavior only; Hypothesis: the role-assumability check is ordered ahead of the stream-existence check, which is what the recording shows.)
  Emulator: 400, __type 'ResourceNotFoundException', message "Stream <streamName> under account <accountId> not found." — it never evaluates the service execution role at all and instead reports the first stream in StreamConfigurationList as missing. (The stream name and the all-zeros account id in the served message are per-environment values, not part of any requirement.)
  Why:      the status matches but the error class and the reason do not. A client that branches on __type sees a missing-resource error where AWS reports a validation failure, so retry/remediation logic repairs the wrong thing: it re-creates or re-names the stream, which is not the defect, while the unassumable role is never surfaced and the request can never succeed. Worse, the converse case is unguarded — because the role is never checked, a CreateChannel whose role exists-but-is-untrusted (or does not exist) and whose streams DO exist is accepted by the emulator and a channel AWS would refuse is created, so downstream delivery is modelled as working when in AWS it never starts.
  Fix:      CreateChannel's handler validation: add the service-execution-role check (role exists and its trust policy admits the Kinesis service principal with sts:AssumeRole) emitting ValidationException with AWS's fixed sentence, and order it ahead of the StreamConfigurationList existence lookup that currently produces the ResourceNotFoundException.
  Traces:   kinesis-channel-lifecycle-to-s3#task#1.

Note on existing issues: no open issue carries this replay key (the replay reports owned_by EMPTY and stub_path EMPTY for the cluster). The open channel-related issues 20261202T123100Z-cloudformation-kinesis-5-net-new-causes-a-tag.md and 20261227T121157Z-cloudformation-kinesis-the-aws-kinesis-channel-stacks-roll.md concern CloudFormation-driven channel updates and S3 bucket creation, not CreateChannel's own role validation, and neither names this fixture or step.

## Evidence
Replay of trace set simparity-wire-aws-v1 (134 fixtures, 1061 steps, 1042 passed, 19 mismatched, score 98.2%, bootstrap_signal false, emulator_up true, divergence_count 15).

Fixture kinesis-channel-lifecycle-to-s3, step task#1, operation CreateChannel, verdict mismatch, divergence_key service=kinesis|CreateChannel|status=400->400|keys=$.__type,$.message, affected_count 1, stub_path EMPTY, owned_by EMPTY. Expected status 400, actual status 400 (status correct):
  $.__type  expected 'ValidationException', got 'ResourceNotFoundException'
  $.message expected "Unable to assume the service execution role. Verify that the role exists and the trust policy allows Kinesis service principal and sts:AssumeRole permissions."
            got      "Stream sim2real-probe-kinesis-kinesis-stream-ea479c47 under account 000000000000 not found."
The expected message is entirely fixed text. In the served message the stream name (a generated probe name) and the account id (the emulator's all-zeros ambient account) are per-environment values; the defect is the error class and the rule being reported, not those values.

Model evidence: smithy_query query=operation operation=CreateChannel and query=doc shape=CreateChannelInput member=ServiceExecutionRoleARN, model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json — ServiceExecutionRoleARN required, @length 1..512, @pattern ^arn:aws[-a-z0-9]*:iam::\d{12}:role/[a-zA-Z_0-9+=,.@\-_/]+$, documented as the role Kinesis Data Streams assumes to write records to the destination; CreateChannel errors include ValidationException (client, 400) and ResourceNotFoundException (client, 400).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Call CreateChannel with a well-formed ChannelName, an S3DestinationConfiguration, a StreamConfigurationList naming at least one stream, and a ServiceExecutionRoleARN that matches the modelled pattern but names a role that does not exist or whose trust policy does not allow the Kinesis service principal to sts:AssumeRole.
3. Expect HTTP 400 with __type 'ValidationException' and message "Unable to assume the service execution role. Verify that the role exists and the trust policy allows Kinesis service principal and sts:AssumeRole permissions."; observe HTTP 400 with __type 'ResourceNotFoundException' and "Stream <name> under account <account> not found." instead. Equivalently replay fixture kinesis-channel-lifecycle-to-s3 step task#1 asserting $.__type and $.message.
4. Converse check (same cause): repeat step 2 with an unassumable role but with every stream in StreamConfigurationList already created. Expect the same ValidationException refusal; observe the channel being created successfully.
