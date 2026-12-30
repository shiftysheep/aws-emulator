Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: grafana__sts.session-policy-without-list-versions-denied
Issue-Key: grafana__sts.session-policy-without-list-versions-denied|_refusal#17|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {detail!r}")
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.grafana#AWSGrafanaControlPlane com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 978edf67db42a95c75accdb9cdd6561e4a5029c2

# grafana: ListVersions is served to a session whose session policy does not allow it

> _Note: this issue was identified against the code base at commit `978edf67db42a95c75accdb9cdd6561e4a5029c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListVersions

## Description
1 cause.

Cause 1 of 1: Managed Grafana does not evaluate the caller's AssumeRole session policy, so an action the scope-down omits is still served.

AWS: a session of a role allowed grafana:* whose AssumeRole `Policy` allows only grafana:ListWorkspaces may list workspaces and is refused ListVersions with HTTP 403 AccessDeniedException: "User: <session-arn> is not authorized to perform: grafana:ListVersions on resource: arn:<partition>:grafana:<region>:<account>:/versions because no session policy allows the grafana:ListVersions action". Fixed text: "User: ", " is not authorized to perform: ", " on resource: ", " because no session policy allows the ", " action"; the session ARN, partition, region, account and action name come from the request. A twin session of the same role WITHOUT a session policy is allowed the identical call (the check's control). Reference: https://docs.aws.amazon.com/IAM/latest/UserGuide/access_policies.html#policies_session.

Emulator: the narrowed session's ListVersions returns HTTP 200 with {'grafanaVersions': ['9.4', '10.4', '12.4', '13.2']}.

Why: a client narrowing a session for a Grafana workflow gets no narrowing; least-privilege tests pass against the emulator and fail in AWS, and the 403 branch is never exercised.

Fix: the ListVersions handler's authorization step in the grafana service — evaluate the request's session policy.

Traces: grafana__sts.session-policy-without-list-versions-denied

## Evidence
Expected: ('AccessDeniedException', 'User: <session-arn> is not authorized to perform: grafana:ListVersions on resource: arn:<partition>:grafana:<region>:<account>:/versions because no session policy allows the grafana:ListVersions action').
Actual: HTTP 200 {'grafanaVersions': ['9.4', '10.4', '12.4', '13.2']}.

## Steps to Reproduce
1. Create a role trusted by the account root allowed grafana actions broadly.
2. AssumeRole with Policy allowing only grafana:ListWorkspaces; confirm ListWorkspaces works (control).
3. Call ListVersions with that session -> expect AccessDeniedException with the session-policy message; observe HTTP 200 and a version list.
