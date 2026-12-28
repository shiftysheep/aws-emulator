Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam.session-of-a-deleted-role-against-resource-policies
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam.session-of-a-deleted-role-against-resource-policies|_send#37|Timeout|return client.send_message(QueueUrl=url, MessageBody="probe")
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: fd2b30c6ecacfc940cc0360c9fcc922d856d4cc6

# IAM DeleteRole does not revoke the deleted role's existing sessions: the old session credential keeps being honoured instead of being refused as InvalidClientTokenId

> _Note: this issue was identified against the code base at commit `fd2b30c6ecacfc940cc0360c9fcc922d856d4cc6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteRole

## Description
Cause 1 of 1: a role's outstanding session credentials survive DeleteRole. Failing check ids: iam.session-of-a-deleted-role-against-resource-policies.

AWS: Smithy (IAM, com-amazonaws-iam-awsidentitymanagementv20100508): DeleteRole takes only RoleName (roleNameType, @length 1-64, pattern ^[\w+=,.@-]+$) and models ConcurrentModification/DeleteConflict/LimitExceeded/NoSuchEntity/ServiceFailure/UnmodifiableEntity; the model says nothing about what happens to sessions of the deleted role, so the session-revocation behaviour is recorded behavior only. What the recording requires is: once DeleteRole has taken effect (GetRole answering NoSuchEntity for that name), every request signed with a credential that STS issued for a session of that role is refused, by STS and by the data-plane services alike, with error code 'InvalidClientTokenId' and the message 'The security token included in the request is invalid.' — that message is entirely fixed text with no variable parts. The recording asserts this for sts:GetCallerIdentity, for sqs:SendMessage against a queue whose resource policy names the session ARN, for sqs:SendMessage against a queue whose resource policy names the role ARN, and for sqs:GetQueueAttributes granted only by the role's own inline policy; the refusal holds whatever a resource policy names, and it still holds after a role of the same name is recreated (the old credential is never revived). Alongside that, a resource policy whose Principal.AWS named the now-deleted role reads back rewritten to the role's unique id ('AROA...' form) — '<role-unique-id>' where it named the role ARN and '<role-unique-id>:<session-name>' where it named the session ARN (reference: https://docs.aws.amazon.com/IAM/latest/UserGuide/reference_policies_elements_principal.html) — and a *new* session of the recreated role, which no policy grants sqs:SendMessage, is refused with code 'AccessDenied' and the message 'User: <caller-session-arn> is not authorized to perform: sqs:SendMessage on resource: <queue-arn> because no identity-based policy allows the sqs:SendMessage action', whose fixed text is 'User: ... is not authorized to perform: sqs:SendMessage on resource: ... because no identity-based policy allows the sqs:SendMessage action' and whose variable parts are the caller's assumed-role session ARN and the target queue ARN, both taken from the request and the emulator's state.

Emulator: the deletion never reaches the session. The check's _until_refused helper polls sqs:GetQueueAttributes with the deleted role's session credential, returning as soon as the answer is InvalidClientTokenId; against the emulator that code is never produced, so the probe keeps being served (or refused with some other code) for the whole of its wait budget and the check is cut off with 'Check timed out after 60.0s' before it can record the 'deleted' and 'recreated' phases. The emulator therefore keeps honouring a credential minted for a role that no longer exists.

Why: a client that relies on AWS's revocation semantics gets the opposite answer. Code and tests that delete a role to cut off a compromised or expiring session observe that session still able to call STS and SQS, so a security control that fails closed on AWS fails open here; and because the credential is never invalidated, the downstream assertions a caller depends on (the deleted principal being rewritten to its unique id inside a queue policy, and a fresh session of a recreated role being denied rather than inheriting the old grant) are never reached either.

Fix: IAM's DeleteRole handler and the session/credential state it shares with STS and the request signature verifier — deleting a role must mark every session credential issued for that role invalid so any later signed request resolves to no principal and is refused with InvalidClientTokenId, and recreating a role of the same name must mint a new role id rather than revive the old sessions. The resource-policy principal normaliser belongs in the same fix: a Principal.AWS naming a role that has since been deleted must read back as the role's unique id.

Traces: iam.session-of-a-deleted-role-against-resource-policies.

## Evidence
Expected (AWS): after DeleteRole on the role backing the session, GetCallerIdentity, SendMessage (on both the session-ARN-granted and role-ARN-granted queues) and GetQueueAttributes signed with the old session credential all fail with code 'InvalidClientTokenId' and message 'The security token included in the request is invalid.'; the same refusal persists after a role of the same name is recreated; the two queue policies read back with Principal.AWS as '<role-unique-id>' and '<role-unique-id>:sim2real-behav-old'; a new session of the recreated role is refused SendMessage with 'AccessDenied' and 'User: <session-arn> is not authorized to perform: sqs:SendMessage on resource: <queue-arn> because no identity-based policy allows the sqs:SendMessage action' while GetQueueAttributes succeeds.

Actual (emulator): the poll that waits for the old session credential to start answering InvalidClientTokenId never sees that code — the credential keeps being accepted after the role is deleted — so the wait runs to its bound and the check is reported as '[mismatch] iam.session-of-a-deleted-role-against-resource-policies / Error: Check timed out after 60.0s'. None of the post-deletion refusals, the rewritten stored principals, or the recreated-role denial are produced.

## Steps to Reproduce
1. CreateQueue two SQS queues, Q_session and Q_role.
2. CreateRole R with a trust policy allowing arn:aws:iam::<account>:root to sts:AssumeRole, and PutRolePolicy granting only sqs:GetQueueAttributes on Q_session.
3. AssumeRole R with RoleSessionName 'sim2real-behav-old'; keep the returned credentials.
4. SetQueueAttributes(Policy) on Q_session allowing sqs:SendMessage to Principal arn:aws:sts::<account>:assumed-role/R/sim2real-behav-old, and on Q_role allowing sqs:SendMessage to Principal arn:aws:iam::<account>:role/R.
5. With the session credentials, confirm GetCallerIdentity, SendMessage to both queues and GetQueueAttributes(Q_session) all succeed.
6. DeleteRolePolicy then DeleteRole on R; poll GetRole until it answers NoSuchEntity.
7. Re-issue the same four calls with the *same* session credentials. Expected: every one fails with InvalidClientTokenId / 'The security token included in the request is invalid.'. Observed: the emulator keeps serving them, so a poll waiting for InvalidClientTokenId never terminates and the check exhausts its time budget.
8. GetQueueAttributes(Policy) on both queues and compare Principal.AWS against the role's unique id form; then recreate role R with the same name, assume it as 'sim2real-behav-new', and check that the old credential is still refused while the new session is denied SendMessage on Q_role.
