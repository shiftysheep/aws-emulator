Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__sts.recursive-scoped-credentials-keep-the-parent-session-token-issue-time
Issue-Key: iam__sts.recursive-scoped-credentials-keep-the-parent-session-token-issue-time|run#41|AssertionError|assert (code, message) == ("AccessDenied", _identity_denial(message, late_arn, role)), (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 29362664935adf2aa519680a64fad689be3968a2

# iam/sts: the AccessDenied message for an assumed-role session refused iam:GetRole stops at '...action' and omits AWS's authorization-details trailer

> _Note: this issue was identified against the code base at commit `29362664935adf2aa519680a64fad689be3968a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRole

## Description
REOPENS 20261119T085411Z-iam-every-accessdenied-refusal-message-stops-at-action.md: its fix left the call refused. That fixed issue's single cause was exactly this — the shared IAM authorization-refusal denial-message builder emitting only the deny-reason sentence and omitting the authorization-details pointer sentence — and it reproduces here on iam:GetRole refused to an sts assumed-role session. It carries none of this check's replay key (its 26 keys are all under the `### iam` heading), so this recorded unit was never covered by it. This is not described as a new defect: it is the same component still truncating. The open issue 20261126T141645Z-iam-2-net-new-causes-the-accessdenied-authorization.md describes the INVERSE for a different denial family (the trailer appended to seven refusals whose recordings carry none) and must keep passing, so the fix has to be per denial recording/class and not a blanket on/off.

ONE root cause, grounded in one failing behavioral check from simparity-behavioral-aws-v1. It is reported under the `### iam__sts` heading, is not marked blocked by an unimplemented scaffold stub, and is owned by no open issue.

=== Cause 1 of 1: an AccessDenied refusal of iam:GetRole for a session principal omits the whole authorization-details pointer sentence ===
AWS: IAM speaks awsQuery (com.amazonaws.iam#AWSIdentityManagementV20100508, 2010-05-08). Smithy: GetRole input RoleName -> roleNameType (@length 1-64, @pattern ^[\w+=,.@-]+$), output Role (required), and the operation models only NoSuchEntityException (awsQueryError NoSuchEntity, httpError 404) and ServiceFailureException (ServiceFailure, 500) — no authorization error. AccessDenied / HTTP 403 is the authorization layer's service-common error and its text is recorded behavior only. The recorded refusal is TWO sentences. Sentence 1, fixed text for the implicit-deny flavour: `User: <caller-arn> is not authorized to perform: iam:GetRole on resource: role <RoleName> because no identity-based policy allows the iam:GetRole action`; its variable parts come from the signed request and emulator state — <caller-arn> is the sts assumed-role ARN that signed the request (arn:aws:sts::<account>:assumed-role/<role>/<session-name>) and <RoleName> is the request's RoleName. Sentence 2, fixed text byte for byte: `. Go to https://us-east-1.console.aws.amazon.com/iam/home?region=us-east-1#/authorization-details/<authorization-id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization-id>` — the us-east-1 host and the `region=us-east-1` query parameter are FIXED text (IAM is global and signed in us-east-1); the only variable part is <authorization-id>, the per-request authorization id from the emulator's own authorization context, repeated in both positions. The check reads that id and the console link back out of the received message, so no concrete per-run id is asserted and none is part of the requirement.
Emulator: HTTP 403 and Error.Code 'AccessDenied' are right, sentence 1 is byte-for-byte right, and then the message ENDS. The whole pointer sentence is absent, so the check's parser finds no link and no authorization id and the comparison differs by exactly that sentence. The allow/deny decision itself is right: the late session, issued after the policy's DateLessThan aws:TokenIssueTime cutoff, is correctly refused, and the earlier legs of the check (the early session and both GetScopedCredentials layers reading the role) converged.
Why: a client relying on AWS's behavior reads the denial text to route an operator to the IAM authorization-details console page, or to extract the authorization id to pass to GetRequestAuthorizationDetails. It gets a string with neither, so policy-troubleshooting tooling built on real AWS loses its only handle on why the request was denied and any assertion on the documented full message fails even though status, code and decision are correct.
Fix: the shared IAM authorization-refusal denial-message builder — the component that renders the AccessDenied body for iam operation handlers (the same one the fix for 20261119T085411Z touched). It must append the pointer sentence for the refusals AWS records with it, including when the caller is an sts assumed-role session and the evaluated resource is named `role <RoleName>`, with the console host and region query parameter pinned to the literal us-east-1 and the authorization id taken from the request's authorization context and repeated in both positions. The deny-reason sentence needs no change.
Traces: iam__sts.recursive-scoped-credentials-keep-the-parent-session-token-issue-time.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 1240/1614 passed (76.8%), 302 mismatched, 72 errored, 0 skipped, bootstrap_signal false. Both iam and sts answer (hundreds of their checks pass).

[mismatch] iam__sts.recursive-scoped-credentials-keep-the-parent-session-token-issue-time, listed under the `### iam__sts` heading.
check_iam__sts_recursive_scoped_credentials_keep_the_parent_session_token_issue_time.py:228
  assert (code, message) == ("AccessDenied", _identity_denial(message, late_arn, role))
AssertionError: GetRole with the late session, issued after the cutoff, gave 'AccessDenied': 'User: arn:aws:sts::<account>:assumed-role/<role>/<late-session> is not authorized to perform: iam:GetRole on resource: role <role> because no identity-based policy allows the iam:GetRole action'

EXPECTED (AWS): HTTP 403, Error.Code 'AccessDenied', Error.Message = 'User: <caller-arn> is not authorized to perform: iam:GetRole on resource: role <RoleName> because no identity-based policy allows the iam:GetRole action. Go to https://us-east-1.console.aws.amazon.com/iam/home?region=us-east-1#/authorization-details/<authorization-id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization-id>'.
ACTUAL (emulator): HTTP 403, Error.Code 'AccessDenied', Error.Message = the deny-reason sentence only, ending at '... allows the iam:GetRole action'.
The account id, the role name, the session name and the authorization id are per-run values filling the template; the two sentences' fixed text and the literal us-east-1 host/region are the requirement. The check's own `_identity_denial()` helper reads the console link and the authorization id out of the RECEIVED message (falling back to '<missing>' when the pointer sentence is absent), so the per-run id is never asserted — expected and received differ by exactly the whole second sentence.

The same divergence is asserted twice in the check, for the late session's own credentials and for the GetScopedCredentials layer derived from it, so it is not specific to one credential kind.

Model grounding — smithy_query query="operation" operation="GetRole" on services/service-com-amazonaws-iam-awsidentitymanagementv20100508/smithy-model/com-amazonaws-iam-awsidentitymanagementv20100508.json: input {RoleName -> roleNameType, required, @length 1-64, @pattern ^[\w+=,.@-]+$}, output {Role required}, errors NoSuchEntityException (client, httpError 404, awsQueryError NoSuchEntity/404) and ServiceFailureException (server, httpError 500, awsQueryError ServiceFailure/500). No authorization error and no message text is modelled, so both quoted sentences are recorded behavior only.

## Steps to Reproduce
1. git_clone the repo, build and boot the emulator from the checkout, then replay simparity-behavioral-aws-v1.
2. iam CreateRole(RoleName=<r>, AssumeRolePolicyDocument=<trust allowing sts:AssumeRole to arn:aws:iam::<account>:root>).
3. iam PutRolePolicy(RoleName=<r>, PolicyName='issued-before-cutoff', PolicyDocument=<Allow sts:GetScopedCredentials on '*'>) so the role can scope credentials but has no iam:GetRole allow yet.
4. sts AssumeRole(RoleArn=<r arn>, RoleSessionName=<early>, DurationSeconds=3600); derive the issue instant from Expiration minus the duration and set cutoff = issue instant + 20s.
5. iam PutRolePolicy again, adding {Effect: Allow, Action: iam:GetRole, Resource: <r arn>, Condition: {DateLessThan: {aws:TokenIssueTime: <cutoff>}}}.
6. Wait until the clock is past the cutoff, then sts AssumeRole(RoleArn=<r arn>, RoleSessionName=<late>, DurationSeconds=3600) so the late session's aws:TokenIssueTime is after the cutoff.
7. With the late session's credentials call iam GetRole(RoleName=<r>). Expect HTTP 403, Error.Code 'AccessDenied', and Error.Message = 'User: arn:aws:sts::<account>:assumed-role/<r>/<late> is not authorized to perform: iam:GetRole on resource: role <r> because no identity-based policy allows the iam:GetRole action. Go to https://us-east-1.console.aws.amazon.com/iam/home?region=us-east-1#/authorization-details/<authorization-id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization-id>'. Observed: the message stops at '... allows the iam:GetRole action' and the whole second sentence is absent.
8. Repeat with the credentials the late session gets from sts GetScopedCredentials(Policy=<Allow iam:GetRole, sts:GetScopedCredentials on '*'>) — the same truncated message comes back.
9. Confirm the inverse family still holds: the seven refusals of 20261126T141645Z-iam-2-net-new-causes-the-accessdenied-authorization.md must still carry NO trailer, so the fix must be per denial recording/class.
10. Re-replay iam__sts.recursive-scoped-credentials-keep-the-parent-session-token-issue-time and confirm it passes.
