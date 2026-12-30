Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-runtime__iam__sts.converse-stream-under-an-invoke-model-only-role-denied bedrock-runtime__iam__sts.converse-under-a-response-stream-only-role-denied
Issue-Key: bedrock-runtime__iam__sts.converse-stream-under-an-invoke-model-only-role-denied|_refusal#18|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Key: bedrock-runtime__iam__sts.converse-under-a-response-stream-only-role-denied|_refusal#18|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 978edf67db42a95c75accdb9cdd6561e4a5029c2

# bedrock-runtime: Converse and ConverseStream serve 200 without checking the caller's bedrock action grant

> _Note: this issue was identified against the code base at commit `978edf67db42a95c75accdb9cdd6561e4a5029c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Converse

## Description
2 causes.

Cause 1 of 2: ConverseStream is served to a role that is granted only bedrock:InvokeModel.
AWS: ConverseStream is authorized against bedrock:InvokeModelWithResponseStream on the model resource. A session whose identity policy grants only bedrock:InvokeModel is refused with HTTP 403 AccessDeniedException; the message is "User: <session-arn> is not authorized to perform: bedrock:InvokeModelWithResponseStream on resource: <model-arn> because no identity-based policy allows the bedrock:InvokeModelWithResponseStream action" (fixed text as quoted; the session ARN, the model ARN and the action name come from the request and the caller). Smithy: ConverseStream errors include AccessDeniedException (httpError 403).
Emulator: the call returns HTTP 200 with an application/vnd.amazon.eventstream body (an EventStream of the emulator's canned generation) for the InvokeModel-only role.
Why: a caller testing least-privilege rollouts sees a streaming grant it never has in AWS; denial paths and error handling for 403 are never exercised, and a policy regression passes review.
Fix: the ConverseStream handler's authorization step in the bedrock-runtime service — map the operation to bedrock:InvokeModelWithResponseStream and refuse before any generation is produced.
Traces: bedrock-runtime__iam__sts.converse-stream-under-an-invoke-model-only-role-denied

Cause 2 of 2: Converse is served to a role that is granted only bedrock:InvokeModelWithResponseStream.
AWS: Converse is authorized against bedrock:InvokeModel. A session granted only bedrock:InvokeModelWithResponseStream is refused HTTP 403 AccessDeniedException with "User: <session-arn> is not authorized to perform: bedrock:InvokeModel on resource: <model-arn> because no identity-based policy allows the bedrock:InvokeModel action". Smithy: Converse errors include AccessDeniedException (httpError 403).
Emulator: the call returns HTTP 200 with output.message.content[0].text = 'No language model runs in this emulator.' and stopReason 'end_turn'.
Why: same as above in the non-streaming direction — the two bedrock actions are not distinguished, so neither grant restricts anything.
Fix: the Converse handler's authorization step in the bedrock-runtime service.
Traces: bedrock-runtime__iam__sts.converse-under-a-response-stream-only-role-denied

## Evidence
ConverseStream (role granted only bedrock:InvokeModel) — expected a 403 AccessDeniedException refusal; got {'ResponseMetadata': {'HTTPStatusCode': 200, ...'content-type': 'application/vnd.amazon.eventstream'...}, 'stream': <botocore.eventstream.EventStream ...>}.
Converse (role granted only bedrock:InvokeModelWithResponseStream) — expected a 403 AccessDeniedException refusal; got 200 with {'output': {'message': {'role': 'assistant', 'content': [{'text': 'No language model runs in this emulator.'}]}}, 'stopReason': 'end_turn', ...}.

## Steps to Reproduce
1. Create a role trusted by the account root; attach an inline policy allowing ONLY bedrock:InvokeModel on the foundation-model ARN.
2. AssumeRole and call ConverseStream on that model with the session's credentials -> expect AccessDeniedException, observe HTTP 200 eventstream.
3. Repeat with an inline policy allowing ONLY bedrock:InvokeModelWithResponseStream and call Converse -> expect AccessDeniedException, observe HTTP 200.
