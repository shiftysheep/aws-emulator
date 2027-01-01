Issue-Source: trace-sweep-divergence
Issue-Trace: backup-report-jobs-listing
Issue-Step: setup#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: backup-report-jobs-listing
Issue-Shape-Id: com.amazonaws.backup#CryoControllerUserManager
Issue-Key: iam|GetRole|2xx->4xx|$
Issue-Key: iam|GetRole|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.backup#CryoControllerUserManager
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager
Issue-Commit: 31dce0bc9035c62daee514a34b14f5baeb714cd2

# iam GetRole answers 404 NoSuchEntity for the AWS Backup reports service-linked role the account holds

> _Note: this issue was identified against the code base at commit `31dce0bc9035c62daee514a34b14f5baeb714cd2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRole

## Description
1 cause.

Cause 1 of 1: a read of the AWS Backup reports service-linked role (published name AWSServiceRoleForBackupReports, service principal reports.backup.amazonaws.com) never succeeds in this emulator, so a client that polls iam:GetRole waiting for that role to appear never sees it.

AWS: GetRole reports the role the account holds under the requested name; its only client refusal is NoSuchEntityException (Smithy: GetRole input RoleName roleNameType @required @length 1..64 @pattern ^[\w+=,.@-]+$; errors NoSuchEntityException -> awsQueryError code NoSuchEntity, HTTP 404; ServiceFailureException HTTP 500). The recorded corpus shows the account DOES hold AWSServiceRoleForBackupReports at this point of the fixture: the step polls GetRole for that name and AWS answers 200 with the role (recorded behavior only for WHEN the role comes into existence — AWS Backup provisions its reports service-linked role on the account's behalf as part of setting up report delivery, which is exactly why the recorded step is written as a poll rather than a single read). The emulator's own IAM catalog already carries the row for it: services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/state/service_linked_role_catalog.rs names ("reports.backup.amazonaws.com", "AWSServiceRoleForBackupReports").

Emulator: the GetRole step answers HTTP 404 on every one of the 30 poll attempts with ErrorResponse/Error Type=Sender, Code=NoSuchEntity, Message="The role with name AWSServiceRoleForBackupReports cannot be found." (expected status 200). Nothing in this emulator ever puts that role into the IAM store: iam only holds a service-linked role after an explicit iam:CreateServiceLinkedRole (state/account_creation_roles.rs holds only support.amazonaws.com and trustedadvisor.amazonaws.com at account creation, and its own docs say every other catalog row "names a role that does not exist until the service provisions it"), and the AWS Backup report-plan path never provisions it (services/service-com-amazonaws-backup-cryocontrollerusermanager/src/ops/create_report_plan.rs writes only the report-plan record and touches no IAM state).

Note on the error text itself: the 404 body's message is AWS's own wording for this class (fixed text "The role with name " + the RoleName the request supplied + " cannot be found."), so the defect is not the wording — it is that the role is absent at all, i.e. the status is 404 where AWS answers 200 with the role record.

Why: a client provisioning AWS Backup reporting reads this role back to learn the ARN it must grant on the report-delivery S3 bucket. With the role permanently absent, that poll never settles, the client cannot obtain the principal ARN, and every later step of a report-delivery setup either stalls or is built from a principal that does not exist (see the companion s3 PutBucketPolicy divergence in the same fixture, which is refused because this role cannot be resolved as a grantee).

Fix: the provisioning path that makes AWS Backup's reports service-linked role exist in the account — IAM's service-linked-role state (insert_service_linked_role / the account-provisioning path in src/state/account_creation_roles.rs and src/state/service_linked_role_catalog.rs) together with whichever handler triggers it on the Backup reporting path; GetRole's own handler (src/ops/get_role.rs) reads the store correctly and needs no change.

Traces: backup-report-jobs-listing#setup#5 (GetRole AWSServiceRoleForBackupReports, expected 200, got 404 after 30 poll attempts).

## Evidence
Fixture backup-report-jobs-listing, step setup#5, operation iam GetRole.
Expected: HTTP 200 carrying the Role for RoleName=AWSServiceRoleForBackupReports.
Actual: HTTP 404, body {"ErrorResponse": {"Error": {"Type": "Sender", "Code": "NoSuchEntity", "Message": "The role with name AWSServiceRoleForBackupReports cannot be found."}}} on all 30 poll attempts.
Replay detail: "status: expected 200, got 404 / $: poll: status 404 not in [200] after 30 attempt(s)".
Model: GetRole errors NoSuchEntityException (NoSuchEntity, 404) / ServiceFailureException (500); output member Role is @required on success.
Code: state/account_creation_roles.rs provisions only support.amazonaws.com and trustedadvisor.amazonaws.com; state/service_linked_role_catalog.rs line ~399 carries ("reports.backup.amazonaws.com", "AWSServiceRoleForBackupReports"); backup create_report_plan.rs provisions no IAM role.

## Steps to Reproduce
1. Replay fixture backup-report-jobs-listing against the emulator (the AWS Backup report-delivery setup).
2. Run the setup up to and including the report-delivery provisioning steps that precede step setup#5.
3. Call iam GetRole with RoleName=AWSServiceRoleForBackupReports (the recorded step polls it up to 30 times).
4. Observe HTTP 404 NoSuchEntity on every attempt instead of HTTP 200 with the role whose ARN is arn:aws:iam::<account>:role/aws-service-role/reports.backup.amazonaws.com/AWSServiceRoleForBackupReports.
