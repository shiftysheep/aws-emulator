Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iot__s3.create-job-presigned-placeholder-outside-role-policy-rejected iot__s3.unterminated-presigned-placeholder-in-s3-job-document-rejected iot__s3.in-progress-timeout-times-out-started-execution-and-spares-queued-twin iot__s3.presigned-artifact-job-completes-after-one-device-succeeds-and-one-declines
Issue-Key: iot__s3.create-job-presigned-placeholder-outside-role-policy-rejected|_refusal#36|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: iot__s3.unterminated-presigned-placeholder-in-s3-job-document-rejected|_refusal#33|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: iot__s3.in-progress-timeout-times-out-started-execution-and-spares-queued-twin|run#23|KeyError|assert json.loads(begun["jobDocument"]) == {"operation": "reboot", "batch": bucket}, (
Issue-Key: iot__s3.presigned-artifact-job-completes-after-one-device-succeeds-and-one-declines|_download_artifact#35|KeyError|doc = json.loads(execution["jobDocument"])
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService com.amazonaws.s3#AmazonS3
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# iot__s3: 3 net-new causes — CreateJob never validates s3-presigned-url placeholders in a documentSource job document (unauthorized URL and unterminated placeholder both accepted), and the IoT Jobs data plane never returns jobDocument

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateJob

## Description
Three net-new root causes in the IoT Jobs job-document path, all exercised by the iot__s3 behavioral checks. None of them is covered by an existing open issue: 20261217T122250Z-iot-7-net-new-causes-requests-aws-refuses.md covers other CreateJob/accept-what-AWS-refuses cases (exclusive thing principal, sibling thing group, CreateCommand rules, unassumable registration role) and says nothing about presigned-URL placeholders; 20261216T203352Z-iot-6-net-new-causes-createjob-rejects-schedulingconfig.md covers schedulingConfig/CancelJob/StartCommandExecution. Causes are numbered; all three must be closed before this issue is submitted.

--- Cause 1 of 3: CreateJob accepts a ${aws:iot:s3-presigned-url-v2:<url>} placeholder naming an S3 URL the presignedUrlConfig role may not read ---
AWS: when CreateJob is given a documentSource, IoT fetches the document and resolves every presigned-URL placeholder in it against presignedUrlConfig.roleArn. For each placeholder it checks that the named role can read the named S3 URL; if it cannot, the whole CreateJob is refused and no job is created. Smithy: CreateJob (PUT /jobs/{jobId}) models InvalidRequestException, errorKind client, httpError 400; input members documentSource (@length 1..1350) and presignedUrlConfig. The recorded refusal is HTTP 400, error code InvalidRequestException, message "Permission denied when attempting to use role <roleArn> to access s3 url <s3Url>." — the fixed text is "Permission denied when attempting to use role ", " to access s3 url " and the terminating "."; <roleArn> is the request's presignedUrlConfig.roleArn and <s3Url> is the offending placeholder's S3 URL, taken verbatim from the job document. AWS also leaves no job behind: a subsequent DescribeJob answers ResourceNotFoundException with message "Job <jobId> cannot be found." (fixed text "Job " ... " cannot be found.", <jobId> from the request).
Emulator: CreateJob answers HTTP 200 with a jobArn/jobId for a document whose placeholder names an object outside the role's inline policy (the check's role is granted s3:GetObject on only one of the two keys referenced by the document). The placeholder set is never compared against the role's permissions — evidently the document is never fetched/parsed for placeholders at all at create time.
Why: a client that mis-scopes its presigned-URL role gets a job that CreateJob should have rejected. The devices then receive a document whose URLs they cannot download, and the operator sees the failure only as per-device job-execution failures long after the deploy, instead of a synchronous 400 at CreateJob. Rollback tooling that relies on "CreateJob refused ⇒ no job exists" also leaves a stray job behind.
Fix: CreateJob's validation in the iot service's job handler — after resolving documentSource, parse the document's ${aws:iot:s3-presigned-url[-v2]:<url>} placeholders and authorize each URL against presignedUrlConfig.roleArn before any job state is written, so the refusal is atomic.
Traces: iot__s3.create-job-presigned-placeholder-outside-role-policy-rejected.

--- Cause 2 of 3: CreateJob accepts an unterminated placeholder in the job document ---
AWS: a placeholder that is opened with "${aws:iot:s3-presigned-url-v2:" and never closed with "}" is a malformed document, and CreateJob refuses it. The recorded refusal is HTTP 400, error code InvalidRequestException, message "One or more parameters or placeholders are not terminated." — this message is entirely fixed text with no variable part. As in cause 1 no job is created: DescribeJob then answers ResourceNotFoundException "Job <jobId> cannot be found.", and GetPendingJobExecutions for the targeted thing reports neither queuedJobs nor inProgressJobs for it.
Emulator: CreateJob answers HTTP 200 with a jobArn/jobId for the unterminated document; the same request with the closing "}" added is also accepted, so the emulator makes no distinction between a well-formed and a malformed placeholder. (Smithy says nothing about placeholder syntax — recorded behavior only for the exact wording.)
Why: a typo in a job document is silently deployed. The device then receives a document containing a literal, unresolved "${aws:iot:s3-presigned-url-v2:..." string instead of a URL, and every targeted device fails on data it cannot interpret — instead of the author getting an immediate 400 naming the malformed placeholder.
Fix: the same CreateJob validation component as cause 1 — a placeholder tokenizer that rejects an unterminated placeholder (and unterminated documentParameters) before the job is persisted.
Traces: iot__s3.unterminated-presigned-placeholder-in-s3-job-document-rejected.

--- Cause 3 of 3: the IoT Jobs data plane omits jobDocument from every JobExecution it returns ---
AWS: the iot-jobs-data (IoT Jobs device) plane returns the resolved job document to the device. Smithy (iotjobsdataplane): JobExecution.jobDocument is "The content of the job document", target JobDocument, @length 0..32768. StartNextPendingJobExecution (PUT /things/{thingName}/jobs/$next) returns execution with the document populated, and DescribeJobExecution (GET /things/{thingName}/jobs/{jobId}) returns it whenever includeJobDocument=true is set. For a job created with documentSource the returned document is the S3 object's content; for one created with presignedUrlConfig every ${aws:iot:s3-presigned-url[-v2]:<url>} placeholder has been replaced by a freshly minted presigned URL, so the device's copy contains no "${" at all.
Emulator: the execution structure comes back without a jobDocument member at all, in both operations — StartNextPendingJobExecution's execution and DescribeJobExecution's execution with includeJobDocument=true. The replay fails with KeyError: 'jobDocument' on the returned execution dict while the other members (jobId, status) are present, so the response is a JobExecution that simply never carries the document.
Why: this is the only way a device learns what to do. Every device-side agent (the AWS IoT Device Client, the Jobs sample agents, any custom agent) reads execution.jobDocument immediately after StartNextPendingJobExecution and crashes or no-ops against the emulator. Nothing that uses IoT Jobs to deliver work — OTA, config apply, presigned artifact download — can be exercised.
Fix: the iot-jobs-data plane's JobExecution serializer plus the job-document resolution in its state: materialize the document (fetch documentSource, substitute documentParameters, mint presigned URLs under presignedUrlConfig.roleArn with expiresInSec) and emit it as jobDocument from StartNextPendingJobExecution always and from DescribeJobExecution when includeJobDocument is true.
Traces: iot__s3.in-progress-timeout-times-out-started-execution-and-spares-queued-twin (StartNextPendingJobExecution, documentSource job), iot__s3.presigned-artifact-job-completes-after-one-device-succeeds-and-one-declines (DescribeJobExecution includeJobDocument=true, presigned-artifact job).

## Evidence
Cause 1 — iot__s3.create-job-presigned-placeholder-outside-role-policy-rejected:
  Expected: HTTP 400, Code=InvalidRequestException, Message="Permission denied when attempting to use role <presignedUrlConfig.roleArn> to access s3 url <offending placeholder URL>."; then DescribeJob ⇒ ResourceNotFoundException "Job <jobId> cannot be found."
  Actual:   HTTP 200 — AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'jobArn': 'arn:aws:iot:<region>:<account>:job/<jobId>', 'jobId': '<jobId>'}
  (The same role/document pair limited to the one granted key is accepted first in the check, so the grant is known to be in effect; only the second key is withheld.)

Cause 2 — iot__s3.unterminated-presigned-placeholder-in-s3-job-document-rejected:
  Expected: HTTP 400, Code=InvalidRequestException, Message="One or more parameters or placeholders are not terminated." (fixed text, no variable part); then DescribeJob ⇒ ResourceNotFoundException "Job <jobId> cannot be found." and GetPendingJobExecutions shows no queued/in-progress entry.
  Actual:   HTTP 200 — AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'jobArn': 'arn:aws:iot:<region>:<account>:job/<jobId>', 'jobId': '<jobId>'}

Cause 3 — iot__s3.in-progress-timeout-times-out-started-execution-and-spares-queued-twin:
  Expected: start_next_pending_job_execution(thingName=<thing>)['execution']['jobDocument'] == the content of the S3 object named by documentSource.
  Actual:   KeyError: 'jobDocument' at `json.loads(begun["jobDocument"])` — the execution dict has jobId and status ('IN_PROGRESS') but no jobDocument member.
Cause 3 — iot__s3.presigned-artifact-job-completes-after-one-device-succeeds-and-one-declines:
  Expected: describe_job_execution(jobId=<id>, thingName=<thing>, includeJobDocument=True)['execution']['jobDocument'] is the resolved document, with every ${aws:iot:s3-presigned-url-v2:...} replaced by a presigned URL (no '${' remains).
  Actual:   KeyError: 'jobDocument' at `json.loads(execution["jobDocument"])`.
Smithy (iotjobsdataplane#JobExecution): member jobDocument -> JobDocument, @length 0..32768, doc "The content of the job document."; it is an output member of both DescribeJobExecutionResponse.execution and StartNextPendingJobExecutionResponse.execution.

## Steps to Reproduce
Common setup (all causes): create an S3 bucket; put an artifact object in it; create an IAM role trusted by iot.amazonaws.com with an inline policy granting s3:GetObject on only part of the bucket's keys; create an IoT thing.

Cause 1:
1. Put a job document at s3://<bucket>/jobs/flash.json whose files map holds two placeholders, "${aws:iot:s3-presigned-url-v2:https://s3.<region>.amazonaws.com/<bucket>/<granted-key>}" and the same form for <withheld-key>, where the role's policy grants s3:GetObject on <granted-key> only.
2. Call CreateJob with jobId=<id>, targets=[<thingArn>], targetSelection=SNAPSHOT, documentSource=https://<bucket>.s3.<region>.amazonaws.com/jobs/flash.json, presignedUrlConfig={roleArn:<roleArn>, expiresInSec:600}.
3. Expect HTTP 400 InvalidRequestException "Permission denied when attempting to use role <roleArn> to access s3 url https://s3.<region>.amazonaws.com/<bucket>/<withheld-key>." and DescribeJob(jobId=<id>) ⇒ ResourceNotFoundException. Observed: 200 with jobArn/jobId.

Cause 2:
1. Put a job document at s3://<bucket>/jobs/apply.json whose bundleUrl value is "${aws:iot:s3-presigned-url-v2:https://s3.<region>.amazonaws.com/<bucket>/<key>" — note the missing closing brace.
2. Call CreateJob with documentSource pointing at that object and presignedUrlConfig={roleArn:<roleArn>, expiresInSec:300}.
3. Expect HTTP 400 InvalidRequestException "One or more parameters or placeholders are not terminated.", DescribeJob ⇒ ResourceNotFoundException, GetPendingJobExecutions(thingName) ⇒ no queued/in-progress job. Observed: 200 with jobArn/jobId.

Cause 3:
1. Create a job whose documentSource names an S3 object containing a valid JSON document (optionally with presigned-URL placeholders and presignedUrlConfig).
2. Build an iot-jobs-data client against DescribeEndpoint(endpointType="iot:Data-ATS").
3. Poll GetPendingJobExecutions until the thing's execution is QUEUED, then call StartNextPendingJobExecution(thingName=<thing>) and read response['execution']['jobDocument'].
4. Also call DescribeJobExecution(jobId=<id>, thingName=<thing>, includeJobDocument=True) and read response['execution']['jobDocument'].
5. Expect the document content in both (placeholders resolved to presigned URLs). Observed: the key is absent from the execution structure in both calls.
