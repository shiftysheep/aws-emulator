Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: deadline__sts.update-queue-to-a-role-untrusted-by-the-credentials-principal-rejected
Issue-Key: deadline__sts.update-queue-to-a-role-untrusted-by-the-credentials-principal-rejected|_refusal#31|AssertionError|raise AssertionError("UpdateQueue accepted a role the credentials principal cannot assume")
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.deadline#Deadline com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 36a58581f4ad6fea873b1ca0147eb4a1a7f8e9fb

# deadline UpdateQueue accepts a roleArn whose trust policy does not allow sts:AssumeRole by credentials.deadline.amazonaws.com

> _Note: this issue was identified against the code base at commit `36a58581f4ad6fea873b1ca0147eb4a1a7f8e9fb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateQueue

## Description
Cause 1 of 1: deadline UpdateQueue performs no trust-policy check on the queue role it is asked to install, so a role the Deadline Cloud credential-vending principal cannot assume is accepted and stored. Failing check: deadline__sts.update-queue-to-a-role-untrusted-by-the-credentials-principal-rejected.

AWS: a Deadline Cloud queue role must be assumable by the queue-credential vending principal credentials.deadline.amazonaws.com (in addition to deadline.amazonaws.com), because the queue vends session credentials of that role to users and workers. When CreateQueue/UpdateQueue is given a roleArn whose trust policy does not name that principal, the service refuses the call with the modeled client error ValidationException (Smithy: UpdateQueue errors AccessDeniedException/InternalServerErrorException/ResourceNotFoundException/ThrottlingException/ValidationException, ValidationException @httpError 400; UpdateQueue is PATCH /2023-10-12/farms/{farmId}/queues/{queueId}). The refusal message AWS words for this class is, fixed text exactly: "Could not sts:AssumeRole " + <roleArn> + ". Please check its trust policy to verify that it allows sts:AssumeRole by " + <vending principal>. Its only variable parts are the roleArn taken from the request and the service principal name (credentials.deadline.amazonaws.com); the surrounding words are the template and must not be reworded. The refusal is total: nothing from the request is applied, so the queue keeps its previous roleArn and jobAttachmentSettings, and AssumeQueueRoleForUser keeps vending sessions of the previously stored role. Once the role's trust is updated to name credentials.deadline.amazonaws.com, the same UpdateQueue call succeeds and the new roleArn and jobAttachmentSettings take effect.

Emulator: UpdateQueue returns 200 and applies the patch for a role whose AssumeRolePolicyDocument names only deadline.amazonaws.com. No ValidationException is raised at all, so the check's refusal helper has no ClientError to classify and asserts "UpdateQueue accepted a role the credentials principal cannot assume".

Why: a client that relies on AWS rejecting an unassumable queue role gets a queue silently pointed at a role Deadline Cloud can never assume. The misconfiguration surfaces far later (or never, against the emulator) as failed credential vending for every job and worker on the queue, instead of at the configuring call where AWS reports it; negative-path tests that assert the ValidationException and that the queue was left untouched cannot pass, and the emulator never exercises the retry-until-trust-propagates path real callers must implement.

Fix: UpdateQueue's validation in services/service-com-amazonaws-deadline-deadline/src/ops/update_queue.rs — before any member of the patch is written, resolve the requested roleArn in IAM state and check its trust policy admits sts:AssumeRole by the Deadline credential-vending service principal; if it does not, return the modeled 400 ValidationException with the message template above and write nothing. CreateQueue needs the same gate for consistency with the positive control in this check.

Traces: deadline__sts.update-queue-to-a-role-untrusted-by-the-credentials-principal-rejected.

## Evidence
Check deadline__sts.update-queue-to-a-role-untrusted-by-the-credentials-principal-rejected (axis:rejection, plane:control).

Setup: a farm, an S3 bucket, and two IAM roles — 'trusted', whose trust names both credentials.deadline.amazonaws.com and deadline.amazonaws.com, and 'narrow', whose trust names only deadline.amazonaws.com. A queue is created with roleArn=<trusted> and jobAttachmentSettings={s3BucketName:<bucket>, rootPrefix:'Jobs/kept'}; AssumeQueueRoleForUser confirms it vends sessions of the trusted role.

Expected (AWS): UpdateQueue(farmId, queueId, roleArn=<narrow arn>, jobAttachmentSettings={... rootPrefix:'Jobs/moved'}) is refused with HTTP 400, Error.Code 'ValidationException' and Error.Message 'Could not sts:AssumeRole <narrow role arn>. Please check its trust policy to verify that it allows sts:AssumeRole by credentials.deadline.amazonaws.com' (fixed text as quoted; <narrow role arn> is the roleArn from the request). GetQueue afterwards still reports roleArn=<trusted arn> and rootPrefix 'Jobs/kept'. After UpdateAssumeRolePolicy adds credentials.deadline.amazonaws.com to 'narrow', the same UpdateQueue succeeds and GetQueue reports the new roleArn and settings.

Actual (emulator): the UpdateQueue call raises no ClientError — it is accepted. Replay output:
  File "check_deadline__sts_update_queue_to_a_role_untrusted_by_the_credentials_principal_rejected.py", line 210, in run
    got = _refusal(move)
  File "...", line 90, in _refusal
    raise AssertionError("UpdateQueue accepted a role the credentials principal cannot assume")
  AssertionError: UpdateQueue accepted a role the credentials principal cannot assume

## Steps to Reproduce
1. deadline.CreateFarm; s3.CreateBucket.
2. iam.CreateRole 'trusted' with a trust policy whose Principal.Service lists both credentials.deadline.amazonaws.com and deadline.amazonaws.com (Action sts:AssumeRole, conditions aws:SourceAccount=<account>, aws:SourceArn=<farm arn>).
3. iam.CreateRole 'narrow' with the same trust policy but Principal.Service listing only deadline.amazonaws.com.
4. deadline.CreateQueue(farmId, roleArn=<trusted arn>, jobAttachmentSettings={s3BucketName:<bucket>, rootPrefix:'Jobs/kept'}).
5. deadline.UpdateQueue(farmId, queueId, roleArn=<narrow arn>, jobAttachmentSettings={s3BucketName:<bucket>, rootPrefix:'Jobs/moved'}).
   Expected: HTTP 400 ValidationException 'Could not sts:AssumeRole <narrow arn>. Please check its trust policy to verify that it allows sts:AssumeRole by credentials.deadline.amazonaws.com', queue unchanged.
   Observed: 200, patch applied.
6. deadline.GetQueue(farmId, queueId) — on AWS still shows the trusted roleArn and rootPrefix 'Jobs/kept'.
7. iam.UpdateAssumeRolePolicy on 'narrow' adding credentials.deadline.amazonaws.com, then repeat step 5 — it must now succeed and GetQueue must show the new roleArn and rootPrefix 'Jobs/moved'.
