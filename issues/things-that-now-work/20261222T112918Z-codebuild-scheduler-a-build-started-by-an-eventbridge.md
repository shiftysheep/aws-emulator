Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__scheduler.schedule-on-project-arn-starts-build-with-input-overrides
Issue-Key: codebuild__scheduler.schedule-on-project-arn-starts-build-with-input-overrides|run#24|AssertionError|assert initiator.split("/")[0] == invoker_name, (
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.scheduler#AWSChronosService
Issue-Commit: 4e8cdcf679b6c67eac73f30b66fdb60da2e6d9b5

# codebuild__scheduler: a build started by an EventBridge Scheduler schedule reports a synthetic initiator ('EMULATOR<hex>') instead of the schedule's execution role identity

> _Note: this issue was identified against the code base at commit `4e8cdcf679b6c67eac73f30b66fdb60da2e6d9b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
Cause 1 of 1: when an EventBridge Scheduler schedule whose Target.Arn is a CodeBuild project ARN fires, the build it starts is recorded with a fabricated initiator string rather than the identity that made the StartBuild call. The schedule fires, the Input's environmentVariablesOverride reaches the build and the build succeeds — only Build.initiator diverges.

AWS: Smithy: Build.initiator is documented as "The entity that started the build" — the pipeline's name for CodePipeline (e.g. codepipeline/my-demo-pipeline), "the user's name" for a user, CodeBuild-Jenkins-Plugin for the Jenkins plugin. Scheduler invokes a templated CodeBuild target by assuming the schedule's Target.RoleArn, so StartBuild arrives under that assumed-role identity and CodeBuild records initiator in the assumed-role form '<execution-role-name>/<session-name>' — its first path segment is the name of the role named by Target.RoleArn. Recorded behavior: the check asserts initiator.split("/")[0] == the schedule's execution-role name.

Emulator: BatchGetBuilds reports initiator = 'EMULATOR2E1AC0FA8528' — a fixed 'EMULATOR' prefix plus a hex suffix, bearing no relation to the caller. Replay output: AssertionError: the build's initiator is 'EMULATOR2E1AC0FA8528', expected the schedule's execution role. (The hex suffix is a per-run value; the defect is that the whole string is synthetic and carries no caller identity, not that one particular suffix appeared.)

Why: initiator is the only field on a build that records who started it, and clients use it for exactly that — attributing automated builds, filtering out schedule- or pipeline-driven runs from user-driven ones, and auditing which execution role drove a build. A caller reading initiator on the emulator gets a value it cannot map to any principal, so attribution and any filter keyed on the role name silently fails.

Fix: the StartBuild handler's build-record construction — initiator must be derived from the authenticated caller identity on the request (the assumed-role name/session for a role-based caller, the user name for a user, the pipeline name for CodePipeline), and the cross-service Scheduler target invoker must call StartBuild under the schedule's Target.RoleArn so that identity is present, instead of stamping a generated placeholder.

Traces: codebuild__scheduler.schedule-on-project-arn-starts-build-with-input-overrides, assertion at run():199 on Build.initiator.

## Evidence
Expected (AWS): after a one-time at() schedule with Target {Arn: <project ARN>, RoleArn: <execution role ARN>, Input: {"environmentVariablesOverride": [...]}} fires, BatchGetBuilds on the started build reports initiator whose first '/'-separated segment is the execution role's name.
Actual (emulator): initiator is 'EMULATOR2E1AC0FA8528' — a synthetic 'EMULATOR'+hex token with no caller identity in it. AssertionError: "the build's initiator is 'EMULATOR2E1AC0FA8528', expected the schedule's execution role". Everything else on the build matched: one build, the Input's RUN_MARK/EXPECTED_MARK overrides present, buildStatus SUCCEEDED, correct projectName.

## Steps to Reproduce
1. Create an IAM role trusting codebuild.amazonaws.com (the project's service role) and a source-less CodeBuild project using it.
2. Create a second IAM role trusting scheduler.amazonaws.com with codebuild:StartBuild on that project's ARN (the schedule's execution role).
3. CreateSchedule with ScheduleExpression at(<now+60s>), FlexibleTimeWindow Mode OFF, and Target {Arn: <project ARN>, RoleArn: <execution role ARN>, Input: json of {"environmentVariablesOverride":[{"name":"RUN_MARK",...},{"name":"EXPECTED_MARK",...}]}}.
4. Wait for the schedule to fire, then ListBuildsForProject + BatchGetBuilds. Observed: build.initiator = 'EMULATOR<hex>'; expected initiator whose first path segment is the execution role's name.
