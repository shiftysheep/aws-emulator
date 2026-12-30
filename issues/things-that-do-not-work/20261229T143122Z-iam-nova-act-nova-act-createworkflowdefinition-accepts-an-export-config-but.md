Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__nova-act.export-without-caller-put-object-permission-rejected
Issue-Key: iam__nova-act.export-without-caller-put-object-permission-rejected|run#24|AssertionError|assert f"{control_prefix}/" in _keys(s3, bucket), "the accepted export wrote nothing under its prefix"
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.novaact#AmazonNovaAgentsDataPlane
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# Nova Act CreateWorkflowDefinition accepts an export config but writes nothing to the export prefix

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkflowDefinition

## Description
Cause 1 of 1: an accepted CreateWorkflowDefinition carrying an exportConfig leaves no object under the configured S3 prefix, so the export side effect the request pays for never happens.

AWS: recorded behavior only. A CreateWorkflowDefinition accepted with exportConfig {s3BucketName, s3KeyPrefix} writes the definition's export under that prefix — a listing of the bucket contains the '<prefix>/' entry — and the definition reads back ACTIVE. A caller WITHOUT s3:PutObject on that prefix is instead refused with AccessDeniedException whose message names the bucket and states it must be writable by the caller and owned by the calling account, and nothing is written.

Emulator: the accepted (control) create answers successfully but the bucket listing contains no '<prefix>/' entry, so the trace fails before it can exercise the refusal for the caller lacking s3:PutObject.

Why: a client that waits for, or reads, the exported definition finds nothing and cannot tell a successful export from a silent no-op.

Fix: the CreateWorkflowDefinition handler's export side effect — write the export object under exportConfig.s3KeyPrefix in the named bucket (as the caller, so the s3:PutObject denial surfaces).

Traces: iam__nova-act.export-without-caller-put-object-permission-rejected.

## Evidence
'the accepted export wrote nothing under its prefix' — the bucket listing after the accepted CreateWorkflowDefinition contains no '<prefix>/' key.

## Steps to Reproduce
1. Create a bucket and a caller holding s3:PutObject on <prefix>/.
2. CreateWorkflowDefinition with exportConfig {s3BucketName: <bucket>, s3KeyPrefix: <prefix>}.
3. List the bucket — no object exists under <prefix>/.
