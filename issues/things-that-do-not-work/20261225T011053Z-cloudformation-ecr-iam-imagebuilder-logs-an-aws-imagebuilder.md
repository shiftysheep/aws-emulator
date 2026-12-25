Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ecr__iam__imagebuilder__logs.deploy-imagebuilder-image-pipeline-with-both-recipe-arns-rejected-and-rolled-back
Issue-Key: cloudformation__ecr__iam__imagebuilder__logs.deploy-imagebuilder-image-pipeline-with-both-recipe-arns-rejected-and-rolled-back|run#16|AssertionError|assert got == _REJECTED, f"handler reason {got!r}, expected {_REJECTED!r}"
Issue-Finder-Service: com.amazonaws.imagebuilder#imagebuilder
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.imagebuilder#imagebuilder
Issue-Commit: ce6cb2bb590b8c4ee6d1dd0be79b9ee4e72ec6a6

# cloudformation__ecr__iam__imagebuilder__logs: an AWS::ImageBuilder::ImagePipeline declaring BOTH recipe ARNs is refused by the Image Builder API instead of by CloudFormation resource-schema model validation, so the stack event carries the wrong reason

> _Note: this issue was identified against the code base at commit `ce6cb2bb590b8c4ee6d1dd0be79b9ee4e72ec6a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateImagePipeline

## Description
This issue carries ONE net-new root cause (Cause 1 of 1), observed on the behavioral corpus simparity-behavioral-aws-v1 under the suite heading `### cloudformation__ecr__iam__imagebuilder__logs`. The check is marked neither ALREADY FILED nor OWNED, so nothing already filed carries its replay key.

=== Cause 1 of 1: CloudFormation does not apply the AWS::ImageBuilder::ImagePipeline resource schema's mutually-exclusive recipe-ARN constraint, so the resource fails with the Image Builder service's own sentence rather than the registry's model-validation reason ===
Failing check: cloudformation__ecr__iam__imagebuilder__logs.deploy-imagebuilder-image-pipeline-with-both-recipe-arns-rejected-and-rolled-back (group deploy, axis:rejection, cap:c1, plane:control)

AWS: Smithy (services/service-com-amazonaws-imagebuilder-imagebuilder/smithy-model/com-amazonaws-imagebuilder-imagebuilder.json) models CreateImagePipeline as PUT /CreateImagePipeline, success 200, with imageRecipeArn and containerRecipeArn BOTH optional and infrastructureConfigurationArn @required; the model does not express that the two recipe ARNs are mutually exclusive, and InvalidParameterCombinationException is not among the operation's bound errors, so the requirement here is recorded behavior only. The recording requires: a CloudFormation template whose AWS::ImageBuilder::ImagePipeline declares BOTH ImageRecipeArn and ContainerRecipeArn is rejected by the RESOURCE-SCHEMA model validation the CloudFormation registry handler performs before it ever calls Image Builder — the stack ends ROLLBACK_COMPLETE (this part the emulator already gets right) and the pipeline resource's failure event carries ResourceStatusReason `Resource handler returned message: "Model validation failed (#: #: only 1 subschema matches out of 2)\n#: #: 2 subschemas matched instead of one (#)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)`. That message is wholly FIXED text — it is the JSON-schema validator's report of the resource schema's oneOf over the two recipe-ARN properties and interpolates nothing from the request; its only per-run element is the RequestToken in the surrounding envelope. The HandlerErrorCode is InvalidRequest.

Emulator: the stack does roll back to ROLLBACK_COMPLETE and the HandlerErrorCode is correct (InvalidRequest), but the reason message is "The value supplied for parameter 'imageRecipeArn' and 'containerRecipeArn' is not valid. You must specify either imageRecipeArn or containerRecipeArn." — the Image Builder data-plane refusal sentence, meaning the request was passed through to CreateImagePipeline and rejected there instead of being stopped by the resource schema's oneOf. Note it also carries no `(Service: Imagebuilder, Status Code: ..., Request ID: ...) (SDK Attempt Count: ...)` trailer, which is consistent with the reason being authored locally rather than wrapped from an SDK exception.

Why: an error message is a requirement. An operator or deployment tool reading the stack event cannot tell that the template itself violated the resource schema — AWS's reason identifies a template/model defect (fix the template) whereas the emulator's identifies a service-side parameter rejection (retry, check permissions, check the recipes). Tooling that classifies stack failures by reason text, or that re-validates templates against the published resource schemas before submitting, is developed against wording real CloudFormation never emits for this class; and a template that AWS refuses at schema-validation time is here carried all the way to a service call, so the two systems fail at different stages.

Fix: the CloudFormation registry-handler path for AWS::ImageBuilder::ImagePipeline — the resource's schema (including its oneOf over ImageRecipeArn / ContainerRecipeArn) must be model-validated before the create is dispatched, and a validation failure must be reported with the validator's "Model validation failed (...)" reason under HandlerErrorCode InvalidRequest. The Image Builder-side mutual-exclusion refusal itself is correct for direct API callers and should stay; it is the CloudFormation call site that must not reach it.

Traces: cloudformation__ecr__iam__imagebuilder__logs.deploy-imagebuilder-image-pipeline-with-both-recipe-arns-rejected-and-rolled-back (assertion at check line 377, `assert got == _REJECTED`; the preceding ROLLBACK_COMPLETE assertion passes).

## Evidence
One replay of suite simparity-behavioral-aws-v1 against the emulator built from this checkout: 111/138 passed (80.4%), 11 mismatched, 16 errored, 0 skipped, 0 unloadable, bootstrap_signal false — the emulator is serving. The heading `### cloudformation__ecr__iam__imagebuilder__logs` reports 1/2 (50%) passing with this one failure, marked neither ALREADY FILED nor OWNED.

[mismatch] cloudformation__ecr__iam__imagebuilder__logs.deploy-imagebuilder-image-pipeline-with-both-recipe-arns-rejected-and-rolled-back
  File "check_cloudformation__ecr__iam__imagebuilder__logs_deploy_imagebuilder_image_pipeline_with_both_recipe_arns_rejected_and_rolled_back.py", line 377, in run
    assert got == _REJECTED, f"handler reason {got!r}, expected {_REJECTED!r}"
  AssertionError: handler reason ("The value supplied for parameter 'imageRecipeArn' and 'containerRecipeArn' is not valid. You must specify either imageRecipeArn or containerRecipeArn.", 'InvalidRequest'), expected ('Model validation failed (#: #: only 1 subschema matches out of 2)\n#: #: 2 subschemas matched instead of one (#)', 'InvalidRequest')

The check extracts (message, HandlerErrorCode) from the failed resource's ResourceStatusReason with the regex ^Resource handler returned message: "(?P<message>.*)" \(RequestToken: [0-9a-f-]+, HandlerErrorCode: (?P<code>[A-Za-z]+)\)$ — that regex MATCHED, so the envelope and the RequestToken format are correct, and the HandlerErrorCode (InvalidRequest) is correct. The stack status assertion (ROLLBACK_COMPLETE) also passed. The sole divergence is the inner message.

Required message: the fixed validator report 'Model validation failed (#: #: only 1 subschema matches out of 2)\n#: #: 2 subschemas matched instead of one (#)' — no variable parts at all; the '#' tokens are JSON-pointer roots emitted by the schema validator, not per-run values.
Served message: 'The value supplied for parameter \'imageRecipeArn\' and \'containerRecipeArn\' is not valid. You must specify either imageRecipeArn or containerRecipeArn.' — fixed text "The value supplied for parameter '", "' and '", "' is not valid. You must specify either imageRecipeArn or containerRecipeArn." with the two member names as its variable parts. It is the Image Builder API's own refusal, which is evidence the create reached the service instead of being stopped by resource-schema validation.

## Steps to Reproduce
1. Build the emulator from this checkout and boot it; confirm it answers.
2. cloudformation CreateStack with a template that builds the prerequisites (an ECR repository, an IAM role + instance profile, a CloudWatch Logs group, an AWS::ImageBuilder::Component, an AWS::ImageBuilder::ImageRecipe, an AWS::ImageBuilder::ContainerRecipe and an AWS::ImageBuilder::InfrastructureConfiguration) and one AWS::ImageBuilder::ImagePipeline whose Properties set BOTH ImageRecipeArn (Ref to the image recipe) and ContainerRecipeArn (Ref to the container recipe) alongside InfrastructureConfigurationArn.
3. Poll DescribeStacks(StackName=<the returned StackId>) to a terminal status and confirm ROLLBACK_COMPLETE (this already holds).
4. DescribeStackEvents for that StackId and read the pipeline resource's ResourceStatusReason.
   Expected (this recording): Resource handler returned message: "Model validation failed (#: #: only 1 subschema matches out of 2)\n#: #: 2 subschemas matched instead of one (#)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)
   Observed: Resource handler returned message: "The value supplied for parameter 'imageRecipeArn' and 'containerRecipeArn' is not valid. You must specify either imageRecipeArn or containerRecipeArn." (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)
5. Confirm the direct Image Builder refusal is NOT changed: imagebuilder CreateImagePipeline with both imageRecipeArn and containerRecipeArn must keep its own parameter sentence for direct API callers; only the CloudFormation path must stop earlier, at resource-schema model validation.
6. Re-replay cloudformation__ecr__iam__imagebuilder__logs.deploy-imagebuilder-image-pipeline-with-both-recipe-arns-rejected-and-rolled-back and confirm it passes, including the rollback-absence reads that follow the reason assertion.
