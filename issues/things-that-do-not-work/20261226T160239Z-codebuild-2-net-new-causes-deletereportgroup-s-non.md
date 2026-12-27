Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild.report-group-delete-without-reports-flag-rejected-while-report-held codebuild.retry-build-account-limit-exceeded-blocked
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild.report-group-delete-without-reports-flag-rejected-while-report-held|run#23|AssertionError|assert (code, message) == (
Issue-Key: codebuild.retry-build-account-limit-exceeded-blocked|run#32|AssertionError|assert retried_now["buildStatus"] == "IN_PROGRESS", (
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: 8bae2821b7e6098ddb3ca3c2f040ced8c4ab49d9

# codebuild: 2 net-new causes — DeleteReportGroup's non-empty-group refusal message is emulator-authored, and a retried build is already terminal on the first independent read

> _Note: this issue was identified against the code base at commit `8bae2821b7e6098ddb3ca3c2f040ced8c4ab49d9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteReportGroup

## Description
Two net-new CodeBuild causes survive the report's OWNED/ALREADY-FILED markings in this service (codebuild.start-build-s3-logs-bucket-owner-access-outside-enum-rejected is marked OWNED by 20261222T112918Z-codebuild-startbuild-with-an-s3logs-logsconfigoverride-never-settles.md and is skipped here).

2 causes.

Cause 1 of 2: DeleteReportGroup with deleteReports=false on a group that still holds a report is refused with the right error type but emulator-authored message text.
AWS: Smithy — DeleteReportGroup takes arn (required, NonEmptyString @length min 1) and deleteReports (Boolean, default false) and models exactly one error, InvalidInputException (client, HTTP 400). Recorded behavior: deleting a report group that still holds at least one report without deleteReports=true is refused HTTP 400 InvalidInputException with the message "Report group could only be deleted after its reports are deleted" — that whole sentence is fixed text with no variable parts (it names neither the group nor the reports), and the group and its reports are left intact. Once DeleteReport has removed the last report, the same DeleteReportGroup(deleteReports=false) succeeds.
Emulator: the call is refused InvalidInputException, but the message is "Before you delete a report group, you must delete its reports" — text AWS never serves for this error class.
Why: a client that branches on the refusal text (CLI wrappers, CDK/CFN custom resources and teardown scripts commonly match the service's sentence to tell "group still has reports, delete them and retry" from any other InvalidInputException) sees an unrecognised message and either aborts the teardown or retries a call that can never succeed.
Fix: the DeleteReportGroup handler's validation/refusal path — the message constant for the non-empty-group refusal.
Traces: codebuild.report-group-delete-without-reports-flag-rejected-while-report-held.

Cause 2 of 2: a build minted by RetryBuild is already terminal on the first independent BatchGetBuilds, so no retried build is ever observable IN_PROGRESS.
AWS: Smithy — RetryBuild returns a Build and BatchGetBuilds returns builds/buildsNotFound; recorded behavior: RetryBuild mints a NEW build id and returns it with buildStatus IN_PROGRESS, and because a real build spends time in QUEUED/PROVISIONING/DOWNLOAD_SOURCE before any command runs, an immediate independent BatchGetBuilds on that new id still reads buildStatus IN_PROGRESS; it only becomes SUCCEEDED after the build actually finishes.
Emulator: RetryBuild's own response does carry IN_PROGRESS, but the very next independent BatchGetBuilds on the returned id already reads SUCCEEDED — the retried build is run to completion before the caller's next request, so there is no observable in-flight window for a retried build. A fixed issue, 20261129T185908Z-codebuild-a-retried-build-is-already-succeeded-on.md, claimed exactly this behavior; it is present again on this checkout, on the same check.
Why: any client that starts a retry and then watches it — a poll loop keyed on IN_PROGRESS, a waiter, a CI step that lists in-flight builds, or a concurrency test that expects the retried build to occupy the project's concurrentBuildLimit slot — observes a build that was never running, so progress reporting, cancellation (StopBuild) and concurrency accounting against the retried build cannot be exercised.
Fix: the RetryBuild handler and the build-lifecycle driver in build state — a retried build must be registered in-flight and advanced by the same phase clock as StartBuild instead of being completed within the mint.
Traces: codebuild.retry-build-account-limit-exceeded-blocked.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), service codebuild — 2 surviving mismatches of 3 failures (the third is marked OWNED and skipped).
- codebuild.report-group-delete-without-reports-flag-rejected-while-report-held: "AssertionError: refusal was ('InvalidInputException', 'Before you delete a report group, you must delete its reports')"; the check asserts (code, message) == ('InvalidInputException', 'Report group could only be deleted after its reports are deleted'). The code matches, the message does not.
- codebuild.retry-build-account-limit-exceeded-blocked: "AssertionError: expected the retried build 'sim2real-cb-lim-<id>:<uuid>' to read back IN_PROGRESS via an independent BatchGetBuilds, got 'SUCCEEDED'". The preceding assertions in the same check pass, i.e. RetryBuild's own response reported IN_PROGRESS and minted a new id; only the independent read diverges.
Model evidence: smithy_query operation DeleteReportGroup — input {arn required, deleteReports Boolean default false}, errors [InvalidInputException client/400]; RetryBuild — output {build: Build}, errors [AccountLimitExceededException, InvalidInputException, ResourceNotFoundException]; BatchGetBuilds — output {builds, buildsNotFound}.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Cause 1: CreateReportGroup(type=TEST, exportConfig NO_EXPORT), run a project build that writes a JUnit report into that group, then call DeleteReportGroup(arn=<group>, deleteReports=false). The refusal is InvalidInputException with 'Before you delete a report group, you must delete its reports' instead of 'Report group could only be deleted after its reports are deleted'.
3. Cause 2: CreateProject(concurrentBuildLimit=1), StartBuild a fast build and let it finish, then RetryBuild(id=<that build>) and immediately call BatchGetBuilds(ids=[<the new id>]) — buildStatus is already SUCCEEDED instead of IN_PROGRESS.
4. Re-replay the two check ids in trace_ids.
