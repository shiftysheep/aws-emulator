Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam.session-of-a-deleted-role-against-resource-policies
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam.session-of-a-deleted-role-against-resource-policies|_send#37|Timeout|return client.send_message(QueueUrl=url, MessageBody="probe")
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 24af5a461932c8ea5269c68dc50c2f890291b1c3

# iam/sts: a session credential of a deleted role is never refused as InvalidClientTokenId, so deleting a role does not revoke its sessions

> _Note: this issue was identified against the code base at commit `24af5a461932c8ea5269c68dc50c2f890291b1c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteRole

## Description
One root cause under the suite's `iam` heading.

Cause 1 of 1: after DeleteRole succeeds and the role reads back as gone, credentials issued for that role's session keep being served, so the deletion never reaches STS or the services that accept the credential.
  AWS: recorded behavior only for the credential lifecycle (Smithy `DeleteRole` models NoSuchEntity/DeleteConflict/LimitExceeded/UnmodifiableEntity/ConcurrentModification/ServiceFailure and says nothing about issued sessions; the behavior is the IAM user guide's, https://docs.aws.amazon.com/IAM/latest/UserGuide/reference_policies_elements_principal.html). Recorded behavior: once the role is deleted, every call made with its assumed-role session credential is refused with Error.Code `InvalidClientTokenId` and the fixed message `The security token included in the request is invalid.` — by STS itself (GetCallerIdentity) and by the services the credential addresses (SQS SendMessage, GetQueueAttributes), whatever a resource policy names, and this stays true after a role of the SAME NAME is recreated, because the new role has a new unique id. Both parts of that message are fixed text with no request-derived part. The same deletion also rewrites resource policies: a queue policy whose Principal named the session ARN reads back as `<role-unique-id>:<session-name>` and one that named the role ARN reads back as the bare `<role-unique-id>` (an AROA-prefixed id minted for the role, not a value from any one run).
  Emulator: with the role deleted and confirmed gone, the check's bounded wait for that first refusal (GetQueueAttributes with the old session credential, granted only by the now-deleted role's policy) never observes one, and the check is killed at the suite's 60 s budget before it can compare the per-phase outcomes or the rewritten principals. Hypothesis: the emulator keeps the issued session credential valid and keeps authorizing it, so no InvalidClientTokenId is ever produced for a deleted role's session.
  Why: deleting the role is the documented way to revoke a role session that cannot wait for expiry; an incident response that deletes a compromised role is told the role is gone while the leaked credential keeps working. A client that correctly polls for the token to become invalid waits forever, and a resource policy still naming the dead session continues to admit it instead of being re-anchored to the role's unique id.
  Fix: IAM DeleteRole and the STS session store/credential validator — deleting a role must invalidate the credentials already issued for it so that STS and every service-side credential check answer InvalidClientTokenId with AWS's fixed message, including after a role of the same name is recreated; the resource-policy principal resolver must likewise rewrite a deleted role's ARN (and its session ARN) to the role's unique id. The open issue 20261216T090000Z-iam-policy-evaluation-causes-still-open.md covers other `iam` policy-evaluation causes and does not carry this check's replay key.
  Traces: iam.session-of-a-deleted-role-against-resource-policies

## Evidence
iam.session-of-a-deleted-role-against-resource-policies
  setup: two queues, one whose policy's Principal is the assumed-role SESSION ARN and one whose Principal is the ROLE ARN; a role whose only identity grant is sqs:GetQueueAttributes on the first queue; a session assumed from it.
  live phase (expected to pass): GetCallerIdentity, SendMessage to both queues and GetQueueAttributes all succeed with the session credential.
  failing step: after DeleteRolePolicy + DeleteRole and the role reading back as gone, the bounded wait for the old session credential to be REFUSED.
  expected: ('InvalidClientTokenId', 'The security token included in the request is invalid.') from STS GetCallerIdentity and from SQS for both the session-granted and role-granted queues, still InvalidClientTokenId after a role of the same name is recreated, and the stored queue-policy Principals reading back as '<role-unique-id>:<session-name>' and '<role-unique-id>'.
  actual:   no refusal is ever observed; the check is killed — 'Check timed out after 60.0s' — inside that wait, before the phase comparison runs.
  Note: this is a timeout, not an asserted value. The check shortens its waits to the runner's remaining budget, so being killed indicates the awaited refusal never arrives rather than a wait designed to outlast the budget; the later claims (recreated-role phase, rewritten principals) were never reached and are unverified.

## Steps to Reproduce
1. Create two SQS queues. Give the first a policy whose Principal is the assumed-role session ARN and the second a policy whose Principal is the role ARN, each allowing sqs:SendMessage on itself.
2. Create a role the account may assume whose only inline grant is sqs:GetQueueAttributes on the first queue; AssumeRole it with a fixed session name.
3. Confirm the session credential works: GetCallerIdentity, SendMessage to both queues, GetQueueAttributes on the first.
4. DeleteRolePolicy then DeleteRole; wait until GetRole reports the role gone.
5. Re-issue each probe with the SAME session credential: every one must now fail with InvalidClientTokenId / 'The security token included in the request is invalid.'. Observe instead that the calls keep being served.
6. Read each queue's Policy back: the Principals must now be the role's unique id ('<id>:<session-name>' and '<id>'). Recreate a role of the same name: the old session's credential must still be refused InvalidClientTokenId, while a new session is authorized only by the recreated role's own grant.
