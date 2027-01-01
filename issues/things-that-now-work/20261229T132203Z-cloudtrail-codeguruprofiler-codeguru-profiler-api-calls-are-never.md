Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__codeguruprofiler.configure-agent-calls-stay-out-of-event-history-while-management-calls-land cloudtrail__codeguruprofiler.get-profile-refused-for-a-group-without-data-is-audited-with-its-error cloudtrail__codeguruprofiler.profiling-group-create-update-delete-land-in-event-history
Issue-Key: cloudtrail__codeguruprofiler.configure-agent-calls-stay-out-of-event-history-while-management-calls-land|run#16|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: cloudtrail__codeguruprofiler.get-profile-refused-for-a-group-without-data-is-audited-with-its-error|run#15|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: cloudtrail__codeguruprofiler.profiling-group-create-update-delete-land-in-event-history|_await_events#10|AssertionError|assert time.monotonic() < deadline, (
Issue-Finder-Service: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Commit: fd41ee292427ad83f1fcfac7310f658a72dcc039

# cloudtrail__codeguruprofiler: CodeGuru Profiler API calls are never delivered to CloudTrail event history, so LookupEvents on EventSource codeguru-profiler.amazonaws.com returns nothing

> _Note: this issue was identified against the code base at commit `fd41ee292427ad83f1fcfac7310f658a72dcc039`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
LookupEvents

## Description
Cause 1 of 1: no CodeGuru Profiler API call is recorded as a CloudTrail management event, so event history holds nothing for a profiling group.

AWS: every CodeGuru Profiler API call is recorded by CloudTrail as a management event with eventSource "codeguru-profiler.amazonaws.com" (https://docs.aws.amazon.com/codeguru/latest/profiler-ug/cloudtrail.html). CreateProfilingGroup, UpdateProfilingGroup and DeleteProfilingGroup are recorded as write events (readOnly false, eventType "AwsApiCall", eventCategory "Management", recipientAccountId the caller's account, awsRegion the call's Region) with requestParameters carrying the members the caller sent (computePlatform on create, agentOrchestrationConfig on update); DescribeProfilingGroup and GetProfile are recorded as reads (readOnly true); a refused GetProfile is recorded with errorCode "NotFoundException" (the service's own refusal code, not the API's ResourceNotFoundException), no errorMessage and no responseElements; and the agent data-plane call ConfigureAgent is NOT recorded in event history by default. Those records are retrievable through cloudtrail LookupEvents with LookupAttributes EventSource=codeguru-profiler.amazonaws.com. Smithy: codeguruprofiler CreateProfilingGroup/UpdateProfilingGroup/DeleteProfilingGroup/GetProfile are the operations exercised; the per-record fields above are recorded behavior only (the CloudTrail record envelope is not in the Smithy model).

Emulator: across all three checks, LookupEvents with that EventSource filter returns an empty Events list for the whole polling budget after the calls were made and acknowledged by the profiler service — "within 30 s event history held only [] for the group" and "within 30 s event history held only [] for the group, expected ['CreateProfilingGroup', 'DeleteProfilingGroup', 'UpdateProfilingGroup']". No profiler event of any name is ever delivered, so none of the downstream record-shape assertions (category, readOnly, errorCode, requestParameters, the ConfigureAgent exclusion) can even be reached.

Why: a client that audits control-plane activity — a compliance query, an event-history console view, a detective control that watches for DeleteProfilingGroup — sees an account in which no CodeGuru Profiler call ever happened. Deletions and permission-affecting updates are invisible, and a refusal that AWS attributes with errorCode NotFoundException cannot be distinguished from a call that never ran.

Fix: the CloudTrail recording path — profiler operations must emit a management-event record into the store LookupEvents reads, with the envelope AWS populates (eventSource, eventName, eventType, eventCategory, readOnly, recipientAccountId, awsRegion, requestParameters, and errorCode for a refused call), and ConfigureAgent/PostAgentProfile must be excluded from event history by default. This spans the codeguruprofiler operation handlers (the emit) and the cloudtrail LookupEvents handler/state (the read).

Traces: the three failing checks listed under trace_ids; each fails on the same empty LookupEvents answer.

## Evidence
Expected: LookupEvents(LookupAttributes=[{EventSource: codeguru-profiler.amazonaws.com}], StartTime=<2 min ago>) returns one record per profiler call made since StartTime — CreateProfilingGroup/UpdateProfilingGroup/DeleteProfilingGroup with readOnly=false, eventType=AwsApiCall, eventCategory=Management, no errorCode, requestParameters naming the group (and computePlatform / agentOrchestrationConfig as sent); DescribeProfilingGroup and GetProfile with readOnly=true; a refused GetProfile additionally with errorCode="NotFoundException", no errorMessage, no responseElements; and NO ConfigureAgent record.
Actual: LookupEvents returns Events=[] for every poll over the whole budget. Assertions raised: "within 30 s event history held only [] for the group" (configure-agent check, line 95), "within 30 s event history held only [] for the group" (get-profile-refused check, line 102), "within 30 s event history held only [] for the group, expected ['CreateProfilingGroup', 'DeleteProfilingGroup', 'UpdateProfilingGroup']" (create-update-delete check, line 69).
The profiler calls themselves succeeded in the same checks (create, update, describe, delete and the GetProfile refusal all answered), so the calls were served but never recorded.

## Steps to Reproduce
1. codeguruprofiler CreateProfilingGroup(profilingGroupName=<g>, computePlatform=Default, clientToken=<uuid>).
2. UpdateProfilingGroup(profilingGroupName=<g>, agentOrchestrationConfig={profilingEnabled: false}).
3. DescribeProfilingGroup(profilingGroupName=<g>), then GetProfile(profilingGroupName=<g>, period=PT5M) (refused ResourceNotFoundException), then DeleteProfilingGroup(profilingGroupName=<g>).
4. cloudtrail LookupEvents(LookupAttributes=[{AttributeKey: EventSource, AttributeValue: codeguru-profiler.amazonaws.com}], StartTime=<before step 1>), paginated.
5. Observe Events is empty; expected one management-event record per call above, with ConfigureAgent absent and the refused GetProfile carrying errorCode NotFoundException.
