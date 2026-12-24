Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.build-assets-under-another-policy-arn-rejected bedrock.cancelled-build-policy-definition-asset-rejected bedrock.source-document-asset-without-asset-id-rejected
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock.build-assets-under-another-policy-arn-rejected|run#16|AssertionError|assert message.startswith(head) and message.endswith(tail), (
Issue-Key: bedrock.cancelled-build-policy-definition-asset-rejected|run#15|AssertionError|assert code == "ValidationException" and message.startswith(_REFUSED_PREFIX) and message.endswith(tail), (
Issue-Key: bedrock.source-document-asset-without-asset-id-rejected|run#19|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 39b910122afa2953d0f7d004d1fce4a35f8a6161

# Bedrock GetAutomatedReasoningPolicyBuildWorkflowResultAssets refuses with the wrong error class and non-AWS messages (3 causes)

> _Note: this issue was identified against the code base at commit `39b910122afa2953d0f7d004d1fce4a35f8a6161`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAutomatedReasoningPolicyBuildWorkflowResultAssets

## Description
Three net-new root causes in the Bedrock automated-reasoning build-workflow result-asset read. All three must be closed before submitting. The open issue 20261216T195316Z-bedrock-automated-reasoning-policies-build-workflow-validation-progression.md covers StartAutomatedReasoningPolicyBuildWorkflow validation, build progression, policyArn parsing and delete semantics; none of its causes covers the result-asset read refusals below, so they are filed here.

Cause 1 of 3: result assets requested under a policy that did not run the build are refused with a constant message that names neither the policy nor the workflow.
AWS: the read is scoped to the policy in the URI, so a buildWorkflowId belonging to another policy is ResourceNotFoundException, HTTP 404 (Smithy: GetAutomatedReasoningPolicyBuildWorkflowResultAssets errors include ResourceNotFoundException @httpError 404; policyArn and buildWorkflowId are both required @httpLabel members). The message is "Workflow execution not found for policy <policyArn> and execution ID <buildWorkflowId>" - the fixed text is "Workflow execution not found for policy " and " and execution ID "; the variable parts are the policyArn and the buildWorkflowId taken verbatim from the request (the ARN echoed is the one asked for, not the owning policy's).
Emulator: ResourceNotFoundException with the constant message 'Build WorkflowExecution not found' - no policy ARN, no execution id, and wording that is not AWS's for this operation.
Why: a client cannot tell from the refusal which policy/workflow pair was rejected, so it cannot distinguish "wrong policy" from "workflow gone" and cannot log or retry against the right scope.
Fix: the not-found error text of the GetAutomatedReasoningPolicyBuildWorkflowResultAssets handler (format the message from the request's policyArn and buildWorkflowId).
Traces: bedrock.build-assets-under-another-policy-arn-rejected

Cause 2 of 3: the asset read of a CANCELLED build is refused as not-found instead of as a status violation.
AWS: assets exist only for a build that completed; asking for an asset of a build in a non-serving terminal status is a request-validation failure, ValidationException, HTTP 400 (Smithy: ValidationException @httpError 400 is a modelled error of this operation), with the message "Workflow execution status <status> does not allow retrieving asset <assetType>. Policy: <policyArn>, execution ID: <buildWorkflowId>" - fixed text "Workflow execution status ", " does not allow retrieving asset ", ". Policy: ", ", execution ID: "; the variable parts are the build's current status (CANCELLED) from state, the assetType from the request (POLICY_DEFINITION), and the policyArn and buildWorkflowId from the request.
Emulator: ResourceNotFoundException, HTTP 404, message 'No assets found'.
Why: the client is told the resource does not exist when the workflow does exist and merely never produced assets, so retry/branching logic on 404 vs 400 is wrong and the cancelled-build case is indistinguishable from a bad id.
Fix: the asset lookup in the GetAutomatedReasoningPolicyBuildWorkflowResultAssets handler - gate on the workflow's terminal status before the asset lookup and raise ValidationException.
Traces: bedrock.cancelled-build-policy-definition-asset-rejected

Cause 3 of 3: the missing-assetId refusal uses emulator wording.
AWS: assetId is an optional @httpQuery member in the model, but a SOURCE_DOCUMENT read requires it, and the request is refused with ValidationException, HTTP 400 and the message "Invalid request. assetId must be specified for SOURCE_DOCUMENT asset type." - entirely fixed text, no variable parts.
Emulator: ValidationException with 'assetId is required when retrieving SOURCE_DOCUMENT assets.'
Why: the error code is right but the message is not AWS's, so clients and tooling that match on the refusal text do not recognise it.
Fix: the SOURCE_DOCUMENT branch of the GetAutomatedReasoningPolicyBuildWorkflowResultAssets handler's validation message.
Traces: bedrock.source-document-asset-without-asset-id-rejected

## Evidence
Cause 1: reading assetType=QUALITY_REPORT for a workflow started under policy A through policy B's ARN raised ResourceNotFoundException 'Build WorkflowExecution not found'; expected a message starting 'Workflow execution not found for policy ' and ending ' and execution ID <buildWorkflowId>', with the asked-for policy ARN in between (check assertion: "refusal message 'Build WorkflowExecution not found' does not name the policy asked for and the workflow id").
Cause 2: POLICY_DEFINITION of a build whose status is CANCELLED was refused with ('ResourceNotFoundException', 'No assets found'); expected ValidationException whose message starts 'Workflow execution status CANCELLED does not allow retrieving asset POLICY_DEFINITION. Policy: ' and ends ', execution ID: <buildWorkflowId>'. The same policy's COMPLETED import build still served its POLICY_DEFINITION, so the workflow record exists.
Cause 3: SOURCE_DOCUMENT with no assetId answered ('ValidationException', 'assetId is required when retrieving SOURCE_DOCUMENT assets.'); expected ('ValidationException', 'Invalid request. assetId must be specified for SOURCE_DOCUMENT asset type.').

## Steps to Reproduce
Cause 1: CreateAutomatedReasoningPolicy twice (owner, other); StartAutomatedReasoningPolicyBuildWorkflow(policyArn=owner, buildWorkflowType=IMPORT_POLICY, sourceContent.policyDefinition=<any valid definition>); wait for COMPLETED; then GetAutomatedReasoningPolicyBuildWorkflowResultAssets(policyArn=other, buildWorkflowId=<the owner's id>, assetType=QUALITY_REPORT) and inspect the refusal message.
Cause 2: on one policy, start an INGEST_CONTENT build and CancelAutomatedReasoningPolicyBuildWorkflow it before it finishes so it settles CANCELLED; then GetAutomatedReasoningPolicyBuildWorkflowResultAssets(policyArn, buildWorkflowId=<cancelled id>, assetType=POLICY_DEFINITION).
Cause 3: run an INGEST_CONTENT build to COMPLETED, then GetAutomatedReasoningPolicyBuildWorkflowResultAssets(policyArn, buildWorkflowId, assetType=SOURCE_DOCUMENT) with no assetId.
