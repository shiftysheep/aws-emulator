Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__glue__kms__logs__s3.cfn-glue-security-configuration-invalid-encryption-mode-rejected-and-rolled-back cloudformation__glue__kms__logs__s3.cfn-glue-security-configuration-replacement-updates-the-job-it-encrypts-in-place
Issue-Key: cloudformation__glue__kms__logs__s3.cfn-glue-security-configuration-invalid-encryption-mode-rejected-and-rolled-back|run#16|AssertionError|assert (message, handler_code) == (want_message, "InvalidRequest"), (
Issue-Key: cloudformation__glue__kms__logs__s3.cfn-glue-security-configuration-replacement-updates-the-job-it-encrypts-in-place|_poll#34|TimeoutError|raise TimeoutError(f"the run budget ended while waiting for {what}; not graded")
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.glue#AWSGlue com.amazonaws.kms#TrentService com.amazonaws.s3#AmazonS3
Issue-Commit: c103ef703e98527afeeb3b785d0b1a13d8e56203

# cloudformation__glue__kms__logs__s3: 2 net-new causes — a Glue resource-handler failure reason drops the SDK '(Service: Glue, Status Code: 400, Request ID: ...)' suffix, and a security configuration's CloudWatchEncryption never encrypts the job run's log group

> _Note: this issue was identified against the code base at commit `c103ef703e98527afeeb3b785d0b1a13d8e56203`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStackEvents

## Description
Two net-new root causes on the AWS::Glue::SecurityConfiguration path. Both are downstream of the open issue 20261117T115022Z-cloudformation-glue-kms-logs-s3-2-causes-an.md (that issue's two causes — the invalid EncryptionMode being accepted into CREATE_COMPLETE, and GetSecurityConfiguration not knowing a stack-created configuration — no longer reproduce: the stack now rolls back and the configuration and its job are now readable and runnable). The two causes below are what the checks hit next, and neither is covered by that issue's replay keys.

Cause 1 of 2: the CREATE_FAILED ResourceStatusReason quotes Glue's validation sentence without the AWS SDK's service/status/request-id suffix.
AWS: Glue's CreateSecurityConfiguration refuses an unmodeled CloudWatchEncryptionMode with InvalidInputException, HTTP 400 (Smithy: CreateSecurityConfiguration errors include InvalidInputException, errorKind client, httpError 400; CloudWatchEncryption.CloudWatchEncryptionMode is enum CloudWatchEncryptionMode with values [DISABLED, SSE-KMS]). CloudFormation's registry handler calls Glue through the AWS SDK and quotes the SDK exception's full message in the resource's failure reason, so the event reads: Resource handler returned message: "1 validation error detected: Value '<the rejected value>' at 'encryptionConfiguration.cloudWatchEncryption.cloudWatchEncryptionMode' failed to satisfy constraint: Member must satisfy enum value set: [SSE-KMS, DISABLED] (Service: Glue, Status Code: 400, Request ID: <request id>) (SDK Attempt Count: <n>)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest). Fixed text in that message: the validation sentence, the member path, the enum value set, and the whole parenthesised tail "(Service: Glue, Status Code: 400, Request ID: ...) (SDK Attempt Count: ...)" including the service name Glue and the status code 400; variable: the rejected value (from the request), the member path (from the request), and the request id / attempt count (per call — the check masks these, so no single recording's values are being asserted).
Emulator: the stack does end ROLLBACK_COMPLETE and the HandlerErrorCode is InvalidRequest, but the quoted message stops at "...Member must satisfy enum value set: [SSE-KMS, DISABLED]" — the entire "(Service: Glue, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" tail is absent.
Why: tooling that parses stack events to attribute a failure to the downstream service and its HTTP status (every CDK/CloudFormation triage path that reports "which API rejected this, with what status and request id") cannot attribute the failure at all, and an operator has no request id to correlate with the service call.
Fix: the CloudFormation registry handler's failure-reason construction for AWS::Glue::SecurityConfiguration — where a downstream Glue error is wrapped into `Resource handler returned message: "..."`, the quoted message must be the SDK-formatted exception message, i.e. the service's sentence plus the appended `(Service: <sdk id>, Status Code: <http status>, Request ID: <the downstream call's request id>) (SDK Attempt Count: <n>)`.
Traces: cloudformation__glue__kms__logs__s3.cfn-glue-security-configuration-invalid-encryption-mode-rejected-and-rolled-back

Cause 2 of 2: a job run under a security configuration reports a security-configuration-scoped LogGroupName, but no such log group is ever created encrypted with the configuration's CMK.
AWS: Smithy, JobRun.LogGroupName: "The name of the log group for secure logging that can be server-side encrypted in Amazon CloudWatch using KMS. This name can be /aws-glue/jobs/, in which case the default encryption is NONE. If you add a role name and SecurityConfiguration name (in other words, /aws-glue/jobs-yourRoleName-yourSecurityConfigurationName/), then that security configuration is used to encrypt the log group." So when a job references a security configuration whose CloudWatchEncryption is {CloudWatchEncryptionMode: SSE-KMS, KmsKeyArn: <cmk arn>}, the run's log group(s) under the returned role-and-configuration-qualified name exist in CloudWatch Logs and DescribeLogGroups reports kmsKeyId equal to that CMK ARN.
Emulator: the stack reaches CREATE_COMPLETE, GetJob reads back SecurityConfiguration, StartJobRun reaches SUCCEEDED and GetJobRun returns a non-default, role-and-configuration-qualified LogGroupName (not "/aws-glue/jobs/"), but DescribeLogGroups(logGroupNamePrefix=<that LogGroupName>) never returns any log group whose kmsKeyId is the security configuration's CMK ARN — the group is either never created or created unencrypted — so the whole replacement scenario (replacing the configuration with a new Name and key, the job following it in place, the retained original keeping its own encryption) is never reachable.
Why: a client that deploys a Glue security configuration to satisfy an at-rest-encryption requirement is told by every control-plane read that the configuration is in force, while the job's CloudWatch log group carries no KMS key at all; the security control it believes it provisioned is silently absent, and nothing in the API surface reveals that.
Fix: Glue's job-run execution path — the component that provisions a run's CloudWatch log group must resolve the job's SecurityConfiguration, and when CloudWatchEncryption.CloudWatchEncryptionMode is SSE-KMS create the role-and-configuration-qualified log group with kmsKeyId set to the configuration's KmsKeyArn (and leave it unencrypted only for DISABLED / the default "/aws-glue/jobs/" group), so CloudWatch Logs' DescribeLogGroups reports it.
Traces: cloudformation__glue__kms__logs__s3.cfn-glue-security-configuration-replacement-updates-the-job-it-encrypts-in-place

## Evidence
Cause 1 — [mismatch] cloudformation__glue__kms__logs__s3.cfn-glue-security-configuration-invalid-encryption-mode-rejected-and-rolled-back:
AssertionError: CREATE_FAILED for SecConfig: ("1 validation error detected: Value 'SSE-AES256' at 'encryptionConfiguration.cloudWatchEncryption.cloudWatchEncryptionMode' failed to satisfy constraint: Member must satisfy enum value set: [SSE-KMS, DISABLED]", 'InvalidRequest'),
expected ("1 validation error detected: Value 'SSE-AES256' at 'encryptionConfiguration.cloudWatchEncryption.cloudWatchEncryptionMode' failed to satisfy constraint: Member must satisfy enum value set: [SSE-KMS, DISABLED] (Service: Glue, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)", 'InvalidRequest')
The check masks the request id as <id> and the attempt count as <n>, so the divergence is the absence of the whole parenthesised tail, not a per-run value. The stack status (ROLLBACK_COMPLETE) and the HandlerErrorCode (InvalidRequest) both match.

Cause 2 — [error] cloudformation__glue__kms__logs__s3.cfn-glue-security-configuration-replacement-updates-the-job-it-encrypts-in-place:
TimeoutError: the run budget ended while waiting for log group(s) under '/aws-glue/python-jobs-<role>-<security-configuration>' to carry kmsKeyId 'arn:aws:kms:<region>:<account>:key/<key id>'
raised from the check's _run_and_read_log_group poll over logs.describe_log_groups(logGroupNamePrefix=job_run["LogGroupName"]), i.e. after the stack reached CREATE_COMPLETE, GetJob matched the template (including SecurityConfiguration), the run reached SUCCEEDED, and GetJobRun returned a LogGroupName other than "/aws-glue/jobs/". No log group under that prefix ever reports the CMK as kmsKeyId.

## Steps to Reproduce
Cause 1:
1. CreateStack with a single AWS::Glue::SecurityConfiguration whose Properties.EncryptionConfiguration.CloudWatchEncryption.CloudWatchEncryptionMode is a value outside the modeled enum (e.g. "SSE-AES256").
2. Poll DescribeStacks until the stack settles (it correctly reaches ROLLBACK_COMPLETE).
3. DescribeStackEvents and read the ResourceStatusReason of the CREATE_FAILED event for the SecurityConfiguration resource; the message quoted inside `Resource handler returned message: "..."` ends at the enum value set and carries no "(Service: Glue, Status Code: 400, Request ID: ...) (SDK Attempt Count: ...)" suffix.

Cause 2:
1. CreateKey (SYMMETRIC_DEFAULT) and grant logs.<region>.amazonaws.com use of the key in its key policy.
2. CreateStack with an AWS::Glue::SecurityConfiguration whose CloudWatchEncryption is {CloudWatchEncryptionMode: SSE-KMS, KmsKeyArn: <that key ARN>}, plus an AWS::Glue::Job (pythonshell, MaxCapacity 0.0625) referencing it by name, and a job role.
3. When the stack is CREATE_COMPLETE, StartJobRun on the job and poll GetJobRun until SUCCEEDED; note JobRun.LogGroupName is role-and-configuration-qualified (not "/aws-glue/jobs/").
4. Call logs.DescribeLogGroups(logGroupNamePrefix=<that LogGroupName>) — no returned log group has kmsKeyId equal to the security configuration's KmsKeyArn.
