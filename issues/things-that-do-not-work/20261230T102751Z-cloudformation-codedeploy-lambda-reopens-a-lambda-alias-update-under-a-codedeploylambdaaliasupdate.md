Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__codedeploy__lambda.deploy-lambda-alias-codedeploy-canary-update-shifts-ten-percent-then-completes cloudformation__codedeploy__lambda.deploy-lambda-alias-update-policy-missing-deployment-group-rolls-back-rejected
Issue-Key: cloudformation__codedeploy__lambda.deploy-lambda-alias-codedeploy-canary-update-shifts-ten-percent-then-completes|run#21|AssertionError|assert status == "UPDATE_IN_PROGRESS", f"stack reads {status!r} while the canary bakes"
Issue-Key: cloudformation__codedeploy__lambda.deploy-lambda-alias-update-policy-missing-deployment-group-rolls-back-rejected|run#14|AssertionError|assert status == "UPDATE_COMPLETE", f"control update ended {status!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.codedeploy#CodeDeploy_20141006 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: c5d1f2ebfb8c8fa146937414899dd58af3edf4fa

# REOPENS: a Lambda alias update under a CodeDeployLambdaAliasUpdate policy now fails the stack update — UPDATE_ROLLBACK_COMPLETE on the healthy control and UPDATE_ROLLBACK_FAILED during the canary bake (2 causes)

> _Note: this issue was identified against the code base at commit `c5d1f2ebfb8c8fa146937414899dd58af3edf4fa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
REOPENS 20261217T000136Z-cloudformation-codedeploy-resources-alias-updatepolicy-runs-no-deployment.md: its fix left the call refused. The CodeDeploy deployment is now created and the alias does pass through the weighted canary state, but the stack update that triggers it no longer completes — it fails and rolls back. (The open issue 20261217T000136Z-cloudformation-codedeploy-lambda-a-lambda-alias-updatepolicy-codedeploylambdaaliasupdate-neither-runs-a.md describes the older 'no deployment at all' behaviour and does not cover the refusal reported here: its replay keys are the earlier assertions, which now pass.)

This bundle has 2 net-new root causes. Both must be closed before submitting.

Cause 1 of 2 — an UpdateStack that changes the aliased FunctionVersion under UpdatePolicy CodeDeployLambdaAliasUpdate ends in a rollback instead of UPDATE_COMPLETE.
AWS: recorded behavior only. For AWS::Lambda::Alias with UpdatePolicy CodeDeployLambdaAliasUpdate, CloudFormation creates one CodeDeploy deployment (deployment id matching ^d-[A-Z0-9]{9}$) in the named application/deployment group, the alias is shifted by that deployment, and the stack reaches UPDATE_COMPLETE once the deployment status is Succeeded. The control leg of the second check — an UpdatePolicy naming the stack's own deployment group, i.e. a fully valid template — reaches UPDATE_COMPLETE with the alias settled on the new version and exactly one Succeeded deployment.
Emulator: that control update ends 'UPDATE_ROLLBACK_COMPLETE'; the alias update is treated as a failed resource update even though the deployment group it names exists in the same stack.
Why: every gradual-rollout template (SAM/CDK Lambda alias deployments) is unusable — a client that updates a function version through CodeDeploy sees its stack roll back and its new version withdrawn, with no way to tell a genuinely broken template from a healthy one.
Fix: the AWS::Lambda::Alias resource handler's UpdatePolicy path in the CloudFormation provisioner — the resource update must stay in progress while the CodeDeploy deployment runs and succeed when it reports Succeeded, instead of reporting failure to the stack engine.
Traces: cloudformation__codedeploy__lambda.deploy-lambda-alias-update-policy-missing-deployment-group-rolls-back-rejected (control leg), cloudformation__codedeploy__lambda.deploy-lambda-alias-codedeploy-canary-update-shifts-ten-percent-then-completes.

Cause 2 of 2 — the rollback of that failed alias update itself fails, leaving the stack in UPDATE_ROLLBACK_FAILED.
AWS: recorded behavior only. While the canary is baking, DescribeStacks reports the stack as UPDATE_IN_PROGRESS; after the bake it reports UPDATE_COMPLETE. A rollback, if one were needed, restores the previous alias and reaches UPDATE_ROLLBACK_COMPLETE.
Emulator: during the canary bake — after the alias has already been observed in its weighted state ('1', {'2': 0.1}) and one deployment id exists — DescribeStacks reports 'UPDATE_ROLLBACK_FAILED'. The stack is left in a terminal state from which no further UpdateStack is accepted, so even the retry path is closed.
Why: UPDATE_ROLLBACK_FAILED requires operator intervention on real AWS (ContinueUpdateRollback); a client whose healthy deployment lands there must delete and recreate the stack, and the resources the rollback could not restore are left behind.
Fix: same component as cause 1, plus the stack engine's rollback of an AWS::Lambda::Alias whose UpdatePolicy deployment is still in flight — the in-flight deployment must be waited on or stopped, not left to fail the rollback.
Traces: cloudformation__codedeploy__lambda.deploy-lambda-alias-codedeploy-canary-update-shifts-ten-percent-then-completes.

## Evidence
Replayed the behavioral suite against the booted emulator: service cloudformation__codedeploy__lambda 0/2, both failures unowned by any open issue's replay key.

Cause 1: [mismatch] cloudformation__codedeploy__lambda.deploy-lambda-alias-update-policy-missing-deployment-group-rolls-back-rejected — AssertionError: control update ended 'UPDATE_ROLLBACK_COMPLETE' (assert status == "UPDATE_COMPLETE", f"control update ended {status!r}"). The control stack's UpdatePolicy names {"Ref": "Group"}, the deployment group created by the same stack.

Cause 2: [mismatch] cloudformation__codedeploy__lambda.deploy-lambda-alias-codedeploy-canary-update-shifts-ten-percent-then-completes — AssertionError: stack reads 'UPDATE_ROLLBACK_FAILED' while the canary bakes (assert status == "UPDATE_IN_PROGRESS"). The preceding assertions passed: the alias read ('1', {'2': 0.1}) and exactly one deployment id matching ^d-[A-Z0-9]{9}$ existed, so the deployment is created and the shift happens — only the stack's own status diverges.

## Steps to Reproduce
1. Boot the emulator; point cloudformation, codedeploy and lambda SDK clients at it.
2. CreateStack with a Lambda function, an AWS::Lambda::Alias carrying UpdatePolicy CodeDeployLambdaAliasUpdate (ApplicationName/DeploymentGroupName referencing an AWS::CodeDeploy::Application and ::DeploymentGroup in the same stack, deployment config CodeDeployDefault.LambdaCanary10Percent5Minutes), Capabilities=[CAPABILITY_IAM]; wait for CREATE_COMPLETE.
3. UpdateStack so the alias's FunctionVersion changes. Poll GetAlias until RoutingConfig.AdditionalVersionWeights is non-empty, then call DescribeStacks: expect UPDATE_IN_PROGRESS, observe UPDATE_ROLLBACK_FAILED (cause 2).
4. Repeat with deployment config CodeDeployDefault.LambdaAllAtOnce and the UpdatePolicy naming the stack's own group; wait for a terminal status: expect UPDATE_COMPLETE with one Succeeded deployment, observe UPDATE_ROLLBACK_COMPLETE (cause 1).
5. Re-replay the checks in trace_ids.
