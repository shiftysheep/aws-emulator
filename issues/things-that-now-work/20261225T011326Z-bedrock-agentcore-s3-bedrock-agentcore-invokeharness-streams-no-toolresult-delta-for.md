Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__s3.invoke-harness-s3-skill-fetched-with-execution-role-denied
Issue-Key: bedrock-agentcore__s3.invoke-harness-s3-skill-fetched-with-execution-role-denied|run#50|AssertionError|assert f"The lookout's watchword is {token}." in fetched, (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.s3#AmazonS3
Issue-Commit: 4de41c18eaa6f999092dbbc1a07aeca0adae3068

# bedrock-agentcore: InvokeHarness streams no toolResult delta for an S3 skill, so a skill the harness execution role is allowed to read never reaches the agent

> _Note: this issue was identified against the code base at commit `4de41c18eaa6f999092dbbc1a07aeca0adae3068`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeHarness

## Description
One net-new root cause.

Cause 1 of 1: an S3-sourced harness skill is never fetched or executed, so the invocation streams no tool result.
Failing check ids: bedrock-agentcore__s3.invoke-harness-s3-skill-fetched-with-execution-role-denied
AWS: Smithy (com-amazonaws-bedrockagentcore-amazonbedrockagentcore.json) models InvokeHarness as POST /harnesses/invoke with required harnessArn (query), runtimeSessionId (header X-Amzn-Bedrock-AgentCore-Runtime-Session-Id) and messages, an optional `skills` member (HarnessSkills), and a required streaming output `stream` of InvokeHarnessStreamOutput; that union's `contentBlockDelta` carries HarnessContentBlockDeltaEvent whose delta (HarnessContentBlockDelta) has a `toolResult` member documented as "A tool result delta" (HarnessToolResultBlocksDelta). The model does not state the CONTENT of a tool result, so for that this is recorded behavior only: InvokeHarness(skills=[{"s3":{"uri":"s3://<bucket>/skills/<name>/"}}]) with a user turn asking the agent to load that skill fetches the skill's SKILL.md from S3 USING THE HARNESS EXECUTION ROLE and streams the skill document's text back as contentBlockDelta.delta.toolResult[].text, so the skill's body reaches the agent. The recording's own negative control already behaves correctly here: before the grant, the invocation is refused with runtimeClientError wrapping S3's own `An error occurred (AccessDenied) when calling the ListObjectsV2 operation: User: arn:aws:sts::<account>:assumed-role/<harness-execution-role>/<session> ...` naming s3:ListBucket on the skill bucket — so the emulator does resolve the skill URI to an S3 authorization decision.
Emulator: once the execution role is granted s3:GetObject and s3:ListBucket on that bucket only, the invocation returns HTTP 200 with no stream-level error event — and the stream contains NO toolResult content-block delta at all. Joining every `contentBlockDelta.delta.toolResult[].text` chunk of the stream yields the empty string, so the skill body (the SKILL.md sentence the check wrote to S3) never appears anywhere in the turn. Assertion: `AssertionError: the skill text written to S3 never reached the agent; tool results were ''`.
Why: a client that configures a harness skill relies on the service loading that skill and the agent acting on it; the skill document is the whole contract of the `skills` member. Against the emulator the skills tool never runs, so a caller cannot distinguish "the skill was loaded and used" from "the skill was ignored", and the permission model the emulator DOES enforce (the execution role's S3 read) becomes untestable in its positive direction: the denied case fails and the granted case produces nothing either.
Fix: the harness invocation's agent loop / turn composition for this operation — it must resolve each `skills[].s3.uri` with the harness execution role, read the skill document(s) under that prefix, run the skills tool, and stream the tool's result as a `contentBlockDelta.delta.toolResult[].text` block alongside the assistant text (services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/src/ops/invoke_harness.rs and the harness-invocation state it delegates to).
Related open issue: 20261124T000000Z-bedrock-agentcore-invokeharness-streams-a-fixed-notice-instead-of-the-turns-answer.md reports that the harness turn's assistant TEXT is a fixed "No language model runs in this emulator" notice. It does not carry this check's replay key and says nothing about skills or toolResult deltas, so this cause is filed separately; a fix that makes the harness run its tool loop may close both, but the tool-result stream is a separate observable from the assistant text.
Traces: bedrock-agentcore__s3.invoke-harness-s3-skill-fetched-with-execution-role-denied (the check's refusal phase and its wording assertions all pass; it fails only on the granted-role invocation producing no tool result).

## Evidence
Replay report (simparity-behavioral-aws-v1), service heading `### bedrock-agentcore__s3`.

[mismatch] bedrock-agentcore__s3.invoke-harness-s3-skill-fetched-with-execution-role-denied
  File "check_bedrock_agentcore__s3_invoke_harness_s3_skill_fetched_with_execution_role_denied.py", line 264, in run
    assert f"The lookout's watchword is {token}." in fetched, (
  AssertionError: the skill text written to S3 never reached the agent; tool results were ''

  Expected (AWS): after the harness execution role is granted s3:GetObject/s3:ListBucket on the skill bucket, InvokeHarness(harnessArn=<arn>, runtimeSessionId=<id>, skills=[{"s3":{"uri":"s3://<bucket>/skills/<skill-name>/"}}], messages=[{role:'user', content:[{text:"Load the <skill-name> skill with the skills tool, then tell me the watchword."}]}]) streams a turn that includes contentBlockDelta.delta.toolResult[].text carrying the SKILL.md body, so the skill's sentence appears in the joined tool-result text.
  Actual (emulator): HTTP 200, no stream-level error, and not one toolResult delta in the stream — the joined tool-result text is ''. (The bucket name, the skill token and the session id are per-run values; the requirement is that the skill document fetched with the execution role is streamed as a tool result.)

## Steps to Reproduce
1. Boot the emulator. s3.create_bucket(<bucket>); put_object(Key="skills/<skill-name>/SKILL.md", Body="---\nname: <skill-name>\ndescription: ...\n---\n\nThe lookout's watchword is <token>.\n").
2. iam.create_role trusting bedrock-agentcore.amazonaws.com; attach an inline policy allowing bedrock:InvokeModel* and bedrock-agentcore:* only (no S3).
3. bedrock-agentcore-control.create_harness(harnessName=..., executionRoleArn=<role>, model={"bedrockModelConfig":{"modelId":"us.amazon.nova-micro-v1:0"}}); wait until READY.
4. iam.put_role_policy granting the role s3:GetObject and s3:ListBucket on arn:aws:s3:::<bucket> and arn:aws:s3:::<bucket>/*.
5. bedrock-agentcore.invoke_harness(harnessArn=<arn>, runtimeSessionId=<33-100 chars>, skills=[{"s3":{"uri":"s3://<bucket>/skills/<skill-name>/"}}], messages=[{"role":"user","content":[{"text":"Load the <skill-name> skill with the skills tool, then tell me the watchword."}]}]) and drain the stream.
6. Observe: the stream has no contentBlockDelta.delta.toolResult entry, so the SKILL.md text is absent from the turn. Expected: the skill document's text is streamed as a toolResult delta.
