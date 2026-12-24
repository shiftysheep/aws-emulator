Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: scheduler__securityagent.securityagent-target-payload-missing-agent-space-id-rejected
Issue-Key: scheduler__securityagent.securityagent-target-payload-missing-agent-space-id-rejected|_refusal#22|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.securityagent#SecurityAgent
Issue-Trace-Services: com.amazonaws.scheduler#AWSChronosService com.amazonaws.securityagent#SecurityAgent
Issue-Commit: 68b18e4029218777a936744d88c9e70f9b4787d7

# scheduler__securityagent: CreateSchedule does not validate a universal target's Target.Input against the target operation's request shape — a payload missing the required AgentSpaceId member is accepted (200) instead of refused with ValidationException

> _Note: this issue was identified against the code base at commit `68b18e4029218777a936744d88c9e70f9b4787d7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
One root cause in the EventBridge Scheduler control plane, grounded in a mismatching check of the simparity-behavioral-aws-v1 replay.

Cause 1 of 1: when Target.Arn names a UNIVERSAL target (arn:aws:scheduler:::aws-sdk:<service>:<operation>), CreateSchedule does not validate the JSON in Target.Input against that operation's request shape, so an Input that omits a required member of the target operation is accepted and a schedule AWS would never have created exists.

AWS: Smithy (scheduler): CreateSchedule.Target -> com.amazonaws.scheduler#Target, member Input -> TargetInput (string, @length min 1); the Target shape's own documentation states that Scheduler supports 'universal targets that you can customize to invoke over 6,000 API operations'. Smithy (securityagent): UpdateAgentSpace input UpdateAgentSpaceInput has agentSpaceId @required (the universal-target payload names shape members, i.e. 'AgentSpaceId'). Error ValidationException -> com.amazonaws.scheduler#ValidationException, errorKind client, httpError 400. AWS resolves the universal target ARN to the target operation's request shape and validates Target.Input against it at CreateSchedule time: an Input that omits a required member of that shape is refused with HTTP 400 ValidationException whose message is the fixed text 'Invalid RequestJson provided. Reason Request payload is missing the following field(s): ' followed by the comma-separated list of the missing REQUIRED member names of the target operation's request shape, terminated by '.' — for aws-sdk:securityagent:updateAgentSpace with a payload carrying only the lower-camel keys the REST wire uses ({"agentSpaceId": ..., "name": ...}) the message is 'Invalid RequestJson provided. Reason Request payload is missing the following field(s): AgentSpaceId.'. Fixed text: everything except the member-name list, which comes from the target operation's shape and the submitted payload. Nothing is created, so a following GetSchedule on that name answers 404 ResourceNotFoundException. The Input whose keys DO match the shape's member names ({"AgentSpaceId": ..., "Name": ...}) is accepted and stored verbatim.
Emulator: CreateSchedule answers HTTP 200 with a ScheduleArn (arn:aws:scheduler:<region>:<account>:schedule/default/<name>) for the payload that omits AgentSpaceId — no Message, no x-amzn-errortype — and the schedule is created, so GetSchedule on that name then succeeds instead of answering ResourceNotFoundException. The Target.Input of a universal target is treated as an opaque blob: its keys are never matched against the named operation's request shape, and the required-member check never runs.
Why: a client is handed a ScheduleArn for a schedule whose every occurrence can only fail, because the payload can never satisfy the target API. On AWS the mistake is reported once, immediately and actionably, as a 400 that names the missing field; on the emulator it surfaces (if at all) as silent non-delivery at invocation time. Any client, IaC tool or test that relies on CreateSchedule rejecting a malformed universal-target payload — in particular one that uses the wire's lower-camel key spelling instead of the shape's member names — gets a success from the emulator and a 400 from AWS, and the accepted schedule also leaks into the account and occupies the name against later creates.
Fix: the universal-target validation in the CreateSchedule handler's validation chain (and the identical chain in UpdateSchedule) — resolve 'arn:aws:scheduler:::aws-sdk:<service>:<operation>' to the target operation's request shape, parse Target.Input as JSON and refuse a payload that omits any @required member of that shape with HTTP 400 ValidationException and the 'Invalid RequestJson provided. Reason Request payload is missing the following field(s): <members>.' message, creating nothing. Adjacent but NOT a duplicate: open issue 20261217T091126Z-scheduler-4-net-new-wire-causes-validation-error.md (its Cause 3) covers an unsupported TEMPLATED parameter BLOCK being accepted, not the contents of Target.Input for a universal target, and carries none of this check's replay key; open issue 20261216T220230Z-scheduler-sqs-stepfunctions-createschedule-accepts-a-states-startsyncexecution.md covers an illegal universal target ARN, not an under-populated payload for a legal one.
Traces: scheduler__securityagent.securityagent-target-payload-missing-agent-space-id-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator: 34/46 checks passed; scheduler__securityagent 4/5.

[mismatch] scheduler__securityagent.securityagent-target-payload-missing-agent-space-id-rejected
The check creates an agent space and an IAM role assumable by scheduler.amazonaws.com with securityagent:UpdateAgentSpace on that space, then calls CreateSchedule twice with Target = {Arn: 'arn:aws:scheduler:::aws-sdk:securityagent:updateAgentSpace', RoleArn: <role>, Input: json.dumps(payload)}.
  - The legal twin, Input = {"AgentSpaceId": <id>, "Name": <name>}, is accepted and GetSchedule reads the Input back verbatim (this part passes).
  - The payload under the wire's lower-camel keys, Input = {"agentSpaceId": <id>, "name": <name>}, which the request shape does not name:
      expected: a refusal — ('ValidationException', 'Invalid RequestJson provided. Reason Request payload is missing the following field(s): AgentSpaceId.')
      actual:   HTTP 200, {'ScheduleArn': 'arn:aws:scheduler:us-west-2:000000000000:schedule/default/sim2real-xsvc-bad-0d7c8e721d36'}
    harness failure: AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'ScheduleArn': '...'}
  - The check's next assertion, that the refused schedule reads back as ResourceNotFoundException from GetSchedule, is therefore never reached; because the create was accepted, GetSchedule on that name succeeds.

The requirements are the HTTP status (400), the error code (ValidationException), the message template above and the absence of any created schedule. The schedule name (sim2real-xsvc-bad-*), the account id, the region, the ARN, the agent space id and the timestamp in the recorded response are per-run values and are not requirements.

## Steps to Reproduce
1. CreateAgentSpace (securityagent) to get an agentSpaceId, and create an IAM role assumable by scheduler.amazonaws.com granting securityagent:UpdateAgentSpace on that space.
2. POST /schedules/<name-a> (scheduler CreateSchedule) with ScheduleExpression 'rate(1 day)', FlexibleTimeWindow {Mode: OFF}, State DISABLED and Target {Arn: 'arn:aws:scheduler:::aws-sdk:securityagent:updateAgentSpace', RoleArn: <role arn>, Input: '{"AgentSpaceId":"<id>","Name":"<space name>"}'} — this must be accepted (it is), and GetSchedule must return the Input verbatim.
3. POST /schedules/<name-b> with the identical Target except Input: '{"agentSpaceId":"<id>","name":"<space name>"}' (the lower-camel wire keys, which the UpdateAgentSpace request shape does not name, so the required member AgentSpaceId is absent).
   - Emulator: HTTP 200 with a ScheduleArn; the schedule is created.
   - Required: HTTP 400 ValidationException (x-amzn-errortype: ValidationException) with Message 'Invalid RequestJson provided. Reason Request payload is missing the following field(s): AgentSpaceId.' and nothing created.
4. GET /schedules/<name-b> — the emulator returns 200 with the schedule body; it must return 404 ResourceNotFoundException because step 3 created nothing.
(Behavioral check: scheduler__securityagent.securityagent-target-payload-missing-agent-space-id-rejected)
