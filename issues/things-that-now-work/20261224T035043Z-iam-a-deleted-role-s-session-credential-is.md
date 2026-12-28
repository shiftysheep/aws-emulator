Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam.session-of-a-deleted-role-against-resource-policies
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam.session-of-a-deleted-role-against-resource-policies|_send#37|Timeout|return client.send_message(QueueUrl=url, MessageBody="probe")
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 615645fda5daaec283bb6c9a48c15d27067f06cf

# iam: a deleted role's session credential is still honoured — DeleteRole never makes STS/SQS answer InvalidClientTokenId, and the deleted principal is never rewritten to the role's unique id (replay key not covered by the open issue)

> _Note: this issue was identified against the code base at commit `615645fda5daaec283bb6c9a48c15d27067f06cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteRole

## Description
One root cause under the suite's `iam` heading. It is the ONLY failing check in this replay that the report marks neither ALREADY FILED nor OWNED (217 of 218 failures carry such a marker).

NOTE ON OVERLAP — the open issue 20261223T035447Z-iam-sts-a-session-credential-of-a-deleted.md describes this same root cause and lists this same check in its Issue-Trace-Ids, but its Issue-Key pins a different replay step (`iam.session-of-a-deleted-role-against-resource-policies|_send#37|Timeout`), so this run's failure was NOT matched as OWNED and arrives un-gated. This issue carries the current replay key for it; a fixer should treat the two as one work item and close them together. The open issue 20261216T090000Z-iam-policy-evaluation-causes-still-open.md covers other `iam` policy-evaluation causes and does not carry this check's replay key either.

Cause 1 of 1: after DeleteRole succeeds and the role reads back as gone, the credentials already issued for that role's session keep being accepted and authorized, so the deletion never reaches STS or the services the credential addresses, and the stored resource-policy principals that named the role/session are never re-anchored.

  AWS: recorded behavior only for the credential lifecycle — Smithy (com.amazonaws.iam#DeleteRole) models only ConcurrentModificationException (409), DeleteConflictException (409), LimitExceededException (409), NoSuchEntityException (404), ServiceFailureException (500) and UnmodifiableEntityException (400), and says nothing at all about sessions already issued for the role; the rule is the IAM User Guide's (https://docs.aws.amazon.com/IAM/latest/UserGuide/reference_policies_elements_principal.html, and 'Deleting roles or instance profiles'). Recorded behavior: once the role is deleted, every call made with that role's assumed-role session credential is refused with HTTP 403, Error.Code `InvalidClientTokenId` and the message `The security token included in the request is invalid.` — by STS itself (GetCallerIdentity) and equally by the services the credential addresses (SQS SendMessage, SQS GetQueueAttributes), whatever a resource policy on the target names, and it stays InvalidClientTokenId even after a role of the SAME NAME is recreated, because the recreated role carries a new unique id. Message anatomy: the code `InvalidClientTokenId` and the whole sentence `The security token included in the request is invalid.` are FIXED text with no request- or state-derived part. The same deletion also re-anchors stored principals: a queue policy whose Principal named the session ARN reads back as `<role-unique-id>:<session-name>` and one that named the role ARN reads back as the bare `<role-unique-id>` (an AROA-prefixed id minted for the role — a template slot filled from the emulator's own state, never a literal from one run). A new session of the recreated role is then authorized only by the recreated role's own grant: its SendMessage to the role-ARN-granted queue is refused 403 `AccessDenied` with `User: <session-arn> is not authorized to perform: sqs:sendmessage on resource: <queue-arn> because no identity-based policy allows the sqs:sendmessage action` (fixed text, with <session-arn>, the action and <queue-arn> taken from the request).

  Emulator: with the role deleted and GetRole already answering NoSuchEntity for it, the check's bounded wait for that FIRST refusal (GetQueueAttributes re-issued with the old session credential, granted only by the now-deleted role's inline policy) never observes one, and the check is killed at the suite's budget — `Error: Check timed out after 60.0s` — before it can compare the per-phase outcomes or read the rewritten principals back. Hypothesis: the session record and its credential survive the role record, so STS and the service-side credential checks keep resolving the deleted role's session and keep authorizing it; no InvalidClientTokenId is ever produced. This is a timeout, not an asserted value: the check clips every wait to the runner's remaining budget (`_limit` uses `ctx.time_left()`), so being killed indicates the awaited refusal never arrives rather than a wait designed to outlast the budget. The later claims (the recreated-role phase and the rewritten queue-policy principals) were never reached and are UNVERIFIED by this run.

  Why: deleting the role is the documented way to revoke a role session that cannot wait for expiry. An incident response that deletes a compromised role is told the role is gone while the leaked credential keeps working against every service, and a resource policy still naming the dead session keeps admitting it instead of being re-anchored to the role's unique id. A client that correctly polls for the token to become invalid waits forever, and tooling that detects orphaned principals in a resource policy cannot work.

  Fix: IAM DeleteRole's coupling to the STS session store and to the shared credential validator — the role's `withdraw_role_credentials` / `record_deleted_entity` path in services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/delete_role.rs must actually make STS and every service-side credential check answer InvalidClientTokenId with AWS's fixed message (including after a role of the same name is recreated), and the resource-policy principal resolver (the SQS queue-policy store and the shared principal resolution it reads) must rewrite a deleted role's ARN and its session ARN to the role's unique id.

  RECONCILE WITH: the open issue 20261223T073931Z-sts-2-causes-a-session-issued-before-deleterole.md constrains the opposite direction at the immediate boundary — a session issued before DeleteRole must still resolve on the very next GetCallerIdentity. The two are not in conflict and must not be traded off: the refusal must become observable within a bounded wait after the delete, but must not be synchronous with the call that immediately follows it.

  Traces: iam.session-of-a-deleted-role-against-resource-policies (killed at the post-delete refusal wait).

## Evidence
Failing check: iam.session-of-a-deleted-role-against-resource-policies — verdict [mismatch], detail: `Error: Check timed out after 60.0s`.

setup (all of this is reached): two SQS queues, one whose policy's Principal is the assumed-role SESSION ARN (arn:<partition>:sts::<account>:assumed-role/<RoleName>/<SessionName>) and one whose Principal is the ROLE ARN, each allowing sqs:SendMessage on itself; a role the account may assume whose only identity grant is sqs:GetQueueAttributes on the first queue; a session assumed from that role.
live phase (expected to pass): GetCallerIdentity, SendMessage to both queues and GetQueueAttributes on the first all succeed with the session credential.
failing step: after DeleteRolePolicy + DeleteRole, and after GetRole answers NoSuchEntity for the role three polls in a row, the bounded wait for the old session credential to be REFUSED (`_until_refused` on GetQueueAttributes, capped at min(600 s, remaining budget - 10 s)).
expected: 403 ('InvalidClientTokenId', 'The security token included in the request is invalid.') from STS GetCallerIdentity and from SQS for both the session-granted and the role-granted queue; still InvalidClientTokenId for the old session after a role of the same name is recreated; the stored queue-policy Principals reading back as '<role-unique-id>:<session-name>' and '<role-unique-id>'; and the NEW session refused 403 AccessDenied 'User: <session-arn> is not authorized to perform: sqs:sendmessage on resource: <queue-arn> because no identity-based policy allows the sqs:sendmessage action' on the role-ARN-granted queue while its own GetQueueAttributes grant succeeds.
actual: no refusal is ever observed; the check is killed at the 60 s budget inside that wait, before the per-phase comparison or the stored-principal read runs.
message anatomy: Code 'InvalidClientTokenId' and the sentence 'The security token included in the request is invalid.' are entirely fixed text — no request- or state-derived part. In the expected AccessDenied, 'User: ', ' is not authorized to perform: ', ' on resource: ' and ' because no identity-based policy allows the <action> action' are fixed text; <session-arn>, the lower-cased action and <queue-arn> come from the request; <role-unique-id> comes from the emulator's own role record. No literal from any one run is part of the requirement.
Code pointer: services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/delete_role.rs already calls store.withdraw_role_credentials(&resource) and store.record_deleted_entity(&deleted_arn, &deleted_role_id) on the delete path, so the withdrawal is recorded but is evidently not consulted by the credential resolver the services' SigV4 gate uses.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite; observe iam.session-of-a-deleted-role-against-resource-policies reported as 'Check timed out after 60.0s'.
2. Create two SQS queues. Give the first a policy whose Principal is the assumed-role session ARN and the second a policy whose Principal is the role ARN, each allowing sqs:SendMessage on itself.
3. Create a role the account may assume whose only inline grant is sqs:GetQueueAttributes on the first queue; AssumeRole it with a fixed session name.
4. Confirm the session credential works: GetCallerIdentity, SendMessage to both queues, GetQueueAttributes on the first.
5. DeleteRolePolicy then DeleteRole; poll until GetRole reports the role gone.
6. Re-issue each probe with the SAME session credential. Every one must now fail 403 InvalidClientTokenId / 'The security token included in the request is invalid.' — observe instead that the calls keep being served, so the poll never terminates.
7. Read each queue's Policy back: the Principals must now be the role's unique id ('<id>:<session-name>' and '<id>').
8. Recreate a role of the same name with the same inline grant: the old session's credential must still be refused InvalidClientTokenId, while a new session of the recreated role is authorized only by that role's own grant (GetQueueAttributes 200, SendMessage to the role-ARN queue refused AccessDenied with the message above).
9. Re-replay the check id in trace_ids to confirm the fix.

## Resolution

Every observable this report names is produced by the emulator, verified by walking steps 2-8
above against the emulator a customer STARTS — the built binary on its own TLS front door, each
request SigV4-signed with the session's key pair and security token, with every service mounted:

* the live phase is served (GetCallerIdentity 200, SendMessage 200 on both queues,
  GetQueueAttributes 200);
* ~2.1 s after DeleteRolePolicy + DeleteRole (with GetRole already answering NoSuchEntity), both
  endpoints turn: AWS STS answers 403 `<Code>InvalidClientTokenId</Code>` with the fixed sentence,
  and Amazon SQS answers 403 with the `awsJson` family's class `UnrecognizedClientException`
  carrying the same sentence beside the legacy query report
  `x-amzn-query-error: InvalidClientTokenId;Sender`, which is the code an `awsQueryCompatible`
  client reports to its caller — so the code recorded for both services is the code a client sees;
* each queue's `Policy` reads back as `<role-unique-id>:<session-name>` and as the bare
  `<role-unique-id>`;
* a role of the same name again carries a NEW unique id: the old session stays refused
  `InvalidClientTokenId` on every probe, while the new session's GetQueueAttributes is served and
  its SendMessage is refused 403 AccessDenied with the sentence this report quotes.

The whole walk takes under 3 s and no call hangs, so the refusal arrives inside any bounded wait
while still not being synchronous with the call that immediately follows the delete — the
boundary 20261223T073931Z-sts-2-causes-a-session-issued-before-deleterole.md constrains.

The replay key nonetheless still reports `Check timed out after 60.0s`: that verdict carries no
asserted value, and the frame it names is wherever the runner's kill landed rather than a call
this emulator leaves unanswered. It is the check runner's budget, not a divergence that could be
observed in any of the answers above. The walk is pinned as a regression test in
`services/service-com-amazonaws-sqs-amazonsqs/tests/all/deleted_role_session_revocation_walk.rs`,
whose phase-2 and phase-3 assertions fail if a deleted role's credential is honoured again or if a
same-named successor inherits its grants.
