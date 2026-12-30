Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connecthealth__kms__s3.medical-coding-job-caller-without-domain-key-access-rejected connecthealth__kms__s3.medical-coding-output-encrypted-with-domain-customer-key
Issue-Key: connecthealth__kms__s3.medical-coding-job-caller-without-domain-key-access-rejected|_refused#25|AssertionError|raise AssertionError(f"the request was expected to be refused, it returned {out!r}")
Issue-Key: connecthealth__kms__s3.medical-coding-output-encrypted-with-domain-customer-key|run#22|AssertionError|assert head.get("ServerSideEncryption") == "aws:kms", (
Issue-Finder-Service: com.amazonaws.connecthealth#ConnectHealth
Issue-Trace-Services: com.amazonaws.connecthealth#ConnectHealth com.amazonaws.kms#TrentService com.amazonaws.s3#AmazonS3
Issue-Commit: 211a6fe179b06df9efcc60435564116012632338

# connecthealth medical coding under a customer managed key: 2 net-new causes — a caller with no KMS key access is not refused, and results are written SSE-S3 instead of SSE-KMS under the domain's key

> _Note: this issue was identified against the code base at commit `211a6fe179b06df9efcc60435564116012632338`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartMedicalCodingJob

## Description
Two independent root causes on the medical-coding path of a domain that carries a customer managed key. Each is a separate defect and EACH must be closed before this issue is submitted.

Cause 1 of 2: StartMedicalCodingJob accepts a caller that may write the output bucket but holds NO permission on the domain's KMS key.
AWS: Smithy: StartMedicalCodingJob errors include AccessDeniedException @httpError 401 (and ValidationException @httpError 400); the model states no authorization rule for the domain's key, so the refusal itself is recorded behavior only. Recorded: when the caller's identity policy grants health-agent:StartMedicalCodingJob/GetMedicalCodingJob/GetDomain on the domain and s3:PutObject on the output bucket, but grants nothing on the domain's key (no kms:GenerateDataKey/Encrypt/Decrypt/DescribeKey/CreateGrant), the request is refused with error code AccessDeniedException and the FIXED message "Access denied to KMS key for customer." — no variable parts at all. Nothing is written anywhere in the bucket (no object version and no delete marker appears under the refused prefix). The same caller WITH key access starts a job that reaches SUCCEEDED and writes exactly <prefix>/<jobId>/medical-codes.json.
Emulator: answers success for the keyless caller — it returns a jobArn/jobId/creationTime and persists the job. The caller's access to the domain's key is never evaluated.
Why: this is an authorization bypass on a PHI path. A principal that is deliberately denied use of the domain's encryption key is allowed to drive a job whose output is encrypted with that key, and a client (or a security test) relying on the refusal to prove least-privilege enforcement is told the deny is in effect when it is not.
Fix: StartMedicalCodingJob's pre-flight authorization (services/service-com-amazonaws-connecthealth-connecthealth/src/ops/start_medical_coding_job.rs, before anything is minted) must, for a domain whose encryptionContext is CUSTOMER_MANAGED_KEY, verify the CALLER's access to that key and refuse with the modelled AccessDeniedException carrying that fixed sentence.
Traces: connecthealth__kms__s3.medical-coding-job-caller-without-domain-key-access-rejected.

Cause 2 of 2: the results object of a domain with a customer managed key is written with SSE-S3 instead of SSE-KMS under that key.
AWS: recorded behavior only (the model carries no encryption member for the output object; the service's data-protection documentation states domain data is encrypted under the domain's customer managed key when one is configured). Recorded: HeadObject on the object named by the completed job's medicalCodingOutput.uri reports ServerSideEncryption "aws:kms" and SSEKMSKeyId equal to the domain's kmsKeyArn; for a domain created WITHOUT a key (encryptionContext AWS_OWNED_KEY) the same object reports ServerSideEncryption "AES256" and no SSEKMSKeyId.
Emulator: writes the results object of the customer-managed-key domain with ServerSideEncryption "AES256" and no SSEKMSKeyId — the AWS-owned-key behavior — so the domain's key is recorded in the domain's encryptionContext but never used for the output it protects.
Why: the output is the only place the coded PHI lands. A client that enforces "all our data is under our CMK" by reading HeadObject, or by a bucket/organization policy requiring aws:kms with a specific key, observes the wrong encryption state; key rotation, grants and key-deletion revocation have no effect on data that is not actually under the key.
Fix: the component that writes the job's results object (the medical-coding job completion/output writer that puts <prefix>/<jobId>/medical-codes.json) must request SSE-KMS with the domain's kmsKeyArn whenever the domain's encryptionContext is CUSTOMER_MANAGED_KEY, and keep SSE-S3 only for AWS_OWNED_KEY domains.
Traces: connecthealth__kms__s3.medical-coding-output-encrypted-with-domain-customer-key.

Related open issues, none of which covers the above: 20261114T103624Z-connecthealth-3-net-new-causes-in-startpatientinsightsjob-clienttoken.md, 20261127T230030Z-connecthealth-3-net-new-causes-the-scribe-streaming.md. The resolved 20261216T224526Z issue addressed the CONTENT of the medical-coding output document, not its encryption, and the resolved 20261217T113858Z issue addressed shape-level refusals, not key authorization.

Note on service attribution: the suite lists these checks under the cross-service heading `connecthealth__kms__s3`; the defects are in the connecthealth medical-coding path (connecthealth, kms and s3 are all bootstrapped).

## Evidence
Behavioral replay of the connecthealth__kms__s3 group (0/2 passed).

Cause 1 — connecthealth__kms__s3.medical-coding-job-caller-without-domain-key-access-rejected. Setup: versioned bucket, kms CreateKey, CreateDomain with that key, two assumed roles differing ONLY in the kms statement; both roles confirmed able to GetDomain.
  Expected: code "AccessDeniedException", message "Access denied to KMS key for customer." and no object version/delete marker anywhere in the bucket.
  Actual: AssertionError: the request was expected to be refused, it returned {'jobArn': 'arn:aws:health-agent:<region>:<account>:domain/<domainId>/medical-coding-job/<jobId>', 'jobId': '<uuid>', 'creationTime': <ts>}

Cause 2 — connecthealth__kms__s3.medical-coding-output-encrypted-with-domain-customer-key. After a SUCCEEDED job on the CMK domain, HeadObject of medicalCodingOutput.uri:
  Expected ServerSideEncryption 'aws:kms' and SSEKMSKeyId == the domain's kmsKeyArn.
  Actual: AssertionError: results under the customer key carry ServerSideEncryption 'AES256' (and no SSEKMSKeyId).

(bucket names, key ARNs, domain/job ids and timestamps are per-run values and are not part of the requirement.)

## Steps to Reproduce
Cause 1: create a bucket (versioning enabled); kms CreateKey; connecthealth CreateDomain(kmsKeyArn=<key>). Create two IAM roles with identical policies allowing health-agent:StartMedicalCodingJob/GetMedicalCodingJob/GetDomain on the domain and s3:PutObject on the bucket; add kms:Encrypt/Decrypt/GenerateDataKey/DescribeKey/CreateGrant/ListGrants on the key to ONE of them. Assume the keyless role and call StartMedicalCodingJob with outputDataConfig.s3OutputPath s3://<bucket>/refused/. Observe success with a minted jobId; expect AccessDeniedException "Access denied to KMS key for customer." and nothing written in the bucket. The keyed role must still run the job to SUCCEEDED, writing allowed/<jobId>/medical-codes.json.
Cause 2: CreateDomain with a customer managed key and a second domain with no key; run StartMedicalCodingJob on each to SUCCEEDED; HeadObject the uri in each job's medicalCodingOutput. Observe AES256 for the CMK domain; expect aws:kms with SSEKMSKeyId == the domain's kmsKeyArn, and AES256 with no SSEKMSKeyId only for the keyless domain.
