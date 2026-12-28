Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__kms.report-export-is-written-by-the-project-service-role-under-the-customer-key
Issue-Key: codebuild__kms.report-export-is-written-by-the-project-service-role-under-the-customer-key|run#36|AssertionError|assert time.monotonic() < deadline, f"build still {build.get('currentPhase')!r}"
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.kms#TrentService
Issue-Commit: ebc424dc05713af4c6341e62d3533902329a9c21

# codebuild__kms: a build on a project whose report group exports to S3 under a customer KMS key never leaves currentPhase QUEUED, so the SSE-KMS report export is never written

> _Note: this issue was identified against the code base at commit `ebc424dc05713af4c6341e62d3533902329a9c21`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetBuilds

## Description
Cause 1 of 1: a CodeBuild project whose buildspec declares a report for a report group with exportConfig.exportConfigType=S3 and an s3Destination carrying a customer KMS key (encryptionKey=<key ARN>, encryptionDisabled=false) accepts StartBuild, but the resulting build never leaves currentPhase 'QUEUED'. buildComplete never becomes true and buildStatus never reaches a terminal value, so no report is minted, no raw result file is uploaded under the export path, and the export's server-side-encryption key can never be observed. Failing check: codebuild__kms.report-export-is-written-by-the-project-service-role-under-the-customer-key.

RELATED, NOT COVERED: several open issues describe CodeBuild builds that do not settle — 20261221T171738Z-codebuild-builds-started-on-the-assembled-emulator-never.md (service token codebuild), 20261221T171738Z-codebuild-kms-a-build-on-a-project-whose.md (the alias-form encryptionKey artifact case), 20261220T113425Z-codebuild-s3-a-report-group-with-an-s3.md and 20261224T130450Z-codebuild-s3-the-report-export-permission-differential-reaches.md (service token codebuild__s3). None of them carries this check's replay key, so the codebuild__kms report-export-under-a-customer-key path is filed here to be re-replayed.

AWS: Smithy: Build.buildStatus targets com.amazonaws.codebuild#StatusType (SUCCEEDED | FAILED | FAULT | IN_PROGRESS | STOPPED | TIMED_OUT) and Build.buildComplete is a boolean defaulting to false that becomes true once the build is complete; Build.reportArns is the list of report ARNs the build produced. ReportExportConfig.exportConfigType S3 means "the report results are exported to an S3 bucket"; S3ReportExportConfig.packaging NONE means "CodeBuild creates the raw data in the output bucket", and S3ReportExportConfig.encryptionKey is "the encryption key for the report's encrypted raw data" with encryptionDisabled=false. On AWS the build runs to a terminal status, mints exactly one report for the buildspec-declared report group, and uploads the report's raw JUnit XML to <bucket>/<path>/ with SSE-KMS; the object's ServerSideEncryption is "aws:kms" and SSEKMSKeyId is the report group's configured key ARN. BatchGetReports then echoes the group's exportConfig.s3Destination (bucket and encryptionKey) on the report.

Emulator: the build is accepted and then parks. Replay output: AssertionError: build still 'QUEUED' (check_codebuild__kms_report_export_is_written_by_the_project_service_role_under_the_customer_key.py line 220, polling BatchGetBuilds until the deadline). Because the build never completes, every downstream requirement is unreachable: Build.reportArns stays empty, no object appears under the export path, so neither the SSE-KMS encryption of the export nor the report's recorded exportConfig can be checked. The emulator serves no error and no terminal phase — the build simply stays claimed at QUEUED.

Why: a client that configures a report group to export its raw results to S3 under its own CMK — the documented way to retain and protect test results — gets a build that never finishes instead of an encrypted export. CI jobs that wait for buildComplete hang until their own timeout; downstream consumers that read the exported raw file or the report's exportConfig see nothing, and the customer-managed key is never exercised, so a misconfigured key grant is never surfaced either.

Fix: the CodeBuild build-run state machine (the step that advances a claimed build out of QUEUED through its phases to a terminal buildStatus with buildComplete=true) and the report-ingest/export step that, for a report group with exportConfigType=S3, writes the report's raw file to the configured bucket and path with SSE-KMS under s3Destination.encryptionKey and records that destination on the report. A build that cannot be run or whose export cannot be written must settle to a terminal FAILED/FAULT status with a recorded phase outcome rather than remaining parked at QUEUED.

Traces: codebuild__kms.report-export-is-written-by-the-project-service-role-under-the-customer-key.

## Evidence
Expected (AWS): after StartBuild on a project whose buildspec declares a report for an S3-exporting report group, BatchGetBuilds eventually reports buildComplete=true with buildStatus 'SUCCEEDED' and exactly one entry in reportArns; one raw file lands under <bucket>/exports/ whose HeadObject shows ServerSideEncryption 'aws:kms' and SSEKMSKeyId equal to the report group's s3Destination.encryptionKey; BatchGetReports echoes that bucket and encryptionKey on the report.
Actual (emulator): "AssertionError: build still 'QUEUED'" — currentPhase never advances past QUEUED, buildComplete stays false and buildStatus never becomes terminal within the poll deadline. reportArns is never populated, no object exists under the export path, and the export's SSE-KMS key id and the report's exportConfig are therefore unobservable. No HTTP error or error code is returned; the divergence is the non-terminal state, not a refusal.

## Steps to Reproduce
1. KMS CreateKey to get a customer key ARN.
2. S3 CreateBucket for the export destination.
3. IAM CreateRole trusted by codebuild.amazonaws.com, with an inline policy granting codebuild:CreateReport/UpdateReport/BatchPutTestCases on the report group, s3:PutObject on the bucket, s3:GetBucketAcl/GetBucketLocation on the bucket, and kms:GenerateDataKey/Encrypt/Decrypt on the key.
4. CodeBuild CreateReportGroup with type=TEST and exportConfig={exportConfigType: S3, s3Destination: {bucket, path: "exports", packaging: NONE, encryptionKey: <key ARN>, encryptionDisabled: false}}.
5. CodeBuild CreateProject with source type NO_SOURCE whose buildspec writes a JUnit XML file and declares a reports entry keyed by the report group ARN (file-format JUNITXML), artifacts NO_ARTIFACTS, serviceRole set to the role above.
6. StartBuild, then poll BatchGetBuilds. Observed: currentPhase stays 'QUEUED' and buildComplete stays false indefinitely; expected a terminal buildStatus, one reportArn, and one SSE-KMS-encrypted raw file under exports/ encrypted with the report group's key.
