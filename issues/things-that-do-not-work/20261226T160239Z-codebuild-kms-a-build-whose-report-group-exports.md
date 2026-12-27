Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__kms.report-export-is-written-by-the-project-service-role-under-the-customer-key
Issue-Key: codebuild__kms.report-export-is-written-by-the-project-service-role-under-the-customer-key|run#38|AssertionError|assert build["buildStatus"] == "SUCCEEDED", (
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.kms#TrentService
Issue-Commit: 8bae2821b7e6098ddb3ca3c2f040ced8c4ab49d9

# codebuild__kms: a build whose report group exports to S3 under a customer KMS key now FAILS in UPLOAD_ARTIFACTS, so the SSE-KMS export is never written

> _Note: this issue was identified against the code base at commit `8bae2821b7e6098ddb3ca3c2f040ced8c4ab49d9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
1 cause.

Cause 1 of 1: a build on a project with a NO_ARTIFACTS artifacts block, whose buildspec reports section targets a report group configured to export to S3 with an encryptionKey (a customer CMK) into a bucket whose policy allows s3:PutObject only to the project's service role, reports UPLOAD_ARTIFACTS FAILED and ends buildStatus FAILED.
AWS: recorded behavior — the build SUCCEEDS. Its report is ingested into the group, and the group's raw result file is written under the configured s3Destination path BY THE PROJECT'S SERVICE ROLE (so a bucket policy that denies s3:PutObject to every principal other than that role still lets the export land), sealed SSE-KMS under the group's encryptionKey: HeadObject reports ServerSideEncryption 'aws:kms' and SSEKMSKeyId equal to the key ARN, and the object body is the build's JUnit XML verbatim. BatchGetBuilds reports exactly one reportArns entry, and the resulting Report records exportConfig.s3Destination with the group's bucket and encryptionKey. Artifacts are NO_ARTIFACTS, so the UPLOAD_ARTIFACTS phase has nothing to upload besides the report export and SUCCEEDS.
Emulator: the build runs every phase through POST_BUILD SUCCEEDED, then reports UPLOAD_ARTIFACTS FAILED, FINALIZING SUCCEEDED, COMPLETED, and buildStatus FAILED; no object appears under the export prefix, so neither the SSE-KMS sealing nor the exported body can be observed. Hypothesis: the export write is attempted by a principal other than the project's service role (or without the group's KMS key) and is refused by the bucket's explicit-deny policy, and that refusal is surfaced as an UPLOAD_ARTIFACTS failure even though the project declares NO_ARTIFACTS.
Why: a client that relies on CodeBuild's report-export contract — a CI pipeline that gates on buildStatus SUCCEEDED and then reads the exported JUnit XML out of a locked-down, CMK-encrypted bucket — sees the build fail outright and gets no export, so neither the report-export path nor the service-role-attributed, SSE-KMS-sealed write can be exercised at all.
Related open issue: 20261225T051012Z-codebuild-kms-a-build-on-a-project-whose-baa38a.md reports this same scenario stuck in currentPhase QUEUED; the build now reaches a terminal state and fails in UPLOAD_ARTIFACTS instead, so that issue does not carry this failure, and this cause is filed net-new.
Fix: the build runtime's report-export step (the UPLOAD_ARTIFACTS/report-export stage of the build driver) and the identity it writes the export object under — write as the project's serviceRole with the report group's exportConfig.s3Destination encryptionKey, and do not fail UPLOAD_ARTIFACTS for a NO_ARTIFACTS project.
Traces: codebuild__kms.report-export-is-written-by-the-project-service-role-under-the-customer-key.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), service codebuild__kms — 1 surviving mismatch of 1 failure.
- report-export-is-written-by-the-project-service-role-under-the-customer-key: "AssertionError: build ended 'FAILED'; phases [('SUBMITTED', 'SUCCEEDED'), ('QUEUED', 'SUCCEEDED'), ('PROVISIONING', 'SUCCEEDED'), ('DOWNLOAD_SOURCE', 'SUCCEEDED'), ('INSTALL', 'SUCCEEDED'), ('PRE_BUILD', 'SUCCEEDED'), ('BUILD', 'SUCCEEDED'), ('POST_BUILD', 'SUCCEEDED'), ('UPLOAD_ARTIFACTS', 'FAILED'), ('FINALIZING', 'SUCCEEDED'), ('COMPLETED', None)]". The check asserts buildStatus SUCCEEDED, then one reportArns entry, then exactly one object under the 'exports/' prefix whose HeadObject reports (ServerSideEncryption, SSEKMSKeyId) == ('aws:kms', <group key ARN>) and whose body equals the build's JUnit XML, then Report.exportConfig.s3Destination carrying the bucket and encryptionKey.
- The check's own setup assertions pass first: the CMK is created, the bucket policy that denies s3:PutObject to every principal other than the service role is confirmed in force (the check's own principal is refused AccessDenied), the report group is created with exportConfigType S3 + s3Destination{bucket, path 'exports', packaging NONE, encryptionKey}, and the project is created with artifacts {type: NO_ARTIFACTS} and a buildspec whose reports section targets the group.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create a KMS CMK and an S3 bucket; attach a bucket policy denying s3:PutObject to every principal except a codebuild-trusting service role.
3. CreateReportGroup(type=TEST, exportConfig={exportConfigType: S3, s3Destination: {bucket, path: 'exports', packaging: 'NONE', encryptionKey: <CMK ARN>, encryptionDisabled: false}}).
4. CreateProject with source NO_SOURCE and a buildspec that writes junit.xml and declares a reports section for that group ARN, artifacts {type: NO_ARTIFACTS}, serviceRole = that role.
5. StartBuild and poll BatchGetBuilds until buildComplete — the build ends FAILED with UPLOAD_ARTIFACTS FAILED and no object is written under exports/.
6. Re-replay codebuild__kms.report-export-is-written-by-the-project-service-role-under-the-customer-key.
