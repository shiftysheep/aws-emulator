Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__s3.codebuild-report-export-rejected-without-service-role-s3-write-on-the-group-path
Issue-Key: codebuild__s3.codebuild-report-export-rejected-without-service-role-s3-write-on-the-group-path|_report_of#28|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.s3#AmazonS3
Issue-Commit: 6bf8c7e4b64cc34720f7577b2080d004a53ae839

# codebuild__s3: the report-export permission differential never reaches an observable step — no terminal denied build, no granted-path export, no settled report (1 cause)

> _Note: this issue was identified against the code base at commit `6bf8c7e4b64cc34720f7577b2080d004a53ae839`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
1 cause.

Cause 1 of 1: a build on a NO_ARTIFACTS project whose buildspec `reports` section targets two TEST report groups that export to S3 under the same bucket but different paths — one path the project's serviceRole is granted s3:PutObject on ('granted/'), one it is not ('withheld/') — never produces any of the observations the report-export permission contract is made of. The check exhausts the harness budget (60 s) before it can read a single one of them, so the whole differential is unobservable.
AWS: documented + recorded behavior (https://docs.aws.amazon.com/codebuild/latest/userguide/test-permissions.html). The raw report files are written to S3 BY THE PROJECT'S SERVICE ROLE, so the per-path grant decides per group. The build's commands succeed (BUILD and POST_BUILD both SUCCEEDED) and then the export of the withheld group fails the upload: BatchGetBuilds reports exactly one UPLOAD_ARTIFACTS phase with phaseStatus FAILED (Smithy: BuildPhase.phaseStatus -> StatusType; BuildPhase.contexts -> PhaseContexts) carrying exactly one PhaseContext with a non-empty statusCode (Smithy: PhaseContext.statusCode, 'the status code for the context of the build phase'), and build.buildStatus equals that phase's status (FAILED). Nothing is written under the withheld path, while the granted twin group still exports exactly one object ending in '/result.xml'. The withheld group's report is nevertheless ingested: ListReportsForReportGroup lists it, it leaves status GENERATING (Smithy: Report.status -> ReportStatusType), and DescribeTestCases returns the build's single JUnit test case. After the inline role policy is widened to cover the withheld path too, a rebuild ends buildStatus SUCCEEDED and the raw file lands at the group's export key, laid out as <path>/<groupName>/TEST/<groupName>-<reportId>/<groupName>-raw/result.xml (fixed text: the path segments 'TEST' and the '-raw' suffix; variable parts: the configured s3Destination.path, the group name and the report id from the created report), with a body byte-identical to the JUnit XML the build wrote.
Emulator: the check is killed by the harness with 'Check timed out after 60.0s'. No terminal build is reached inside the budget, so none of UPLOAD_ARTIFACTS FAILED, its single statusCode context, the empty withheld/ listing, the granted/ export object, the settled withheld report and its test case, or the post-grant SUCCEEDED rebuild and its exported object can be observed at all. Hypothesis: the build driver does not settle this project's builds (or settles them only far outside the budget), consistent with the sibling KMS report-export scenario and with builds started by StartBuild not leaving their non-terminal state; the emulator's own per-path export authorization is therefore untested rather than known-wrong.
Why: a CI client that gates on CodeBuild's report-export contract — fail the build when the service role may not write a report group's export path, keep the report and its test cases anyway, export the groups the role may write, and recover by widening the role policy — gets no verdict whatsoever from the emulator: builds hang instead of ending FAILED or SUCCEEDED, so both the denial signal (UPLOAD_ARTIFACTS FAILED + statusCode context) and the recovery signal are absent, and automation waiting on buildComplete blocks indefinitely.
Related open issues (neither carries this check's replay key): 20261226T160239Z-codebuild-kms-a-build-whose-report-group-exports.md reports the same export stage failing UPLOAD_ARTIFACTS for a CMK-encrypted group, and 20261226T080039Z-codebuild-builds-started-by-startbuild-never-leave-buildstatus.md reports builds not leaving IN_PROGRESS/QUEUED; this cause is the S3 per-path service-role export differential and is filed net-new.
Fix: the build runtime's build driver and its UPLOAD_ARTIFACTS/report-export stage — settle the build to a terminal buildStatus within the build timeout, attempt each report group's raw-file export as the project's serviceRole against the group's exportConfig.s3Destination, record a refused export as UPLOAD_ARTIFACTS FAILED with one PhaseContext.statusCode and propagate it to buildStatus, write nothing on the refused path while still ingesting the report and its test cases, and let a later build export once the role's policy allows the path.
Traces: codebuild__s3.codebuild-report-export-rejected-without-service-role-s3-write-on-the-group-path.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), service codebuild__s3 — 1 surviving mismatch of 1 failure.
- codebuild-report-export-rejected-without-service-role-s3-write-on-the-group-path: verdict 'mismatch', detail 'Check timed out after 60.0s'. No assertion in the check's body was ever reached, so the emulator produced none of the required observations within the budget.
Expected (per the check, after the setup calls succeed): _completed() returns a build with buildComplete true; its phases hold exactly one UPLOAD_ARTIFACTS with phaseStatus 'FAILED' and exactly one contexts entry with a non-empty string statusCode; [(BUILD, phaseStatus), (POST_BUILD, phaseStatus)] == [('BUILD','SUCCEEDED'), ('POST_BUILD','SUCCEEDED')]; buildStatus == 'FAILED'; ListObjectsV2(Prefix='withheld/') empty; ListObjectsV2(Prefix='granted/') holds exactly one key ending '/result.xml'; the withheld group's report leaves GENERATING and DescribeTestCases lists the build's single case; after widening the inline role policy, a rebuild ends 'SUCCEEDED' and withheld/ holds exactly '<path>/<group>/TEST/<group>-<reportId>/<group>-raw/result.xml' whose body equals the JUnit XML written by the buildspec.
Actual: the check never returned; the harness terminated it at 60.0 s with no build reaching buildComplete.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateBucket, then CreateRole trusting codebuild.amazonaws.com and PutRolePolicy granting codebuild:CreateReport/UpdateReport/BatchPutTestCases on the report-group stem plus s3:PutObject on 'arn:aws:s3:::<bucket>/granted/*' only.
3. CreateReportGroup twice (type TEST) with exportConfig {exportConfigType: S3, s3Destination: {bucket, path: 'granted'}} and {..., path: 'withheld'}.
4. CreateProject with source NO_SOURCE and a buildspec that writes junit/result.xml and declares a reports section for BOTH group ARNs, artifacts {type: NO_ARTIFACTS}, serviceRole = that role, cloudWatchLogs DISABLED.
5. StartBuild and poll BatchGetBuilds for buildComplete — no terminal build is observed, so UPLOAD_ARTIFACTS FAILED, its statusCode context, the empty withheld/ path and the granted/ export never appear.
6. Re-replay codebuild__s3.codebuild-report-export-rejected-without-service-role-s3-write-on-the-group-path.
