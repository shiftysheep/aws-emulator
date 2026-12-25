Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ecr__imagebuilder.deploy-imagebuilder-container-recipe-unknown-repository-rejected-and-rolled-back
Issue-Key: cloudformation__ecr__imagebuilder.deploy-imagebuilder-container-recipe-unknown-repository-rejected-and-rolled-back|run#18|AssertionError|assert status == "ROLLBACK_COMPLETE", f"rejected stack ended {status!r}"
Issue-Finder-Service: com.amazonaws.imagebuilder#imagebuilder
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.imagebuilder#imagebuilder
Issue-Commit: ce6cb2bb590b8c4ee6d1dd0be79b9ee4e72ec6a6

# cloudformation__ecr__imagebuilder: a stack-created AWS::ImageBuilder::ContainerRecipe whose TargetRepository names a nonexistent ECR repository reaches CREATE_COMPLETE instead of rolling back

> _Note: this issue was identified against the code base at commit `ce6cb2bb590b8c4ee6d1dd0be79b9ee4e72ec6a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateContainerRecipe

## Description
This issue carries ONE net-new root cause (Cause 1 of 1), observed on the behavioral corpus simparity-behavioral-aws-v1 under the suite heading `### cloudformation__ecr__imagebuilder`. The check is marked neither ALREADY FILED nor OWNED, so nothing already filed carries its replay key.

=== Cause 1 of 1: CreateContainerRecipe never resolves targetRepository.repositoryName against ECR, so a container recipe naming a repository that does not exist is created and its CloudFormation stack succeeds instead of rolling back ===
Failing check: cloudformation__ecr__imagebuilder.deploy-imagebuilder-container-recipe-unknown-repository-rejected-and-rolled-back (group deploy, axis:rejection, cap:c1, plane:control)

AWS: Smithy (services/service-com-amazonaws-imagebuilder-imagebuilder/smithy-model/com-amazonaws-imagebuilder-imagebuilder.json) models CreateContainerRecipe as PUT /CreateContainerRecipe, success 200, with `targetRepository` @required (target TargetContainerRepository, members service and repositoryName). The model requires the member to be PRESENT but states nothing about whether the named repository exists, and ResourceNotFoundException is not bound to the operation, so this refusal's status, code and wording are recorded behavior only. The recording requires: when targetRepository names an ECR repository that does not exist in the account and Region, the create is refused with HTTP 404 and the message "The following required resource 'Repository' cannot be found: '<repositoryName>'." Through CloudFormation the AWS::ImageBuilder::ContainerRecipe resource therefore fails and the stack ends ROLLBACK_COMPLETE, with that resource's failure event carrying ResourceStatusReason `Resource handler returned message: "The following required resource 'Repository' cannot be found: '<repositoryName>'. (Service: Imagebuilder, Status Code: 404, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <uuid>, HandlerErrorCode: NotFound)`. Fixed text: "The following required resource '", "' cannot be found: '", "'. (Service: Imagebuilder, Status Code: 404, Request ID: ", ") (SDK Attempt Count: ", ")" and the HandlerErrorCode token NotFound. Variable parts: the resource label of the resource being resolved (Repository here), the repository name echoed from the request's TargetRepository.RepositoryName, and the per-run request id / attempt count. The recording also requires that the rejection NOT come from early template validation — the check asserts the stack has no validation rows and that the failure is the resource handler's.

Emulator: the bad stack reaches CREATE_COMPLETE. The container recipe whose TargetRepository.RepositoryName names a repository never created is accepted, the stack provisions, and no resource failure event or rollback is produced. Because the check aborts on the stack status, the handler-reason comparison and the rollback-absence reads (ListContainerRecipes and ListComponents filtered on the rejected names must both return []) are never reached and this replay says nothing about them. The positive control in the same check — the identical template whose TargetRepository is a Ref to the stack's own AWS::ECR::Repository — PASSED, including GetContainerRecipe reading back targetRepository {service: ECR, repositoryName: <the stack's repo>} and DescribeRepositories listing it, so recipe creation and the ECR cross-service read both work; only the existence check is absent.

Why: a client gets the opposite verdict for an unsatisfiable recipe. A deployment that points a container recipe at a misspelled or not-yet-created ECR repository is told the stack succeeded, leaving a recipe whose build target cannot exist; the failure surfaces only when an image build is attempted, or silently never. Any automation that distinguishes ROLLBACK_COMPLETE from CREATE_COMPLETE, or that reads the 404 'Repository' not-found reason out of the stack event to tell the operator WHICH repository is missing, behaves differently against real AWS.

Fix: the CreateContainerRecipe handler's validation in the imagebuilder service crate — targetRepository.repositoryName must be resolved against the ECR registry state for the account/Region and a miss must raise the 404 not-found refusal with the resource-labelled message above — and the CloudFormation AWS::ImageBuilder::ContainerRecipe resource handler, which must surface that refusal as the resource's failure with HandlerErrorCode NotFound so the stack rolls back.

Traces: cloudformation__ecr__imagebuilder.deploy-imagebuilder-container-recipe-unknown-repository-rejected-and-rolled-back (assertion at check line 269, `assert status == "ROLLBACK_COMPLETE"`; the validation-rows assertion, the handler-reason comparison and the two absence reads that follow are unreached).

## Evidence
One replay of suite simparity-behavioral-aws-v1 against the emulator built from this checkout: 111/138 passed (80.4%), 11 mismatched, 16 errored, 0 skipped, 0 unloadable, bootstrap_signal false — the emulator is serving. The heading `### cloudformation__ecr__imagebuilder` reports 1/2 (50%) passing with this one failure, which is marked neither ALREADY FILED nor OWNED.

[mismatch] cloudformation__ecr__imagebuilder.deploy-imagebuilder-container-recipe-unknown-repository-rejected-and-rolled-back
  File "check_cloudformation__ecr__imagebuilder_deploy_imagebuilder_container_recipe_unknown_repository_rejected_and_rolled_back.py", line 269, in run
    assert status == "ROLLBACK_COMPLETE", f"rejected stack ended {status!r}"
  AssertionError: rejected stack ended 'CREATE_COMPLETE'

Sequence: the check first deploys the POSITIVE CONTROL stack — AWS::ECR::Repository + AWS::ImageBuilder::Component + AWS::ImageBuilder::ContainerRecipe (ContainerType DOCKER, ParentImage amazonlinux:latest, TargetRepository {Service: ECR, RepositoryName: {"Ref": "Repo"}}) — and every control assertion PASSES (CREATE_COMPLETE, ListContainerRecipes returns exactly the Ref'd recipe ARN, GetContainerRecipe.targetRepository == {service: ECR, repositoryName: <the stack's repository>}, DescribeRepositories lists that repository). It then deploys the SAME template with exactly one property changed: TargetRepository.RepositoryName is a generated name no repository was ever created under.
  Expected (this recording): StackStatus ROLLBACK_COMPLETE, no early-validation rows, and the 'Recipe' resource failure event ResourceStatusReason = Resource handler returned message: "The following required resource 'Repository' cannot be found: '<the missing repository name>'. (Service: Imagebuilder, Status Code: 404, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <uuid>, HandlerErrorCode: NotFound)
  Observed: StackStatus CREATE_COMPLETE — the recipe naming the nonexistent repository was accepted.

The repository name inside the required message is echoed from the request (the check masks its own generated name to <name>); the request id and SDK attempt count are per-run values masked to <id>/<n> and are not part of the requirement. Only the one property differs between the control and the rejected stack, so the divergence is isolated to the targetRepository existence check.

## Steps to Reproduce
1. Build the emulator from this checkout and boot it; confirm it answers.
2. cloudformation CreateStack with a template containing AWS::ECR::Repository (RepositoryName <generated-repo>), AWS::ImageBuilder::Component (Name <generated-comp>, Platform Linux, Version 1.0.0, a valid ExecuteBash Data document) and AWS::ImageBuilder::ContainerRecipe (Name <generated-recipe>, Version 1.0.0, ContainerType DOCKER, ParentImage amazonlinux:latest, Components [{ComponentArn: {Ref: Component}}], DockerfileTemplateData a FROM {{{ imagebuilder:parentImage }}} document, TargetRepository {Service: ECR, RepositoryName: {Ref: Repo}}). Confirm CREATE_COMPLETE and that GetContainerRecipe reads back targetRepository {service: ECR, repositoryName: <generated-repo>} — this control already passes.
3. CreateStack the SAME template with one change: TargetRepository.RepositoryName is a generated name that names no ECR repository in the account/Region.
4. Poll DescribeStacks(StackName=<the returned StackId>) to a terminal status.
   Expected: ROLLBACK_COMPLETE, with the 'Recipe' resource failure event carrying the reason quoted in Evidence (HandlerErrorCode NotFound, inner Status Code 404).
   Observed: CREATE_COMPLETE.
5. Equivalently at the API level: imagebuilder CreateContainerRecipe(name=<generated>, semanticVersion="1.0.0", containerType="DOCKER", parentImage="amazonlinux:latest", clientToken=<uuid>, targetRepository={service:"ECR", repositoryName:"<a name no ECR repository uses>"}, ...). Expected HTTP 404 with message "The following required resource 'Repository' cannot be found: '<that name>'."; observed: accepted.
6. Re-replay cloudformation__ecr__imagebuilder.deploy-imagebuilder-container-recipe-unknown-repository-rejected-and-rolled-back; once the stack rolls back, the check continues to grade that the refusal came from the resource handler (no early-validation rows), the exact reason text, and that neither the rolled-back recipe nor the rolled-back component is listed by Image Builder — none of which this replay reached.
