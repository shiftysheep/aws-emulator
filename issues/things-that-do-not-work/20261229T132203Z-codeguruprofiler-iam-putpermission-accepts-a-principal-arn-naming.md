Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codeguruprofiler__iam.put-permission-principal-role-never-created-rejected
Issue-Key: codeguruprofiler__iam.put-permission-principal-role-never-created-rejected|_rejection#15|AssertionError|raise AssertionError(f"expected the grant to be refused, but it was accepted: {answer!r}")
Issue-Finder-Service: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Trace-Services: com.amazonaws.codeguruprofiler#CodeGuruProfiler com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: fd41ee292427ad83f1fcfac7310f658a72dcc039

# codeguruprofiler__iam: PutPermission accepts a principal ARN naming a role that was never created instead of refusing it with ValidationException

> _Note: this issue was identified against the code base at commit `fd41ee292427ad83f1fcfac7310f658a72dcc039`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutPermission

## Description
Cause 1 of 1: PutPermission does not resolve its principals against IAM, so a grant naming a role ARN that does not exist is written instead of refused.

AWS: PutPermission resolves every entry of principals in IAM before writing the resource policy. A principal ARN that names no existing identity is refused with ValidationException (HTTP 400) and the message "One or more invalid Principal ARNs in the request"; the group's policy is left untouched (GetPolicy still carries no policy, or the previous revision, and revisionId is unchanged). The fixed text of that message is the whole sentence — it names no ARN, so nothing in it comes from the request. A list of real role ARNs is accepted; a mixed list containing one unresolvable ARN is refused as a whole. Smithy: PutPermission (PUT /profilingGroups/{profilingGroupName}/policy/{actionGroup}) declares errors ConflictException(409), InternalServerException(500), ResourceNotFoundException(404), ThrottlingException(429) and ValidationException(400); principals is a required list of length 1..50. The message wording is recorded behavior only.

Emulator: the grant is accepted. PutPermission(profilingGroupName=<group>, actionGroup=agentPermissions, principals=[arn:aws:iam::<account>:role/<never-created-role>]) answers HTTP 200 with a policy document whose Statement.Principal.AWS is that nonexistent role ARN and a fresh revisionId, e.g. Principal {"AWS": "arn:aws:iam::000000000000:role/sim2real-xsvc-cgp-ghost-..."} with Action [codeguru-profiler:ConfigureAgent, codeguru-profiler:PostAgentProfile]. No ValidationException is raised, and the policy is persisted, so the follow-on expectations (an untouched policy after the refusal, and the same refusal for a mixed real+nonexistent list leaving the earlier revision in place) are unreachable.

Why: a client relying on AWS's behavior treats a successful PutPermission as proof that the principal it named exists and will be able to call ConfigureAgent/PostAgentProfile. Here a typo'd or deleted role ARN is silently recorded as an agent grant: the group reports a policy that grants an identity nobody can assume, infrastructure-as-code converges on a grant AWS would have rejected, and the grant list drifts from the IAM identities that actually exist.

Fix: the validation stage of the PutPermission handler in the codeguruprofiler service — each principal must be resolved against the IAM store before the policy is written, and an unresolvable entry must short-circuit the whole request with ValidationException (400) carrying "One or more invalid Principal ARNs in the request", leaving the stored policy and revisionId unchanged.

Traces: codeguruprofiler__iam.put-permission-principal-role-never-created-rejected.

## Evidence
Expected: PutPermission(profilingGroupName=<g>, actionGroup=agentPermissions, principals=[<role ARN never created>]) -> ClientError, Error.Code "ValidationException", Error.Message "One or more invalid Principal ARNs in the request" (HTTP 400), and GetPolicy(<g>) still carries no policy.
Actual: HTTP 200 with the grant written —
{'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'policy': '{\n  "Version" : "2012-10-17",\n  "Statement" : [ {\n    "Sid" : "agentPermissions-statement",\n    "Effect" : "Allow",\n    "Principal" : {\n      "AWS" : "arn:aws:iam::000000000000:role/sim2real-xsvc-cgp-ghost-287a1cc0d666"\n    },\n    "Action" : [ "codeguru-profiler:ConfigureAgent", "codeguru-profiler:PostAgentProfile" ],\n    "Resource" : "arn:aws:codeguru-profiler:us-west-2:000000000000:profilingGroup/sim2real-xsvc-cgp-pr-e0e4fc6c7d5f"\n  } ]\n}', 'revisionId': '5b98ac49-...'}
AssertionError: "expected the grant to be refused, but it was accepted" (check line 111 / helper line 38). The account id, role name, group name and revisionId above are this run's values; the requirement is the refusal class, status and message sentence.

## Steps to Reproduce
1. codeguruprofiler CreateProfilingGroup(profilingGroupName=<g>).
2. Build a role ARN that was never created: arn:aws:iam::<account>:role/<unique-name> (do not call iam CreateRole for it).
3. PutPermission(profilingGroupName=<g>, actionGroup=agentPermissions, principals=[<that ARN>]).
4. Observe HTTP 200 and a written policy; expected ValidationException / 400 with "One or more invalid Principal ARNs in the request".
5. GetPolicy(profilingGroupName=<g>) — expected to carry no policy; the emulator returns the written grant.
6. Also: with two real iam-created roles the grant must be accepted, and a mixed list [<real role ARN>, <nonexistent ARN>] must be refused the same way and leave the previous revisionId in place.
