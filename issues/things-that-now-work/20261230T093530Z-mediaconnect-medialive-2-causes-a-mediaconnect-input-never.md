Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mediaconnect__medialive.mediaconnect-input-adds-a-managed-flow-output-and-delete-removes-it mediaconnect__medialive.flow-source-decryption-algorithm-outside-aes-set-rejected-on-a-medialive-fed-flow mediaconnect__medialive.mediaconnect-input-without-managed-add-output-right-rejected
Issue-Key: mediaconnect__medialive.mediaconnect-input-adds-a-managed-flow-output-and-delete-removes-it|run#28|AssertionError|assert list(managed) == [input_arn], (
Issue-Key: mediaconnect__medialive.flow-source-decryption-algorithm-outside-aes-set-rejected-on-a-medialive-fed-flow|run#40|AssertionError|assert list(managed) == [input_arn], (
Issue-Key: mediaconnect__medialive.mediaconnect-input-without-managed-add-output-right-rejected|_error#17|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.mediaconnect#MediaConnect
Issue-Trace-Services: com.amazonaws.mediaconnect#MediaConnect com.amazonaws.medialive#MediaLive
Issue-Commit: 7577f6098e0d15c5a939632e09e78666dc0af4ef

# mediaconnect__medialive: 2 causes — a MEDIACONNECT input never adds the managed output to its flow, and CreateInput is not refused when its role lacks mediaconnect:ManagedAddOutput

> _Note: this issue was identified against the code base at commit `7577f6098e0d15c5a939632e09e78666dc0af4ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInput

## Description
The MediaLive <-> MediaConnect managed-output integration is absent from the emulator. Two distinct root causes, both reachable from MediaLive CreateInput with Type=MEDIACONNECT.

Cause 1 of 2: creating a MEDIACONNECT input never adds a managed output to the named MediaConnect flow.
AWS: when MediaLive CreateInput is called with Type=MEDIACONNECT and MediaConnectFlows=[{FlowArn: <flow>}], MediaLive assumes the supplied RoleArn and calls mediaconnect:ManagedAddOutput on that flow, which adds an output to the flow owned by MediaLive. MediaConnect then reports that output back through DescribeFlow: Smithy (com.amazonaws.mediaconnect#Output) declares member MediaLiveInputArn (jsonName mediaLiveInputArn), documented "The input ARN of the MediaLive channel. This parameter is relevant only for outputs that were added by creating a MediaLive input." So after the input settles to State 'DETACHED', DescribeFlow(FlowArn=<flow>).Flow.Outputs contains exactly one entry whose MediaLiveInputArn equals the new input's ARN (arn:aws:medialive:<region>:<account>:input:<id>), and once that input is deleted MediaLive calls ManagedRemoveOutput, so the flow's Outputs no longer carry any MediaLiveInputArn and the flow reads Status 'STANDBY'. The removal half is recorded behavior only (the model states only what the member means).
Emulator: CreateInput succeeds (HTTP 201) and the input settles to 'DETACHED' with MediaConnectFlows listing the flow, but the flow's output set is never touched. DescribeFlow keeps returning a flow with no output carrying MediaLiveInputArn, so the check's poll for the ARN exhausts its 120 s window and fails with "the flow's MediaLive outputs name 0 input ARN(s), expected only the new input". Because the output is never added, the delete-side ManagedRemoveOutput behavior is never exercised either.
Why: a client that wires MediaLive to MediaConnect cannot see the ingest path it just created. Code that reads DescribeFlow to confirm the managed output exists (or waits for it to disappear on input delete, or reads its OutputArn/ListenerAddress to reason about the flow's egress) sees an empty output list forever and either loops to its own timeout or concludes the attachment failed. Flow Status also never moves off its pre-attachment value for the same reason.
Fix: the MediaLive CreateInput handler for Type=MEDIACONNECT must, as part of creating the input, add a MediaLive-owned output to each named flow in MediaConnect state with MediaLiveInputArn set to the new input ARN, and DeleteInput must remove exactly those outputs again; DescribeFlow's serializer must emit the MediaLiveInputArn member on such outputs. This is cross-service state shared between the medialive and mediaconnect crates, so it belongs in whatever the emulator uses for cross-service effects, not in the DescribeFlow read path alone.
Traces: mediaconnect__medialive.mediaconnect-input-adds-a-managed-flow-output-and-delete-removes-it, mediaconnect__medialive.flow-source-decryption-algorithm-outside-aes-set-rejected-on-a-medialive-fed-flow (both fail on the same post-create poll; the second one's later asserts, that the managed output survives a refused UpdateFlowSource and survives re-keying the source to aes192/aes256, are blocked behind it).

Cause 2 of 2: CreateInput with a RoleArn whose policy does not grant mediaconnect:ManagedAddOutput is accepted instead of refused.
AWS: recorded behavior only — the Smithy model lists CreateInput's errors as BadGatewayException(502), BadRequestException(400), ForbiddenException(403), GatewayTimeoutException(504), InternalServerErrorException(500), TooManyRequestsException(429) and does not model this refusal. The recording shows that when the role MediaLive is told to assume may call mediaconnect:ManagedDescribeFlow but not mediaconnect:ManagedAddOutput, CreateInput is refused with error code 'ConflictException' and the message "<flowArn> does not have the rights to ManagedAddOutput on your MediaConnect flows." — the fixed text is " does not have the rights to ManagedAddOutput on your MediaConnect flows.", and its single variable part is the MediaConnect flow ARN taken from the request's MediaConnectFlows[].FlowArn. No input is created (the account lists no input under that name) and no output is added to the flow. After the role is granted ManagedAddOutput, the identical request succeeds and the managed output appears.
Emulator: the request succeeds. The replay records HTTP 201 with a full Input body (Type 'MEDIACONNECT', State 'DETACHED', MediaConnectFlows naming the flow), so the check fails with "expected the call to be refused, but it succeeded". The emulator never evaluates the supplied RoleArn's policy against the managed-output actions, so the rights-gated branch of CreateInput does not exist.
Why: a client cannot test or rely on the permission boundary. A deployment whose IAM role is under-privileged appears to succeed against the emulator and then fails in AWS with a 409 at exactly the point the emulator reported success; conversely, no client can assert the documented refusal. Granting the policy afterwards is indistinguishable from never needing it.
Fix: the MediaLive CreateInput handler's validation for Type=MEDIACONNECT must resolve the request's RoleArn in IAM state, check its attached policies for mediaconnect:ManagedAddOutput on the named flow, and refuse with ConflictException and the message above (flow ARN substituted) before creating any input or output.
Traces: mediaconnect__medialive.mediaconnect-input-without-managed-add-output-right-rejected (its tail then also hits Cause 1: after the policy is granted the flow still lists no MediaLive output).

## Evidence
Cause 1 — expected: after CreateInput(Type=MEDIACONNECT, MediaConnectFlows=[{FlowArn: <flow>}], RoleArn=<role>) settles to State 'DETACHED', DescribeFlow(FlowArn=<flow>).Flow.Outputs has exactly one output whose MediaLiveInputArn == the new input's ARN; after DeleteInput that output is gone and Flow.Status == 'STANDBY'.
Actual: DescribeFlow returns no output carrying MediaLiveInputArn at all, for the whole 120 s poll window.
  AssertionError: the flow's MediaLive outputs name 0 input ARN(s), expected only the new input
  (check_mediaconnect__medialive_mediaconnect_input_adds_a_managed_flow_output_and_delete_removes_it.py:203 and
   check_mediaconnect__medialive_flow_source_decryption_algorithm_outside_aes_set_rejected_on_a_medialive_fed_flow.py:302,
   both asserting `list(managed) == [input_arn]` over `{o['MediaLiveInputArn']: o for o in DescribeFlow(...)['Flow']['Outputs'] if o.get('MediaLiveInputArn')}`)

Cause 2 — expected: CreateInput refused with Error.Code 'ConflictException' and Error.Message '<flowArn> does not have the rights to ManagedAddOutput on your MediaConnect flows.' (fixed text after the ARN; the ARN is the request's MediaConnectFlows[0].FlowArn), no input created, flow unchanged.
Actual: HTTP 201 with an Input body, e.g.
  {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'Input': {'Arn': 'arn:aws:medialive:<region>:<account>:input:<id>', 'Id': '<id>', 'InputClass': 'SINGLE_PIPELINE', 'MediaConnectFlows': [{'FlowArn': 'arn:aws:mediaconnect:<region>:<account>:flow:<flow-id>:<flow-name>'}], 'RoleArn': 'arn:aws:iam::<account>:role/<role-name>', 'State': 'DETACHED', 'Type': 'MEDIACONNECT', ...}}
  AssertionError: expected the call to be refused, but it succeeded
  (check_mediaconnect__medialive_mediaconnect_input_without_managed_add_output_right_rejected.py:110/195; the ids, names and timestamps above are per-run values, not requirements)

## Steps to Reproduce
Cause 1:
1. mediaconnect CreateFlow(Name=<name>, Source={Name: 'contribution', Protocol: 'zixi-push', WhitelistCidr: '203.0.113.0/24'}) -> note FlowArn.
2. iam CreateRole with a trust policy for medialive.amazonaws.com and PutRolePolicy granting mediaconnect:ManagedDescribeFlow, ManagedAddOutput and ManagedRemoveOutput on '*'.
3. medialive CreateInput(Name=<n>, Type='MEDIACONNECT', MediaConnectFlows=[{FlowArn: <FlowArn>}], RoleArn=<role arn>); poll DescribeInput until State == 'DETACHED'.
4. mediaconnect DescribeFlow(FlowArn=<FlowArn>) and look for an output with MediaLiveInputArn == the new input's ARN. Observed: no such output (none of the outputs carry MediaLiveInputArn).
5. medialive DeleteInput(InputId=<id>), poll to State 'DELETED', then DescribeFlow again: AWS has removed the managed output and reports Flow.Status 'STANDBY' — unreachable here because step 4 never produced one.

Cause 2:
1. CreateFlow as above.
2. iam CreateRole trusting medialive.amazonaws.com with a policy granting only mediaconnect:ManagedDescribeFlow (NOT ManagedAddOutput).
3. medialive CreateInput(Name=<n>, Type='MEDIACONNECT', MediaConnectFlows=[{FlowArn: <FlowArn>}], RoleArn=<role arn>). Expected: ConflictException '<FlowArn> does not have the rights to ManagedAddOutput on your MediaConnect flows.' Observed: HTTP 201 and an input is created.
4. medialive ListInputs filtered to the name: AWS lists none; the emulator lists the input it should not have created.
