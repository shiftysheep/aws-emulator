Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline__kms.artifact-store-key-type-other-than-kms-rejected codepipeline__kms.aws-managed-artifact-key-refuses-deletion-and-disable-rejected codepipeline__kms.default-artifact-store-encrypts-artifacts-under-the-aws-s3-managed-key codepipeline__kms.job-artifact-credentials-read-the-cmk-encrypted-input-decrypted
Issue-Key: codepipeline__kms.artifact-store-key-type-other-than-kms-rejected|run#37|AssertionError|assert last["status"] == "Succeeded", (
Issue-Key: codepipeline__kms.aws-managed-artifact-key-refuses-deletion-and-disable-rejected|run#23|AssertionError|assert fetched["status"] == "Succeeded", f"the source action ended {fetched['status']!r}"
Issue-Key: codepipeline__kms.default-artifact-store-encrypts-artifacts-under-the-aws-s3-managed-key|run#33|AssertionError|assert status == "Succeeded", (
Issue-Key: codepipeline__kms.job-artifact-credentials-read-the-cmk-encrypted-input-decrypted|run#42|AssertionError|assert status == "Succeeded", f"the pipeline execution ended {status!r}, expected 'Succeeded'"
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.kms#TrentService
Issue-Commit: 6c8816ffbb935e75796a2d5388980c12514f78f2

# codepipeline__kms: every artifact-store encryption check fails at the Source action — the emulator's own read of the source object is refused with 400 AuthorizationHeaderMalformed, so no artifact is ever written under any key

> _Note: this issue was identified against the code base at commit `6c8816ffbb935e75796a2d5388980c12514f78f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPipelineState

## Description
This issue carries ONE net-new root cause under the `codepipeline__kms` heading, grounded in the 4 failing checks in trace_ids (the fifth failure of this heading, alias-arn-encryption-key-encrypts-artifacts-under-its-target-key, is OWNED by 20261225T212821Z-codepipeline-kms-a-job-s-artifactcredentials-cannot-decrypt.md and is excluded). That open issue does NOT cover these four: it carries only its own replay key and describes a decrypt failure in the job's artifactCredentials, whereas these four never get as far as writing an artifact.

Cause 1 of 1: the S3 Source action of a pipeline whose artifactStore declares an encryptionKey (CMK, alias, or the default S3-managed key) always ends 'Failed', because the read the emulator itself performs against its own S3 of the source object is refused with HTTP 400 AuthorizationHeaderMalformed.
AWS: recorded behavior only for the internal read; Smithy (codepipeline-2015-07-09): GetPipelineState reports per action latestExecution{status: ActionExecutionStatus, summary, errorDetails{code,message}} and ListActionExecutions reports output.executionResult{externalExecutionSummary, errorDetails}. With an existing source object the Source action reaches 'Succeeded' with no errorDetails and the execution reaches 'Succeeded', after which the output artifact object exists in the artifact store encrypted under the declared key (SSE-KMS with the artifactStore encryptionKey, or SSE-S3/aws:kms with the aws/s3 managed key when none is declared). AWS's S3 answers 400 AuthorizationHeaderMalformed 'The authorization header is malformed; the region \'<signed region>\' is wrong; expecting \'<bucket region>\'' only when the SigV4 credential scope names a region other than the bucket's — never for a bucket created and read through the same regional endpoint.
Emulator: the Source action ends 'Failed' with errorDetails.code 'RevisionUnavailable' and summary/message "the source object s3://<bucket>/<key> could not be read: AuthorizationHeaderMalformed: The authorization header is malformed; the region '<signed region>' is wrong; expecting '<endpoint region>'" (fixed text 'the source object s3://' + '/' + ' could not be read: ' plus the relayed S3 error's fixed text; variable parts: bucket, key and the two region names) and the execution ends 'Failed'. The harness had already PUT that object through the same endpoint successfully. Hypothesis: the S3 request-authentication path validates the credential-scope region against a hard-wired/default us-east-1 instead of the region the emulator serves.
Why: no artifact is ever produced, so nothing about artifact-store encryption is observable: a client cannot verify that objects are encrypted under the declared CMK or under the aws/s3 managed key by default, and a job can never read a CMK-encrypted input. Even the pure validation check (artifactStore type other than KMS) grades nothing because its accepted control pipeline fails first.
Fix: the S3 service's SigV4 credential-scope/region validation and/or the region the internal S3 client used by the CodePipeline source-action reader signs for. Not the KMS integration and not the Source-action handler, which relays the error correctly.
Traces: the 4 check ids in trace_ids, as examples; the same refusal appears verbatim under the codepipeline, codepipeline__ecr, codepipeline__lambda and cloudformation__* headings in this replay.

## Evidence
codepipeline__kms.default-artifact-store-encrypts-artifacts-under-the-aws-s3-managed-key: AssertionError: expected the execution to succeed, got 'Failed'; actions: [('Fetch', 'Failed', {'externalExecutionSummary': "the source object s3://<bucket>/in/source.zip could not be read: AuthorizationHeaderMalformed: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'", 'errorDetails': {'code': 'RevisionUnavailable', 'message': "the source object s3://<bucket>/in/source.zip could not be read: AuthorizationHeaderMalformed: ..."}})]. Expected 'Succeeded' with the output object present and encrypted under the aws/s3 managed key.
codepipeline__kms.artifact-store-key-type-other-than-kms-rejected: AssertionError: the source action ended 'Failed': {'externalExecutionSummary': "the source object s3://<bucket>/upload/site.zip could not be read: AuthorizationHeaderMalformed: ...", 'errorDetails': {'code': 'RevisionUnavailable', 'message': ...}}.
codepipeline__kms.aws-managed-artifact-key-refuses-deletion-and-disable-rejected: AssertionError: the source action ended 'Failed'.
codepipeline__kms.job-artifact-credentials-read-the-cmk-encrypted-input-decrypted: AssertionError: the pipeline execution ended 'Failed', expected 'Succeeded'.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the 4 check ids in trace_ids.
2. Create a KMS key, create a bucket and PUT a zip at in/source.zip through the emulator's regional endpoint (all answer 200).
3. CreatePipeline with artifactStore {type: S3, location: <bucket>, encryptionKey: {id: <key arn>, type: KMS}} (and, for the default case, with no encryptionKey) and a Source action {category: Source, owner: AWS, provider: S3, version: '1', configuration: {S3Bucket: <bucket>, S3ObjectKey: in/source.zip, PollForSourceChanges: 'false'}}; StartPipelineExecution.
4. Poll GetPipelineState / ListActionExecutions: AWS reports the Source action Succeeded and the execution Succeeded, with the artifact object written under the declared key; the emulator reports Failed with errorDetails.code 'RevisionUnavailable' and the relayed 400 AuthorizationHeaderMalformed message quoted above.
5. GetObject the same source key with an ordinary client to confirm it is readable (200), isolating the internally-issued read.
