Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__stepfunctions.start-build-task-override-reaches-the-build-it-starts codebuild__stepfunctions.start-build-task-on-a-missing-project-is-caught-by-its-error-name-rejected codebuild__stepfunctions.sdk-start-build-task-on-a-missing-project-rejected-while-the-override-reaches-a-real-build codebuild__stepfunctions.start-build-task-without-start-build-grant-fails-and-starts-no-build-rejected codebuild__stepfunctions.batch-delete-builds-task-reports-a-never-started-id-as-deleted-beside-a-finished-build codebuild__stepfunctions.task-state-start-build-batch-on-a-project-without-batch-config-rejected codebuild__stepfunctions.task-state-starts-a-build-batch-that-runs-with-the-forwarded-environment-override
Issue-Key: codebuild__stepfunctions.start-build-task-override-reaches-the-build-it-starts|run#10|AssertionError|assert done["status"] == "SUCCEEDED", (
Issue-Key: codebuild__stepfunctions.start-build-task-on-a-missing-project-is-caught-by-its-error-name-rejected|run#11|AssertionError|assert control["status"] == "SUCCEEDED", (
Issue-Key: codebuild__stepfunctions.sdk-start-build-task-on-a-missing-project-rejected-while-the-override-reaches-a-real-build|_start#19|AssertionError|assert res["status"] == "SUCCEEDED", (
Issue-Key: codebuild__stepfunctions.start-build-task-without-start-build-grant-fails-and-starts-no-build-rejected|run#14|AssertionError|assert control["status"] == "SUCCEEDED", (
Issue-Key: codebuild__stepfunctions.batch-delete-builds-task-reports-a-never-started-id-as-deleted-beside-a-finished-build|run#10|AssertionError|assert started["status"] == "SUCCEEDED", (
Issue-Key: codebuild__stepfunctions.task-state-start-build-batch-on-a-project-without-batch-config-rejected|_execute#18|AssertionError|assert desc["status"] == "SUCCEEDED", (
Issue-Key: codebuild__stepfunctions.task-state-starts-a-build-batch-that-runs-with-the-forwarded-environment-override|run#20|AssertionError|assert desc["status"] == "SUCCEEDED", (
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: ebf7eb769b29483587fbc5c881961ef8144e24b9

# codebuild__stepfunctions: a Task state whose resource is a codebuild integration (optimized or aws-sdk) is never called — the execution fails with States.Runtime naming codebuild as an unsupported integration

> _Note: this issue was identified against the code base at commit `ebf7eb769b29483587fbc5c881961ef8144e24b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution

## Description
1 cause.

Cause 1 of 1: Step Functions makes no Task-state integration call to CodeBuild.
AWS: recorded behavior (Step Functions' service-integration reference) — a Task state whose Resource is arn:aws:states:::codebuild:startBuild, arn:aws:states:::codebuild:startBuildBatch, arn:aws:states:::codebuild:batchDeleteBuilds or the AWS SDK form arn:aws:states:::aws-sdk:codebuild:startBuild performs that CodeBuild call with the state's Parameters as the request, puts the API response in the state's result, and routes a failed call through the error name the integration raises (CodeBuild.ResourceNotFoundException / CodeBuild.AWSCodeBuildException, States.TaskFailed, and an IAM denial for a machine role without codebuild:StartBuild), so the lanes under test end in their Pass states and the real build is started with the forwarded overrides.
Emulator: every such execution ends FAILED with error States.Runtime and the cause "state '<Name>': '<resource arn>' names an integration with 'codebuild', which is not one of the services this emulator makes a 'Task' state's integration call to, so nothing was run for it" — an emulator-authored cause that announces the emulator, carries no CodeBuild error name, and is raised before any CodeBuild call is attempted. No build is started, so neither the success path nor any of the modelled failure/Catch paths (missing project, missing batch config, withheld StartBuild grant, a never-started id reported by BatchDeleteBuilds) can be exercised.
Why: a state machine that orchestrates builds — the standard CI pattern — cannot run at all, and the failure it does produce is a runtime error no Catch written against CodeBuild's error names matches, so error handling under test behaves nothing like AWS's. The open issue 20261217T010516Z-iam-stepfunctions-step-functions-teststate-cannot-run-an-aws-sdk.md reports the same gap for the iam integration under another service; it carries none of these replay keys and does not cover codebuild.
Fix: the Step Functions Task-state integration dispatcher — register the codebuild optimized integrations (startBuild, startBuild.sync, startBuildBatch, batchDeleteBuilds, stopBuild) and the aws-sdk:codebuild family, invoke the operation with the state's Parameters, and surface the service error as the integration's error name.
Traces: codebuild__stepfunctions.start-build-task-override-reaches-the-build-it-starts, codebuild__stepfunctions.start-build-task-on-a-missing-project-is-caught-by-its-error-name-rejected, codebuild__stepfunctions.sdk-start-build-task-on-a-missing-project-rejected-while-the-override-reaches-a-real-build, codebuild__stepfunctions.start-build-task-without-start-build-grant-fails-and-starts-no-build-rejected, codebuild__stepfunctions.batch-delete-builds-task-reports-a-never-started-id-as-deleted-beside-a-finished-build, codebuild__stepfunctions.task-state-start-build-batch-on-a-project-without-batch-config-rejected, codebuild__stepfunctions.task-state-starts-a-build-batch-that-runs-with-the-forwarded-environment-override.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), service codebuild__stepfunctions, 0/7 passed. All seven failures carry the same cause text, differing only in state name and resource ARN:
- "execution ended 'FAILED': 'States.Runtime' \"state 'Kick': 'arn:aws:states:::codebuild:startBuild' names an integration with 'codebuild', which is not one of the services this emulator makes a 'Task' state's integration call to, so nothing was run for it\""
- "... state 'Batch': 'arn:aws:states:::codebuild:startBuildBatch' ..."
- "... state 'Build': 'arn:aws:states:::aws-sdk:codebuild:startBuild' ..."
- "... state 'Start': 'arn:aws:states:::codebuild:startBuild' ..."
The checks assert the opposite: that each lane ends in its Pass state, that a missing project is caught by its CodeBuild error name, that no build is started when the machine role lacks codebuild:StartBuild, and that a forwarded environmentVariablesOverride reaches the started build/batch.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create a state machine with a Task state Resource 'arn:aws:states:::codebuild:startBuild' and Parameters {'ProjectName': '<p>'}, and StartExecution.
3. DescribeExecution — status FAILED, error States.Runtime, cause naming codebuild as an integration the emulator does not call; ListBuildsForProject shows no build.
4. Repeat with 'arn:aws:states:::codebuild:startBuildBatch', 'arn:aws:states:::codebuild:batchDeleteBuilds' and 'arn:aws:states:::aws-sdk:codebuild:startBuild'.
5. Re-replay the seven check ids in trace_ids.
