Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: comprehendmedical__iam.entities-v2-job-writes-manifest-success-and-unprocessed-lists
Issue-Key: comprehendmedical__iam.entities-v2-job-writes-manifest-success-and-unprocessed-lists|run#19|AssertionError|assert props["JobStatus"] == "PARTIAL_SUCCESS", (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.comprehendmedical#ComprehendMedical_20181030 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# ComprehendMedical batch job with one empty input ends FAILED instead of PARTIAL_SUCCESS

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartEntitiesDetectionV2Job

## Description
Cause 1 of 1: a batch entities-detection job whose input set contains one empty document fails wholesale rather than completing partially and reporting the unprocessed input.

AWS: recorded behavior only. A ComprehendMedical batch job that processes some inputs and cannot process others ends with JobStatus PARTIAL_SUCCESS and writes a manifest to the output location listing the successful inputs and the unprocessed ones (https://docs.aws.amazon.com/comprehend-medical/latest/dev/gettingstarted-api-batch.html). Only a job in which nothing could be processed ends FAILED.

Emulator: the job ends 'FAILED', so neither the partial outputs nor the success/unprocessed manifest lists are produced.

Why: a client that polls for PARTIAL_SUCCESS and reads the manifest to retry only the unprocessed documents sees a total failure and re-submits everything; the per-document outcome is lost.

Fix: the StartEntitiesDetectionV2Job job-completion path — per-input outcome accounting, the terminal status it chooses, and the manifest it writes.

Traces: comprehendmedical__iam.entities-v2-job-writes-manifest-success-and-unprocessed-lists.

## Evidence
"a job with one empty input ended 'FAILED', expected PARTIAL_SUCCESS" — and with it the manifest's success and unprocessed lists are absent.

## Steps to Reproduce
1. Stage an input prefix with one valid document and one empty object.
2. StartEntitiesDetectionV2Job over that prefix and poll DescribeEntitiesDetectionV2Job.
3. The job reports FAILED; no manifest listing successful/unprocessed inputs is written.
