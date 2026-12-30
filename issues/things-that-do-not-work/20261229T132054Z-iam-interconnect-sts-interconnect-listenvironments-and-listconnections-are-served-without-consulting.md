Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__interconnect__sts.explicit-deny-on-list-environments-overrides-wildcard-allow-rejected iam__interconnect__sts.list-connections-refused-until-role-policy-grants-it
Issue-Key: iam__interconnect__sts.explicit-deny-on-list-environments-overrides-wildcard-allow-rejected|_denial#21|AssertionError|raise AssertionError(f"the call was expected to be denied, yet answered {out!r}")
Issue-Key: iam__interconnect__sts.list-connections-refused-until-role-policy-grants-it|_refusal#19|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.interconnect#Interconnect com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 978edf67db42a95c75accdb9cdd6561e4a5029c2

# interconnect: ListEnvironments and ListConnections are served without consulting the caller's IAM policy

> _Note: this issue was identified against the code base at commit `978edf67db42a95c75accdb9cdd6561e4a5029c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListEnvironments

## Description
2 causes.

Cause 1 of 2: an explicit Deny on interconnect:ListEnvironments does not refuse the call.
AWS: an explicit Deny always wins over an Allow (including over interconnect:List*). The session is refused with HTTP 403 AccessDeniedException and the message "User: <session-arn> is not authorized to perform: interconnect:ListEnvironments with an explicit deny in an identity-based policy" — fixed text as quoted, with the caller's assumed-role session ARN and the action name; note the explicit-deny form carries no "on resource" clause. Once the Deny statement is removed, the same session lists the Region's environments. Reference: https://docs.aws.amazon.com/IAM/latest/UserGuide/reference_policies_evaluation-logic.html.
Emulator: ListEnvironments answers HTTP 200 with the Region's environment list (e.g. {'environments': [{'environmentId': 'mce-aws-gcp-pdx', ...}]}) despite the explicit Deny.
Why: a client cannot express a guardrail with an explicit Deny — the single policy element customers rely on to make a permission unreachable has no effect.
Fix: the ListEnvironments handler's authorization step in the interconnect service.
Traces: iam__interconnect__sts.explicit-deny-on-list-environments-overrides-wildcard-allow-rejected

Cause 2 of 2: ListConnections is served to a session whose role policy grants it nothing.
AWS: with no statement allowing interconnect:ListConnections, the call is refused with HTTP 403 AccessDeniedException: "User: <session-arn> is not authorized to perform: interconnect:ListConnections ... because no identity-based policy allows the interconnect:ListConnections action"; it starts answering only after the role policy grants that action.
Emulator: the ungranted session answers HTTP 200 with {'connections': []}.
Why: every interconnect read looks permitted, so a caller cannot distinguish "no connections" from "not allowed", and permission rollouts cannot be tested.
Fix: the ListConnections handler's authorization step in the interconnect service.
Traces: iam__interconnect__sts.list-connections-refused-until-role-policy-grants-it

## Evidence
ListEnvironments under an explicit Deny — expected ('AccessDeniedException', 'User: <session-arn> is not authorized to perform: interconnect:ListEnvironments with an explicit deny in an identity-based policy'); got HTTP 200 with the environment list.
ListConnections with no grant — expected an AccessDeniedException refusal; got HTTP 200 {'connections': []}.

## Steps to Reproduce
Cause 1: create a role trusted by the account root whose inline policy Allows interconnect read actions and Denies interconnect:ListEnvironments; AssumeRole; GetEnvironment succeeds, then ListEnvironments -> expect the explicit-deny AccessDeniedException, observe HTTP 200.
Cause 2: create a role trusted by the account root with no interconnect:ListConnections grant; AssumeRole and call ListConnections -> expect AccessDeniedException, observe HTTP 200 with an empty list.
