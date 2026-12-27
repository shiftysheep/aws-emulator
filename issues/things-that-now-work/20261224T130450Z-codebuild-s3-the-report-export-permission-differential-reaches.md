Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__s3.codebuild-report-export-rejected-without-service-role-s3-write-on-the-group-path
Issue-Key: codebuild__s3.codebuild-report-export-rejected-without-service-role-s3-write-on-the-group-path|_report_of#28|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.s3#AmazonS3
Issue-Commit: 95344f7a4eb2f49b20686c3c17531c3b289dbfc9

# codebuild__s3: the report-export permission differential reaches no verdict — the build started against a role without s3:PutObject on the group's export path never settles, so UPLOAD_ARTIFACTS is never FAILED with a phase context

> _Note: this issue was identified against the code base at commit `95344f7a4eb2f49b20686c3c17531c3b289dbfc9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
1 cause.

Cause 1 of 1: a build whose project's service role may write one report group's S3 export path ('granted') but not its twin's ('withheld') never reaches a terminal buildStatus, so the whole permission differential this check exercises — a FAILED UPLOAD_ARTIFACTS phase carrying one non-empty PhaseContext.statusCode, an empty withheld path, a report that still records its test cases, and a successful rebuild once the path is granted — is never observable. The check exhausts its entire 60 s budget on the first poll loop and reports no assertion at all ("Check timed out after 60.0s").

AWS: Smithy (services/service-com-amazonaws-codebuild-codebuild-20161006/smithy-model/com-amazonaws-codebuild-codebuild-20161006.json): Build.buildStatus targets StatusType with values SUCCEEDED, FAILED, FAULT, TIMED_OUT, IN_PROGRESS, STOPPED; Build.phases targets BuildPhase, whose phaseType targets BuildPhaseType (SUBMITTED, QUEUED, PROVISIONING, DOWNLOAD_SOURCE, INSTALL, PRE_BUILD, BUILD, POST_BUILD, UPLOAD_ARTIFACTS, FINALIZING, COMPLETED), whose phaseStatus targets StatusType, and whose contexts targets PhaseContexts of PhaseContext {statusCode, message} — documented as "Additional information about a build phase that has an error". Per https://docs.aws.amazon.com/codebuild/latest/userguide/test-permissions.html the raw report files are written to the export bucket with the project's service role, so a group whose s3Destination path the role may not PutObject to fails the build's UPLOAD_ARTIFACTS phase. AWS therefore settles such a build: BatchGetBuilds reports buildComplete=true, phases contains exactly one UPLOAD_ARTIFACTS entry with phaseStatus FAILED and exactly one PhaseContext whose statusCode is a non-empty string, the BUILD and POST_BUILD phases are both SUCCEEDED (the commands themselves ran), build.buildStatus equals that upload phase's status, no object lands under the withheld path while the granted twin group's raw file does land, and the withheld group's report still leaves GENERATING and still serves its test cases through DescribeTestCases. Granting s3:PutObject on the second path makes the rebuild end SUCCEEDED and write exactly one object at <path>/<group>/<reportType>/<group>-<report-uuid>/<group>-raw/<file> (the '-raw' suffix and the '/' separators are fixed text; path, group name, report type, report id and file name come from the request and the minted report).

Emulator: the check never reaches any of those assertions. After CreateBucket, PutBucketTagging, CreateRole/PutRolePolicy, two CreateReportGroup calls with exportConfigType S3 and CreateProject all return, StartBuild returns a build id and the subsequent BatchGetBuilds poll loop (_completed) never sees buildComplete=true; the runner's 60 s wall-clock budget expires inside it and the replay reports only "Error: Check timed out after 60.0s" with no traceback line. Hypothesis: the same non-settling build-run state machine already reported for the assembled emulator in 20261221T171738Z-codebuild-builds-started-on-the-assembled-emulator-never.md (buildStatus pinned at IN_PROGRESS with currentPhase QUEUED); the replay report does NOT mark this check as owned by that issue or any other, so its replay key is carried here.

Why: a client that uses CodeBuild test reports to detect a mis-scoped service role gets no signal at all — the build never completes, so there is no FAILED UPLOAD_ARTIFACTS phase, no statusCode to troubleshoot with, no buildStatus to branch on, and no way to distinguish "the role lacks s3:PutObject on this export path" from "the build is still running". Every CI driver that polls BatchGetBuilds after StartBuild blocks until its own timeout, and the permission fix (granting the path and rebuilding) can never be confirmed.

Fix: the build-run state machine of the CodeBuild service — the code that claims a queued build, runs its phases and records the result — plus the report-export step inside UPLOAD_ARTIFACTS, which must attempt the S3 write under the project's service role, record a FAILED phaseStatus with one PhaseContext.statusCode when that write is denied, propagate that status to build.buildStatus, and leave the denied path empty while still finalizing the report and its test cases. Related but NOT covering this check: 20261220T113425Z-codebuild-s3-a-report-group-with-an-s3.md (the export write never happens for packaging NONE) and 20261221T171738Z-codebuild-builds-started-on-the-assembled-emulator-never.md (builds never settle) — neither carries this check's replay key.

Traces: codebuild__s3.codebuild-report-export-rejected-without-service-role-s3-write-on-the-group-path.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), heading codebuild__s3: 22/23 passed, 1 failed. The single failure, and the only failing check in the whole run not marked ALREADY FILED or OWNED by an open issue:

  [mismatch] codebuild__s3.codebuild-report-export-rejected-without-service-role-s3-write-on-the-group-path
  Error: Check timed out after 60.0s

No traceback frame is reported, so no assertion was reached: the check consumed its budget inside the first wait for the build it started (_build -> _completed, polling cb.batch_get_builds(ids=[build_id]) until got['buildComplete']).

Expected (AWS): BatchGetBuilds eventually reports buildComplete=true for the started build; its phases hold exactly one UPLOAD_ARTIFACTS entry with phaseStatus 'FAILED' and exactly one PhaseContext with a non-empty statusCode; BUILD and POST_BUILD are both 'SUCCEEDED'; build.buildStatus equals the upload phase's status; ListObjectsV2 under the withheld/ prefix is empty while granted/ holds exactly one '.../result.xml'; the withheld group's report leaves GENERATING and DescribeTestCases returns the one case the buildspec's JUnit file declared; after s3:PutObject is granted on the second path a rebuild ends 'SUCCEEDED' and writes exactly one object at withheld/<group>/TEST/<group>-<report-id>/<group>-raw/result.xml whose body is byte-for-byte the XML the build wrote.

Actual (emulator): the build never completes; the check produces no phase, no status code, no bucket listing and no report. (The bucket, group, role, project and build names in the recording are per-run generated values filling those templates, not requirements.)

Model evidence (smithy_query on services/service-com-amazonaws-codebuild-codebuild-20161006/smithy-model/com-amazonaws-codebuild-codebuild-20161006.json): StatusType values SUCCEEDED|FAILED|FAULT|TIMED_OUT|IN_PROGRESS|STOPPED; BuildPhaseType includes UPLOAD_ARTIFACTS; BuildPhase.contexts -> PhaseContexts -> PhaseContext {statusCode, message}, documented for a build phase that has an error.

## Steps to Reproduce
1. Boot the assembled emulator from this checkout (CodeBuild with S3 and IAM mounted beside it).
2. CreateBucket, then PutBucketTagging on it.
3. CreateRole trusting codebuild.amazonaws.com; PutRolePolicy granting codebuild:CreateReport/UpdateReport/BatchPutTestCases on 'arn:aws:codebuild:<region>:<account>:report-group/<stem>*' and s3:PutObject on 'arn:aws:s3:::<bucket>/granted/*' ONLY.
4. CreateReportGroup twice, type 'TEST', exportConfig {exportConfigType: 'S3', s3Destination: {bucket: <bucket>, path: 'granted'}} and the same with path 'withheld'.
5. CreateProject with source {type: 'NO_SOURCE', buildspec: ...} whose build phase writes a JUnit XML into junit/ and whose reports: section keys BOTH group ARNs (files: [result.xml], base-directory: junit, file-format: JUNITXML), artifacts {type: 'NO_ARTIFACTS'}, that service role, cloudWatchLogs DISABLED, timeoutInMinutes 10.
6. StartBuild and poll BatchGetBuilds. Observed: buildComplete never becomes true and the check's budget expires. Expected: the build settles with UPLOAD_ARTIFACTS phaseStatus 'FAILED' carrying one non-empty PhaseContext.statusCode, BUILD and POST_BUILD 'SUCCEEDED', buildStatus equal to the upload phase status.
7. ListObjectsV2 with prefix 'withheld/' (expect empty) and 'granted/' (expect exactly one '.../result.xml'); ListReportsForReportGroup + BatchGetReports on the withheld group (expect a settled, non-GENERATING report) and DescribeTestCases on it (expect the one declared case).
8. PutRolePolicy again, now granting s3:PutObject on both 'granted/*' and 'withheld/*', StartBuild again and poll: expect buildStatus 'SUCCEEDED' and exactly one object under 'withheld/' at <group>/TEST/<group>-<report-id>/<group>-raw/result.xml whose body equals the XML the build wrote.
9. Re-replay the check id in trace_ids.
