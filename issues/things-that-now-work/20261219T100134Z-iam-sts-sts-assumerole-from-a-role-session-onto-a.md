Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__sts.role-session-assume-role-on-a-service-linked-role-rejected
Issue-Key: iam__sts.role-session-assume-role-on-a-service-linked-role-rejected|run#29|AssertionError|assert (code, message) == ("AccessDenied", _assume_denial(message, hop_arn, slr_arn)), (
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: bfe7a7676ce86f34fff0d5ad1432f4915f85434c

# sts AssumeRole from a role session onto a service-linked role: the AccessDenied message stops at the role ARN and omits AWS's authorization-details pointer sentence

> _Note: this issue was identified against the code base at commit `bfe7a7676ce86f34fff0d5ad1432f4915f85434c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRole

## Description
ONE net-new root cause, grounded in one failing behavioral check of simparity-behavioral-aws-v1 reported under the `### iam__sts` heading. It is not marked blocked by an unimplemented scaffold stub and is OWNED by no open issue.

Related open issues that do NOT carry this check's replay key (named here only so the fixer sees the family, not because they cover it): 20261216T210048Z-sts-assumerole-denials-omit-aws-s-per-request.md (same omission, but its keys are all under the `### sts` heading), 20261218T144343Z-iam-sts-the-accessdenied-message-for-an-assumed.md (same omission on iam:GetRole), and the INVERSE family 20261218T080313Z-lambda-sns-sqs-sts-assumerole-trust-policy-denial-appends-the-authorization.md / 20261218T091530Z-iam-lambda-sts-sts-assumerole-on-a-role-that-does-not.md / 20261218T091530Z-lambda-rds-secretsmanager-sts-assumerole-on-a-service-principal-only-trust.md / 20261218T095935Z-redshift-sqs-the-sts-assumerole-accessdenied-message-for.md, where the trailer is appended to recordings that carry none. Those must keep passing, so the fix has to be per denial recording/class and not a blanket on/off switch.

=== Cause 1 of 1: the AccessDenied refusal of sts:AssumeRole on a service-linked role omits the whole authorization-details pointer sentence ===
AWS: sts speaks awsQuery (com.amazonaws.sts#AWSSecurityTokenServiceV20110615, 2011-06-15). Smithy: AssumeRole input {RoleArn -> arnType required @length 20-2048, RoleSessionName -> roleSessionNameType required @length 2-64 @pattern ^[\w+=,.@-]*$, DurationSeconds -> roleDurationSecondsType @range 900-43200}; its modelled errors are ExpiredTokenException, InvalidContextAssertionException, MalformedPolicyDocumentException, PackedPolicyTooLargeException and RegionDisabledException only — no authorization error is modelled, so AccessDenied / HTTP 403 is the authorization layer's service-common error and its text is recorded behavior only. A service-linked role trusts ONLY its own service principal (IAM writes Principal {"Service": "<service>.amazonaws.com"} and nothing else), so another principal is refused however permissive its identity policy is — the decision the emulator reaches is correct. The recorded refusal message is TWO sentences. Sentence 1, fixed text: `User: <caller-arn> is not authorized to perform: sts:AssumeRole on resource: <role-arn>`, whose variable parts come from the signed request and emulator state — <caller-arn> is the assumed-role ARN that signed the call (arn:aws:sts::<account>:assumed-role/<role>/<session-name>) and <role-arn> is the request's RoleArn. Sentence 2, fixed text byte for byte: `. Go to <console-authorization-details-url> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization-id>` — the only variable parts are the console URL and <authorization-id>, taken from the emulator's own per-request authorization context; the check reads both back out of the RECEIVED message, so no per-run id or host is asserted and neither is part of the requirement.
Emulator: HTTP 403 and Error.Code 'AccessDenied' are right and sentence 1 is byte-for-byte right, and then the message ENDS at the role ARN — without even the sentence-terminating period. The entire pointer sentence is absent, so the check's parser finds neither a link nor an authorization id and the comparison differs by exactly that sentence.
Why: a client relying on AWS's behavior reads this denial text to route an operator to the IAM authorization-details console page, or to extract the authorization id to pass to GetRequestAuthorizationDetails. It receives a string with neither, so policy-troubleshooting tooling written against real AWS loses its only handle on why the chained AssumeRole was denied, and any assertion on the documented full message fails even though status, code and decision are correct.
Fix: the shared sts authorization-refusal denial-message builder — the component that renders the AccessDenied body for the AssumeRole handler. It must append the pointer sentence for the refusals AWS records with it, including when the caller is an sts assumed-role session and the target is a service-linked role under /aws-service-role/<service>.amazonaws.com/, with the console URL and the authorization id taken from the request's authorization context and the id repeated in both positions. The deny-reason sentence itself needs no change.
Traces: iam__sts.role-session-assume-role-on-a-service-linked-role-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 347/435 passed (79.8%), 79 mismatched, 9 errored, 0 skipped, bootstrap_signal false. Both iam and sts answer (hundreds of sts checks pass; iam__sts 1/5).

[mismatch] iam__sts.role-session-assume-role-on-a-service-linked-role-rejected, listed under the `### iam__sts` heading.
check_iam__sts_role_session_assume_role_on_a_service_linked_role_rejected.py:164
  assert (code, message) == ("AccessDenied", _assume_denial(message, hop_arn, slr_arn))
AssertionError: assuming the service-linked role from a role session gave 'AccessDenied': 'User: arn:aws:sts::<account>:assumed-role/<caller-role>/<session> is not authorized to perform: sts:AssumeRole on resource: arn:aws:iam::<account>:role/aws-service-role/autoscaling.amazonaws.com/AWSServiceRoleForAutoScaling_<suffix>'

EXPECTED (AWS): HTTP 403, Error.Code 'AccessDenied', Error.Message = 'User: <caller-session-arn> is not authorized to perform: sts:AssumeRole on resource: <service-linked-role-arn>. Go to <console-authorization-details-url> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization-id>'.
ACTUAL (emulator): HTTP 403, Error.Code 'AccessDenied', Error.Message = the deny-reason sentence only, ending at the role ARN with no terminating period and no second sentence.
The account id, the caller role name, the session name, the AWSServiceRoleForAutoScaling_ custom suffix and the authorization id are per-run values filling the template; the two sentences' fixed text is the requirement. The check's own `_assume_denial()` helper regex-extracts the console link and the authorization id from the RECEIVED message (falling back to '<missing>' when the pointer sentence is absent), so no per-run value is asserted — expected and received differ by exactly the whole second sentence.

The check's positive control converged: the same session, under the same inline policy allowing sts:AssumeRole on both ARNs, successfully assumed the sibling role that trusts arn:aws:iam::<account>:root, and the service-linked role created by iam CreateServiceLinkedRole came back with Principal == {"Service": "autoscaling.amazonaws.com"} as AWS does. Only the refusal's message text diverges.

Model grounding — smithy_query query="operation" operation="AssumeRole" on services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/smithy-model/com-amazonaws-sts-awssecuritytokenservicev20110615.json: input {RoleArn required arnType @length 20-2048, RoleSessionName required @length 2-64 @pattern ^[\w+=,.@-]*$, DurationSeconds @range 900-43200, ...}, errors ExpiredTokenException (400), InvalidContextAssertionException (400), MalformedPolicyDocumentException (400), PackedPolicyTooLargeException (400), RegionDisabledException (403). No authorization error and no message text is modelled, so both quoted sentences are recorded behavior only.

## Steps to Reproduce
1. git_clone the repo, build and boot the emulator from the checkout, then replay simparity-behavioral-aws-v1.
2. iam CreateServiceLinkedRole(AWSServiceName='autoscaling.amazonaws.com', CustomSuffix=<suffix>) and confirm with iam GetRole that its AssumeRolePolicyDocument trusts only {"Service": "autoscaling.amazonaws.com"}.
3. iam CreateRole twice (a target role and a caller role), each with a trust policy allowing sts:AssumeRole to arn:aws:iam::<account>:root.
4. iam PutRolePolicy on the caller role: {Effect: Allow, Action: sts:AssumeRole, Resource: [<service-linked-role-arn>, <target-role-arn>]}.
5. sts AssumeRole(RoleArn=<caller-role-arn>, RoleSessionName=<session>, DurationSeconds=900) and build a client from the returned credentials.
6. Positive control: with those credentials call sts AssumeRole(RoleArn=<target-role-arn>, RoleSessionName='chained', DurationSeconds=900) — it succeeds, as on AWS.
7. With the same credentials call sts AssumeRole(RoleArn=<service-linked-role-arn>, RoleSessionName='chained', DurationSeconds=900). Expect HTTP 403, Error.Code 'AccessDenied', Error.Message = 'User: arn:aws:sts::<account>:assumed-role/<caller-role>/<session> is not authorized to perform: sts:AssumeRole on resource: <service-linked-role-arn>. Go to <console-authorization-details-url> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization-id>'. Observed: the message stops at the role ARN; the whole second sentence (and its leading period) is absent.
8. Confirm the inverse family still holds — the AssumeRole refusals of 20261218T080313Z, 20261218T091530Z (both) and 20261218T095935Z must still carry NO trailer — so apply the fix per denial recording/class.
9. Re-replay iam__sts.role-session-assume-role-on-a-service-linked-role-rejected and confirm it passes.
