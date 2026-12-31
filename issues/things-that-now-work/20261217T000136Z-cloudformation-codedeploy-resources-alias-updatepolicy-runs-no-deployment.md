Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__codedeploy.deploy-cfn-alias-version-change-runs-codedeploy-deployment cloudformation__codedeploy.deploy-cfn-alias-canary-shifts-ten-percent-then-rest cloudformation__codedeploy.deploy-cfn-alias-update-rejected-by-failing-before-traffic-hook cloudformation__codedeploy.deploy-cfn-codedeploy-application-rename-onto-taken-name-rejected cloudformation__codedeploy.deploy-stack-update-renaming-application-onto-taken-name-rejected cloudformation__codedeploy.deploy-cfn-codedeploy-application-rename-replaces-and-tag-change-updates-in-place cloudformation__codedeploy.deploy-codedeploy-deployment-group-unchanged-template-update-rejected cloudformation__codedeploy.deploy-codedeploy-deployment-groups-ec2-tag-set-and-tag-filters-read-back cloudformation__codedeploy.deploy-stack-duplicate-deployment-group-name-fails-name-validation-rejected
Issue-Key: cloudformation__codedeploy.deploy-cfn-alias-version-change-runs-codedeploy-deployment|run#23|AssertionError|assert len(deployments) == 1, f"the update ran {len(deployments)} deployment(s): expected one"
Issue-Key: cloudformation__codedeploy.deploy-cfn-alias-canary-shifts-ten-percent-then-rest|run#18|AssertionError|assert got == want, f"during the canary the alias reads {got!r}, expected {want!r}"
Issue-Key: cloudformation__codedeploy.deploy-cfn-alias-update-rejected-by-failing-before-traffic-hook|run#17|AssertionError|assert len(first) == 1, f"healthy release ran {len(first)} deployment(s), expected one"
Issue-Key: cloudformation__codedeploy.deploy-cfn-codedeploy-application-rename-onto-taken-name-rejected|run#23|AssertionError|assert reason.startswith(head) and reason.endswith(tail), f"UPDATE_FAILED reason {reason!r}"
Issue-Key: cloudformation__codedeploy.deploy-stack-update-renaming-application-onto-taken-name-rejected|run#22|AssertionError|assert got == want, f"handler reason {got!r}, expected {want!r}"
Issue-Key: cloudformation__codedeploy.deploy-cfn-codedeploy-application-rename-replaces-and-tag-change-updates-in-place|run#17|AssertionError|assert status == "UPDATE_COMPLETE", f"tag update ended {status!r}"
Issue-Key: cloudformation__codedeploy.deploy-codedeploy-deployment-group-unchanged-template-update-rejected|run#20|AssertionError|assert status == "UPDATE_COMPLETE", f"filter update ended {status!r}"
Issue-Key: cloudformation__codedeploy.deploy-codedeploy-deployment-groups-ec2-tag-set-and-tag-filters-read-back|run#9|AssertionError|assert status == "CREATE_COMPLETE", f"stack ended {status!r}: {decisive_rows(events)!r}"
Issue-Key: cloudformation__codedeploy.deploy-stack-duplicate-deployment-group-name-fails-name-validation-rejected|run#16|AssertionError|assert rows == want_rows, f"validation rows {rows!r}, expected {want_rows!r}"
Issue-Finder-Service: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Commit: e6bdf7bc09e99b7ec9f685bb2db162498aca3371

# CloudFormation CodeDeploy resources: alias UpdatePolicy runs no deployment, AlreadyExists reasons are paraphrased, in-place updates roll back, Ec2TagSet fails to create, and name-conflict validation rows are missing (5 causes)

> _Note: this issue was identified against the code base at commit `e6bdf7bc09e99b7ec9f685bb2db162498aca3371`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
This bundle has 5 net-new root causes in the CloudFormation handling of CodeDeploy resources. All five must be closed before submitting.

Cause 1 of 5 — an AWS::Lambda::Alias with an UpdatePolicy CodeDeployLambdaAliasUpdate runs no CodeDeploy deployment on stack update; the alias is moved straight to the new version.
AWS: recorded behavior (CloudFormation UpdatePolicy CodeDeployLambdaAliasUpdate, which names an application and deployment group). When the alias's FunctionVersion changes, CloudFormation creates a CodeDeploy deployment in the named group; ListDeployments for that application/group grows by exactly one, the configured canary shifts traffic (during the canary GetAlias reads the OLD version with RoutingConfig.AdditionalVersionWeights = {<new version>: <canary fraction>}), and the stack only reaches UPDATE_COMPLETE after that deployment succeeds. A BeforeAllowTraffic hook that reports Failed makes the deployment fail, which fails the resource update and rolls the stack back.
Emulator: the stack update completes with the alias already pointing at the new version and no routing weights at all (read ('2', None) where AWS reads ('1', {'AdditionalVersionWeights': {'2': 0.1}})), and ListDeployments shows zero deployments for the group ('the update ran 0 deployment(s): expected one', 'healthy release ran 0 deployment(s), expected one').
Why: any serverless deployment pipeline that relies on CloudFormation handing the traffic shift to CodeDeploy gets an instantaneous, unguarded cut-over; hook gates and rollback-on-failure never run, so a client cannot test its canary or its pre-traffic validation at all.
Fix: the AWS::Lambda::Alias resource handler's UpdatePolicy support in the cloudformation service — create and await the CodeDeploy deployment instead of updating the alias directly.
Traces: cloudformation__codedeploy.deploy-cfn-alias-version-change-runs-codedeploy-deployment, cloudformation__codedeploy.deploy-cfn-alias-canary-shifts-ten-percent-then-rest, cloudformation__codedeploy.deploy-cfn-alias-update-rejected-by-failing-before-traffic-hook.

Cause 2 of 5 — the AlreadyExists handler reason for a CodeDeploy resource is the emulator's own sentence.
AWS: recorded behavior. When a stack operation tries to create a CodeDeploy resource whose name is taken, the resource row's ResourceStatusReason is `Resource handler returned message: "Resource of type '<AWS::CodeDeploy::Application|AWS::CodeDeploy::DeploymentGroup>' with identifier '<identifier>' already exists." (RequestToken: <uuid>, HandlerErrorCode: AlreadyExists)` — the fixed text is the `Resource handler returned message: "Resource of type '...' with identifier '...' already exists." (RequestToken: ..., HandlerErrorCode: AlreadyExists)` frame; the interpolated parts are the resource type, the resource's identifier (the application name, or `<applicationName>|<deploymentGroupName>` for a deployment group) and the per-request token.
Emulator: `Resource handler returned message: "<name> already exists." (RequestToken: <uuid>, HandlerErrorCode: AlreadyExists)` — the inner sentence drops the resource type and the 'Resource of type ... with identifier ...' wording. HandlerErrorCode and the surrounding frame are right.
Why: a client or pipeline that matches CloudFormation's documented handler reasons (or reports which resource type collided) cannot parse the emulator's reason, and the reason no longer identifies the type that conflicted.
Fix: the CodeDeploy resource handlers' AlreadyExists error text in the cloudformation service.
Traces: cloudformation__codedeploy.deploy-cfn-codedeploy-application-rename-onto-taken-name-rejected, cloudformation__codedeploy.deploy-stack-update-renaming-application-onto-taken-name-rejected.

Cause 3 of 5 — an in-place UPDATE of a CodeDeploy resource fails and rolls the stack back.
AWS: recorded behavior. A mutable-property-only change updates the resource in place and the stack reaches UPDATE_COMPLETE: changing only the Tags of an AWS::CodeDeploy::Application keeps its applicationId and the new tag value is readable through ListTagsForResource; changing only Ec2TagFilters on an AWS::CodeDeploy::DeploymentGroup leaves the group in place with the new filter readable through GetDeploymentGroup.
Emulator: both updates end UPDATE_ROLLBACK_COMPLETE — the update handler for these resources fails.
Why: no CodeDeploy resource managed by CloudFormation can be edited; every tag or filter change rolls the stack back, so a client's steady-state stack updates fail.
Fix: the update path of the AWS::CodeDeploy::Application and AWS::CodeDeploy::DeploymentGroup resource handlers.
Traces: cloudformation__codedeploy.deploy-cfn-codedeploy-application-rename-replaces-and-tag-change-updates-in-place, cloudformation__codedeploy.deploy-codedeploy-deployment-group-unchanged-template-update-rejected.

Cause 4 of 5 — an AWS::CodeDeploy::DeploymentGroup declaring Ec2TagSet cannot be created.
AWS: recorded behavior, consistent with Smithy CreateDeploymentGroup.ec2TagSet -> EC2TagSet. A deployment group whose template declares Ec2TagSet reaches CREATE_COMPLETE and reads back from CodeDeploy as ec2TagSet = {ec2TagSetList: [[{Key, Value, Type}]]} with ec2TagFilters absent, alongside a sibling group declaring Ec2TagFilters which reads back as ec2TagFilters with ec2TagSet absent.
Emulator: the Ec2TagSet resource goes CREATE_FAILED and the whole stack ends ROLLBACK_COMPLETE (the sibling Ec2TagFilters group creates fine), so the read-back is never reached.
Why: templates that select instances by tag groups cannot be deployed at all.
Fix: the AWS::CodeDeploy::DeploymentGroup resource handler's Ec2TagSet property mapping onto CreateDeploymentGroup.
Traces: cloudformation__codedeploy.deploy-codedeploy-deployment-groups-ec2-tag-set-and-tag-filters-read-back.

Cause 5 of 5 — a stack refused for a duplicate deployment-group name reports no name-conflict validation row.
AWS: recorded behavior. A stack declaring an AWS::CodeDeploy::DeploymentGroup whose name its application already holds fails CloudFormation's pre-provisioning name validation: the stack ends ROLLBACK_COMPLETE, nothing is provisioned, and the stack's validation rows contain exactly one entry for that logical resource with type NAME_CONFLICT_VALIDATION, status FAILED, FailureMode FAIL, the description `Resource of type 'AWS::CodeDeploy::DeploymentGroup' with identifier '<applicationName>|<deploymentGroupName>' already exists.` and the resource path `/Resources/<LogicalId>` (the identifier joins the two names with '|'; the logical id and path come from the template).
Emulator: the validation-row list is empty — the conflict is reported through no validation row at all.
Why: a client that reads the stack's validation results to learn why a deployment was refused before provisioning sees nothing, and cannot distinguish a name conflict from any other rollback.
Fix: the name-validation stage of the cloudformation service for CodeDeploy deployment groups (emit the NAME_CONFLICT_VALIDATION row).
Traces: cloudformation__codedeploy.deploy-stack-duplicate-deployment-group-name-fails-name-validation-rejected.

## Evidence
Replayed the behavioral suite against the booted emulator: service cloudformation__codedeploy 1/11.

Cause 1: AssertionError "during the canary the alias reads ('2', None), expected ('1', {'AdditionalVersionWeights': {'2': 0.1}})"; AssertionError 'the update ran 0 deployment(s): expected one'; AssertionError 'healthy release ran 0 deployment(s), expected one'.

Cause 2: AssertionError: UPDATE_FAILED reason 'Resource handler returned message: "<name> already exists." (RequestToken: <uuid>, HandlerErrorCode: AlreadyExists)' where the expected head is 'Resource handler returned message: "Resource of type \'AWS::CodeDeploy::Application\' with identifier \'<name>\' already exists." (RequestToken: '; and AssertionError: handler reason ('<name> already exists.', 'AlreadyExists'), expected ("Resource of type 'AWS::CodeDeploy::Application' with identifier '<name>' already exists.", 'AlreadyExists').

Cause 3: AssertionError "tag update ended 'UPDATE_ROLLBACK_COMPLETE'" (expected UPDATE_COMPLETE); AssertionError "filter update ended 'UPDATE_ROLLBACK_COMPLETE'" (expected UPDATE_COMPLETE).

Cause 4: AssertionError "stack ended 'ROLLBACK_COMPLETE': [('App','CREATE_COMPLETE'), ('Role','CREATE_COMPLETE'), ('SetGroup','CREATE_FAILED'), ('FilterGroup','CREATE_COMPLETE'), ...]" — expected CREATE_COMPLETE for all four resources.

Cause 5: AssertionError: validation rows [], expected [('Claim', 'NAME_CONFLICT_VALIDATION', 'FAILED', 'FAIL', "Resource of type 'AWS::CodeDeploy::DeploymentGroup' with identifier '<name>|<name>' already exists.", '/Resources/Claim')].

## Steps to Reproduce
1. Boot the emulator and point an AWS SDK cloudformation + codedeploy client at it.
2. Cause 1: deploy a stack with a Lambda function, an AWS::Lambda::Alias carrying UpdatePolicy CodeDeployLambdaAliasUpdate (application + deployment group, canary config), then update the stack so the alias's version changes. Expect exactly one new CodeDeploy deployment for that group and, during the canary, GetAlias = old version + AdditionalVersionWeights {new: 0.1}; observe zero deployments and the alias already on the new version.
3. Cause 2: create an application 'other' outside the stack, then update a stack whose AWS::CodeDeploy::Application renames onto 'other'. Expect the UPDATE_FAILED reason frame quoted above; observe the shortened '<name> already exists.' sentence.
4. Cause 3: update a stack changing only the Tags of its AWS::CodeDeploy::Application, and another changing only Ec2TagFilters of its AWS::CodeDeploy::DeploymentGroup. Expect UPDATE_COMPLETE; observe UPDATE_ROLLBACK_COMPLETE.
5. Cause 4: create a stack with two deployment groups, one declaring Ec2TagSet and one Ec2TagFilters. Expect CREATE_COMPLETE and the documented read-back; observe CREATE_FAILED on the Ec2TagSet group and ROLLBACK_COMPLETE.
6. Cause 5: with one stack owning application+group, create a second stack declaring the same deployment group name. Expect ROLLBACK_COMPLETE plus one NAME_CONFLICT_VALIDATION validation row; observe no validation rows.
7. Re-replay the checks in trace_ids.
