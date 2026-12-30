Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codeguruprofiler__iam__sts.agent-permissions-grant-on-one-group-post-to-other-group-denied
Issue-Key: codeguruprofiler__iam__sts.agent-permissions-grant-on-one-group-post-to-other-group-denied|_denied#18|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {out!r}")
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.codeguruprofiler#CodeGuruProfiler com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 978edf67db42a95c75accdb9cdd6561e4a5029c2

# codeguruprofiler: PostAgentProfile ignores the profiling group's agentPermissions grant

> _Note: this issue was identified against the code base at commit `978edf67db42a95c75accdb9cdd6561e4a5029c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PostAgentProfile

## Description
1 cause.

Cause 1 of 1: PostAgentProfile accepts a profile for a profiling group whose agentPermissions action group does not name the caller as a principal.

AWS: PutPermission(actionGroup=agentPermissions, principals=[<role-arn>]) grants codeguru-profiler:PostAgentProfile on THAT profiling group only. Posting to a second group that has no such grant is refused with HTTP 403 AccessDeniedException and the message "User: <session-arn> is not authorized to perform: codeguru-profiler:PostAgentProfile on resource: <profiling-group-arn> because no identity-based policy allows the codeguru-profiler:PostAgentProfile action" — fixed text as quoted, with the caller's assumed-role session ARN, the target group's ARN and the action name taken from the request and state. The refused group also records no profile (its latestAgentProfileReportedAt stays unset) until PutPermission names the principal for it too. Reference: https://docs.aws.amazon.com/codeguru/latest/profiler-api/API_PostAgentProfile.html.

Emulator: the post to the ungranted group succeeds with HTTP 204 (empty body).

Why: profiling data can be written into a group the caller was never granted, so group-level isolation between applications/teams does not hold, and a client cannot test that its agent is correctly scoped.

Fix: the PostAgentProfile handler's authorization step in the codeguruprofiler service — consult the target group's agentPermissions principals (and leave the group's reported-at state untouched on refusal).

Traces: codeguruprofiler__iam__sts.agent-permissions-grant-on-one-group-post-to-other-group-denied

## Evidence
Expected: ('AccessDeniedException', 'User: <session-arn> is not authorized to perform: codeguru-profiler:PostAgentProfile on resource: <other-group-arn> because no identity-based policy allows the codeguru-profiler:PostAgentProfile action').
Actual: HTTP 204 success — {'ResponseMetadata': {'HTTPStatusCode': 204, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '2', ...}}}.

## Steps to Reproduce
1. Create two profiling groups; call PutPermission(actionGroup='agentPermissions', principals=[role-arn]) on the FIRST group only.
2. AssumeRole that role and PostAgentProfile to the first group (succeeds, the control).
3. PostAgentProfile to the second group -> expect AccessDeniedException naming codeguru-profiler:PostAgentProfile; observe HTTP 204.
