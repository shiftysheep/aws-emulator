Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__codedeploy.deploy-stack-update-dropping-application-erases-its-deployment-records
Issue-Key: cloudformation__codedeploy.deploy-stack-update-dropping-application-erases-its-deployment-records|until_raises#35|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Commit: ebf7eb769b29483587fbc5c881961ef8144e24b9

# cloudformation__codedeploy: the stack update that drops a CodeDeploy application reaches no verdict — the scenario never settles inside the check budget

> _Note: this issue was identified against the code base at commit `ebf7eb769b29483587fbc5c881961ef8144e24b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Cause 1 of 1: the create-stack / deploy / update-stack-dropping-the-application lifecycle never settles, so the erasure of a dropped application's deployment records is never observable.

AWS: deleting a CodeDeploy application deletes its deployment groups and its deployment records with it (https://docs.aws.amazon.com/codedeploy/latest/userguide/applications-delete.html). So when a CloudFormation stack update removes the AWS::CodeDeploy::Application and AWS::CodeDeploy::DeploymentGroup resources, the stack reaches UPDATE_COMPLETE holding only the remaining resources, and every subsequent CodeDeploy read of the dropped names refuses: GetApplication, GetDeploymentGroup and ListDeployments all answer ApplicationDoesNotExistException with the message 'No application found for name: <applicationName>', and GetDeployment on the deployment that ran before the update answers DeploymentDoesNotExistException with 'The deployment <deploymentId> could not be found'. In those messages the fixed text is 'No application found for name: ' and 'The deployment ' / ' could not be found'; the variable parts are the application name from the request and the deployment id minted for that deployment — never one run's literal values. Smithy (codedeploy, services/service-com-amazonaws-codedeploy-codedeploy-20141006): GetDeployment models DeploymentDoesNotExistException (client, HTTP 400) and CreateDeployment models ApplicationDoesNotExistException (client, HTTP 400); the cascade of record erasure itself is documented behavior, not modeled, so it is recorded behavior only.

Emulator: the scenario reaches no verdict at all. The check is killed at its budget — 'Error: Check timed out after 60.0s' — before the post-update refusals are ever graded. The check's own waits (wait_stack at 300 s, _wait_deployment at 300 s, until_raises at 90 s) are all longer than the window it was given, so the report captures no emulator response body and no partial diagnosis: it is not pinned down whether the initial CREATE_COMPLETE, the Lambda AppSpecContent deployment reaching Succeeded, the UPDATE_COMPLETE, or the post-update refusal is what fails to arrive. What IS established is that this lifecycle produces no settled result inside the window, so the documented erasure cascade is unverified against the emulator.

Why: a client that removes a CodeDeploy application from a stack relies on the dropped application, its groups and its deployment history actually disappearing — an IaC teardown, a blue/green stack that recreates an application under the same name, or any audit that reads deployment history after a stack update. Against the emulator such an update never observably completes, so the client blocks, and whether stale deployment records keep answering after the application is gone cannot be determined.

Fix: the CloudFormation UpdateStack path for removal of AWS::CodeDeploy::Application / AWS::CodeDeploy::DeploymentGroup resources, together with the codedeploy state that must cascade with an application delete (its deployment groups and deployment records) and the GetApplication / GetDeploymentGroup / ListDeployments / GetDeployment handlers that must refuse the erased names afterwards. The non-settling lifecycle must first be made to reach a terminal stack status so the cascade is gradeable.

Related but not covering: 20261217T000136Z-cloudformation-codedeploy-resources-alias-updatepolicy-runs-no-deployment.md carries the other cloudformation__codedeploy failures; it does not carry this check's replay key and its causes are about alias UpdatePolicy deployments, paraphrased AlreadyExists reasons and in-place updates, not the delete cascade asserted here.

Traces: cloudformation__codedeploy.deploy-stack-update-dropping-application-erases-its-deployment-records.

## Evidence
Expected (AWS): the stack reaches CREATE_COMPLETE; a Lambda AppSpecContent deployment in the stack's application/group reaches Succeeded and is the single entry ListDeployments returns for that group; the update dropping the CodeDeploy resources reaches UPDATE_COMPLETE leaving only ['DeployRole'] in ListStackResources; and afterwards GetApplication, GetDeploymentGroup and ListDeployments answer ApplicationDoesNotExistException 'No application found for name: <applicationName>' while GetDeployment answers DeploymentDoesNotExistException 'The deployment <deploymentId> could not be found' (fixed text as quoted; the name and id are taken from the request and the emulator's own state).

Actual (emulator): no verdict — 'Error: Check timed out after 60.0s'. The check process is killed before any of the above is graded; the report captures no emulator response body for the call that fails to settle.

## Steps to Reproduce
1. Create a Lambda function with two published versions and an alias 'live'.
2. Create a CloudFormation stack (CAPABILITY_IAM) containing a deploy role, an AWS::CodeDeploy::Application and an AWS::CodeDeploy::DeploymentGroup for that function, and wait for CREATE_COMPLETE.
3. Call CreateDeployment on that application/group with an AppSpecContent revision shifting the alias from the first version to the second, and poll GetDeployment until it is Succeeded.
4. Confirm ListDeployments for the group returns exactly that deployment id and GetDeploymentGroup reads the group back.
5. Call UpdateStack with a template that keeps only the deploy role (dropping the application and deployment group) and wait for UPDATE_COMPLETE.
6. Observe the lifecycle never settles inside the check window, so the post-update refusals (ApplicationDoesNotExistException on GetApplication/GetDeploymentGroup/ListDeployments, DeploymentDoesNotExistException on GetDeployment) are never reached.
