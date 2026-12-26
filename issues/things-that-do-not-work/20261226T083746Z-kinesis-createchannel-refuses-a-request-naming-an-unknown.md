Issue-Source: trace-sweep-divergence
Issue-Trace: create-channel-partition-source-name-length-bounds
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-channel-partition-source-name-length-bounds create-channel-s3-tables-bucket-arn-length-bounds
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|CreateChannel|4xx->4xx|$.__type
Issue-Key: kinesis|CreateChannel|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 5fbd468bd771a9b5e95929e85c08409d041264fe

# kinesis CreateChannel refuses a request naming an unknown stream with a service-execution-role ValidationException instead of ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `5fbd468bd771a9b5e95929e85c08409d041264fe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChannel

## Description
Cause 1 of 1: CreateChannel whose StreamConfigurationList names a stream that does not exist in the caller's account is refused with a service-execution-role error instead of the missing-stream error, so both $.__type and $.message are wrong.
  AWS:      400, __type 'ResourceNotFoundException', message "Stream <streamName> under account <accountId> not found." — the fixed text is "Stream ", " under account " and " not found."; the two variable parts are the stream name taken from the request's StreamConfigurationList entry and the 12-digit AWS account id of the caller. AWS resolves the streams the channel is to be built over BEFORE it exercises the service execution role, so a request that names a non-existent stream is answered with the missing-stream refusal whatever the role situation is. (Smithy: CreateChannel.ServiceExecutionRoleARN required, @length 1..512, @pattern ^arn:aws[-a-z0-9]*:iam::\d{12}:role/[a-zA-Z_0-9+=,.@\-_/]+$; StreamConfigurationList required, @length 1..10000; modelled errors include both ResourceNotFoundException and ValidationException, so the status is 400 either way and only the error class distinguishes them. Message text recorded behavior only; the status and error code are taken from the recorded response.)
  Emulator: 400, __type 'ValidationException', message "Unable to assume the service execution role. Verify that the role exists and the trust policy allows Kinesis service principal and sts:AssumeRole permissions." — the missing stream is never reported; the refusal is attributed to the role instead, and the operation never reaches the stream-resolution step.
  Why:      the caller is blamed for the wrong thing in the wrong error family. A client that branches on ResourceNotFoundException to create the missing stream and retry (the normal bootstrap sequence for a channel over a stream) takes no matching branch and instead follows a role/trust-policy remediation path that cannot succeed, because the role is not the problem; it also cannot learn which stream was missing, since the emulator's message names no resource. The same wrong answer masks every CreateChannel probe that depends on reaching stream resolution, which is why two unrelated bounds fixtures (partition-source name, S3 Tables bucket ARN) both land on it.
  Fix:      CreateChannel's handler validation order — the service-execution-role assume check must not run ahead of (or in place of) resolving each StreamConfigurationList entry's stream in the caller's account, and the missing-stream case must be answered ResourceNotFoundException with the "Stream <name> under account <account> not found." template. Hypothesis: the emulator has no way to assume any role, so the role gate fails unconditionally and short-circuits the handler before stream resolution; if so, the gate belongs after resolution and must only fire for a role that genuinely fails its trust check.
  Traces:   create-channel-partition-source-name-length-bounds#task#2 (cluster of 2: also create-channel-s3-tables-bucket-arn-length-bounds#task#3).

Note on existing issues: the open kinesis channel issues (20261202T123100Z-cloudformation-kinesis-5-net-new-causes-a-tag.md, 20261103T071946Z-kinesis-4-net-new-root-causes-listchannels-misclassifies.md) cover channel tag updates, resource policy wording and ListChannels paging; neither carries this replay key (service=kinesis|CreateChannel|status=400->400|keys=$.__type,$.message) and the replay reports owned_by EMPTY for this cluster.

## Evidence
Replay of trace set simparity-wire-aws-v1 (134 fixtures, 1061 steps, 1041 passed, 20 mismatched, score 98.1%, bootstrap_signal false, emulator_up true). Cluster: verdict mismatch, expected_status 400, actual_status 400 — the status is correct, $.__type and $.message both diverge; stub_path and owned_by are EMPTY.

Fixture create-channel-partition-source-name-length-bounds, step task#2, divergence_key service=kinesis|CreateChannel|status=400->400|keys=$.__type,$.message, affected_count 2:
  $.__type  expected 'ResourceNotFoundException', got 'ValidationException'
  $.message expected "Stream sim2real-probe-kinesis-psns-2dbf2030 under account 000000000000 not found."
            got      "Unable to assume the service execution role. Verify that the role exists and the trust policy allows Kinesis service principal and sts:AssumeRole permissions."
  Other member of the cluster: create-channel-s3-tables-bucket-arn-length-bounds#task#3.

Fixed vs variable in the expected message: fixed text "Stream " + <stream name> + " under account " + <12-digit account id> + " not found."; the stream name in the recording (sim2real-probe-kinesis-psns-2dbf2030) is the per-run name from the request's StreamConfigurationList and the account id (000000000000 in this environment) is the caller's account — neither literal is part of the requirement. The emulator's substitute message interpolates nothing at all.

Model evidence: smithy_query query=operation operation=CreateChannel (model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json) — input ChannelName (required, @length 1..128, @pattern ^[a-zA-Z0-9_.-]+$), ServiceExecutionRoleARN (required, @length 1..512, IAM role @pattern), StreamConfigurationList (required, @length 1..10000); errors AccessDeniedException, InvalidArgumentException, KMS*(6), LimitExceededException, ResourceInUseException, ResourceNotFoundException, ValidationException — both candidate classes are modelled at httpError 400, so only $.__type distinguishes the correct refusal.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Call CreateChannel with a well-formed ChannelName and ServiceExecutionRoleARN and a StreamConfigurationList entry naming a stream that does not exist in the account.
3. Expect HTTP 400 with __type 'ResourceNotFoundException' and message "Stream <streamName> under account <accountId> not found.", naming the stream from the request and the caller's 12-digit account id.
4. Observe HTTP 400 with __type 'ValidationException' and "Unable to assume the service execution role. Verify that the role exists and the trust policy allows Kinesis service principal and sts:AssumeRole permissions." — no resource is named.
5. Equivalently replay fixture create-channel-partition-source-name-length-bounds step task#2 and fixture create-channel-s3-tables-bucket-arn-length-bounds step task#3, asserting $.__type and $.message.
6. After the fix, confirm the role-assume refusal still fires for a ServiceExecutionRoleARN whose trust policy genuinely rejects the Kinesis principal, and that it no longer pre-empts stream resolution.
