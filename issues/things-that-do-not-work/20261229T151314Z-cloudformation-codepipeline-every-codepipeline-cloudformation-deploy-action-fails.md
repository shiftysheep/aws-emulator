Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__codepipeline.deploy-action-change-set-replace-deletes-and-recreates-the-named-change-set cloudformation__codepipeline.deploy-action-create-update-creates-absent-stack-then-updates-it-in-place cloudformation__codepipeline.deploy-action-create-update-on-rolled-back-stack-rejected-until-replace-on-failure
Issue-Key: cloudformation__codepipeline.deploy-action-change-set-replace-deletes-and-recreates-the-named-change-set|run#22|AssertionError|assert ended["status"] == "Succeeded", (
Issue-Key: cloudformation__codepipeline.deploy-action-create-update-creates-absent-stack-then-updates-it-in-place|run#37|AssertionError|assert ended["status"] == "Succeeded", (
Issue-Key: cloudformation__codepipeline.deploy-action-create-update-on-rolled-back-stack-rejected-until-replace-on-failure|run#28|AssertionError|assert code == "JobFailed", f"the failed action reports error code {code!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: e80e83a00c274f8919f6def5569d2212e133cb36

# cloudformation__codepipeline: every CodePipeline CloudFormation deploy action fails instead of succeeding

> _Note: this issue was identified against the code base at commit `e80e83a00c274f8919f6def5569d2212e133cb36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartPipelineExecution

## Description
Cause 1 of 1: CodePipeline's CloudFormation deploy action never succeeds — every pipeline execution that contains one ends 'Failed' with the action in state 'Failed'.
AWS: a CodePipeline stage action of category Deploy / provider CloudFormation runs the configured ActionMode against CloudFormation and ends 'Succeeded' when the stack or change set operation settles. CHANGE_SET_REPLACE deletes and recreates the named change set; CREATE_UPDATE creates an absent stack and then updates it in place; CREATE_UPDATE against a stack left in ROLLBACK_COMPLETE is refused until REPLACE_ON_FAILURE is used, and that refusal is reported on the action with CodePipeline's error code for a bad action configuration. Recorded behavior only for the exact error text.
Emulator: the first execution ends 'Failed' with the CloudFormation action ('Plan', 'Stack') in state 'Failed' in both the CHANGE_SET_REPLACE and CREATE_UPDATE flows, and in the rolled-back-stack flow the failed action reports error code 'ConfigurationError' rather than the outcome AWS reports — i.e. the action is failing for a reason of the emulator's own, not for the condition under test.
Why: no client can deploy CloudFormation through CodePipeline against this emulator: a correct pipeline reports a failed deployment, and the error code a client would branch on ('ConfigurationError') does not describe what happened.
Fix: the CodePipeline action executor for the CloudFormation deploy provider — the ActionMode dispatch (CHANGE_SET_REPLACE / CREATE_UPDATE / REPLACE_ON_FAILURE) and the action-outcome/error-code mapping it reports back onto the stage action.
Traces: all three failing check ids below; they are three modes of the one executor.

## Evidence
cloudformation__codepipeline.deploy-action-change-set-replace-deletes-and-recreates-the-named-change-set — AssertionError: first execution ended 'Failed'; Plan action 'Failed' (assert ended["status"] == "Succeeded").
cloudformation__codepipeline.deploy-action-create-update-creates-absent-stack-then-updates-it-in-place — AssertionError: first execution ended 'Failed'; Stack action 'Failed'.
cloudformation__codepipeline.deploy-action-create-update-on-rolled-back-stack-rejected-until-replace-on-failure — AssertionError: the failed action reports error code 'ConfigurationError'.

## Steps to Reproduce
Replay the behavioral suite and re-run the three check ids in trace_ids: create a pipeline with a Deploy stage whose action provider is CloudFormation (ActionMode CHANGE_SET_REPLACE, then CREATE_UPDATE), StartPipelineExecution, and poll GetPipelineState / ListActionExecutions for the execution and action status; then repeat CREATE_UPDATE against a stack left in ROLLBACK_COMPLETE and read the failed action's error code.
