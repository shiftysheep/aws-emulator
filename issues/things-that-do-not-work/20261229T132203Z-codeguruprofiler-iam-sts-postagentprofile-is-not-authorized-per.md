Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codeguruprofiler__iam__sts.agent-permissions-grant-on-one-group-post-to-other-group-denied
Issue-Key: codeguruprofiler__iam__sts.agent-permissions-grant-on-one-group-post-to-other-group-denied|_denied#18|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {out!r}")
Issue-Finder-Service: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Trace-Services: com.amazonaws.codeguruprofiler#CodeGuruProfiler com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: fd41ee292427ad83f1fcfac7310f658a72dcc039

# codeguruprofiler__iam__sts: PostAgentProfile is not authorized per profiling group — an assumed role granted agentPermissions on one group may post to another group instead of being denied

> _Note: this issue was identified against the code base at commit `fd41ee292427ad83f1fcfac7310f658a72dcc039`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PostAgentProfile

## Description
Cause 1 of 1: a resource-policy grant on one profiling group is honoured for every other group — PostAgentProfile by an assumed role that no policy authorizes for the target group is accepted instead of denied.

AWS: a PutPermission grant is scoped to the profiling group it is made on (its policy statement's Resource is that group's ARN). A role whose only authorization comes from group A's agentPermissions grant has no permission on group B, so PostAgentProfile to group B is refused with AccessDeniedException and the message "User: <assumed-role session ARN> is not authorized to perform: codeguru-profiler:PostAgentProfile on resource: <target group ARN> because no identity-based policy allows the codeguru-profiler:PostAgentProfile action". Fixed text: "User: ", " is not authorized to perform: codeguru-profiler:PostAgentProfile on resource: ", " because no identity-based policy allows the codeguru-profiler:PostAgentProfile action"; the variable parts are the caller's assumed-role session ARN (from the STS AssumeRole response's AssumedRoleUser.Arn) and the target group's ARN (from DescribeProfilingGroup). The denied call records nothing: the target group's profilingStatus.latestAgentProfileReportedAt stays absent, while the granted group's is set by the accepted post. Once group B also grants the role, the identical post is accepted. Smithy: PostAgentProfile (POST /profilingGroups/{profilingGroupName}/agentProfile, success 204) models ResourceNotFoundException(404), ValidationException(400), ThrottlingException(429), InternalServerException(500); the AccessDeniedException envelope and the message wording are recorded behavior only.

Emulator: the post to the ungranted group succeeds — HTTP 204 with an empty body, no error at all. The grant made on the first group is effectively account-wide, so the resource dimension of the authorization decision is not evaluated. Consequently the follow-on expectations (nothing recorded against the ungranted group until it grants the role) are unreachable.

Why: the profiling group's resource policy is the control that keeps one team's agent credentials out of another team's profiling data. A client relying on AWS's behavior assumes a session can only post to groups that named it; here any principal that holds one grant can write agent profiles into every profiling group in the account, polluting other groups' aggregated profiles and recommendations, and a negative test that asserts the denial passes vacuously.

Fix: the authorization stage of the PostAgentProfile handler in the codeguruprofiler service — the caller's identity must be matched against the TARGET group's own resource policy (and the request denied with AccessDeniedException carrying the message above when no statement authorizes codeguru-profiler:PostAgentProfile on that group's ARN), instead of being accepted whenever any group granted the principal.

Traces: codeguruprofiler__iam__sts.agent-permissions-grant-on-one-group-post-to-other-group-denied.

## Evidence
Setup: two profiling groups A and B; an iam role R created with a trust policy allowing the account root; PutPermission(profilingGroupName=A, actionGroup=agentPermissions, principals=[R]); sts AssumeRole(RoleArn=R, RoleSessionName=poster) and a codeguruprofiler client built on those credentials. Positive control: PostAgentProfile to A succeeds.
Expected: PostAgentProfile(profilingGroupName=B, contentType=application/json, agentProfile=<sample>) -> ClientError, Error.Code "AccessDeniedException", Error.Message "User: <AssumedRoleUser.Arn> is not authorized to perform: codeguru-profiler:PostAgentProfile on resource: <B's arn> because no identity-based policy allows the codeguru-profiler:PostAgentProfile action"; and DescribeProfilingGroup(B).profilingStatus.latestAgentProfileReportedAt absent.
Actual: {'ResponseMetadata': {'HTTPStatusCode': 204, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '2', ...}, 'RetryAttempts': 0}} — the post is accepted. AssertionError: "expected a refusal, but the call succeeded" (check line 106 / helper line 34). The session ARN and group ARNs in the expected message are taken from the request and state, not fixed values.

## Steps to Reproduce
1. codeguruprofiler CreateProfilingGroup for two groups, A and B; read B's ARN with DescribeProfilingGroup(B).
2. iam CreateRole(RoleName=R, AssumeRolePolicyDocument allowing arn:aws:iam::<account>:root).
3. codeguruprofiler PutPermission(profilingGroupName=A, actionGroup=agentPermissions, principals=[<R's ARN>]).
4. sts AssumeRole(RoleArn=<R's ARN>, RoleSessionName=poster); build a codeguruprofiler client from the returned credentials.
5. PostAgentProfile(profilingGroupName=A, contentType=application/json, agentProfile=<sample json>) — succeeds (control).
6. PostAgentProfile(profilingGroupName=B, contentType=application/json, agentProfile=<sample json>).
7. Observe HTTP 204; expected AccessDeniedException naming the session ARN, codeguru-profiler:PostAgentProfile and B's ARN, with B's latestAgentProfileReportedAt still absent until PutPermission is also made on B.
