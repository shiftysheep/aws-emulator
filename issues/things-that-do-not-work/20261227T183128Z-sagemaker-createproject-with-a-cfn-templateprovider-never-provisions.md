Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.project-from-s3-template-lifecycle sagemaker.project-duplicate-name-rejected
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker.project-from-s3-template-lifecycle|run#21|AssertionError|assert desc["ProjectStatus"] == "CreateCompleted", (
Issue-Key: sagemaker.project-duplicate-name-rejected|run#17|AssertionError|assert status == "CreateCompleted", f"the original project ended in {status!r}"
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 10a153fff673f5ef7f58fa460508d077160d4073

# sagemaker: CreateProject with a CFN TemplateProvider never provisions — the project settles in ProjectStatus CreateFailed instead of CreateCompleted

> _Note: this issue was identified against the code base at commit `10a153fff673f5ef7f58fa460508d077160d4073`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProject

## Description
1 net-new root cause in the SageMaker project control plane: a project created with a CloudFormation template provider (TemplateProviders=[{CfnTemplateProvider:{TemplateName, TemplateURL}}]) never provisions. It settles in the terminal state CreateFailed, so every behavioral flow that waits for the project to become usable aborts — including flows whose real subject is something else (the duplicate-name rejection), which never get past the setup step.

Cause 1 of 1: a CFN template-provider project reaches terminal ProjectStatus 'CreateFailed' instead of 'CreateCompleted'.
AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json): CreateProject input takes TemplateProviders (CreateTemplateProviderList, @length min 1 max 1) alongside ProjectName (@pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,31}$) and ProjectDescription; its output declares only the required ProjectArn and ProjectId, so the provisioning outcome is observable solely through DescribeProject/ListProjects. DescribeProject output declares ProjectStatus as a REQUIRED member targeting the ProjectStatus enum (Pending | CreateInProgress | CreateCompleted | CreateFailed | DeleteInProgress | DeleteFailed | DeleteCompleted | UpdateInProgress | UpdateCompleted | UpdateFailed) and TemplateProviderDetails (TemplateProviderDetailList, @length min 1 max 1) of TemplateProviderDetail{CfnTemplateProviderDetail{TemplateName, TemplateURL, StackDetail -> CfnStackDetail{Name, Id, StatusMessage}}}; ListProjects projects the same status per summary. Recorded behavior: AWS deploys the referenced CloudFormation template and the project converges Pending -> CreateInProgress -> CreateCompleted, with CfnTemplateProviderDetail.StackDetail naming the deployed stack (a 'SP-' prefixed, '-stack' suffixed name whose middle parts — account id, minted project id, the request's TemplateName — come from the request and state, plus a CloudFormation stack ARN in Id and a StatusMessage tracking the stack status). Only the fixed 'SP-'/'-stack' affixes and the CreateCompleted status are requirements; no single run's account id, project id or stack ARN is.
Emulator: DescribeProject answers 200 but reports ProjectStatus='CreateFailed' as soon as the project leaves the in-progress states, for a CreateProject whose only template provider is a CfnTemplateProvider pointing at a valid CloudFormation template uploaded to S3 (a template whose single resource is an AWS::CloudFormation::WaitConditionHandle). The create call itself answers 200 with a well-formed ProjectArn/ProjectId; it is the provisioning that terminates failed.
Why: a client that waits for CreateCompleted before seeding the project's repository, pipeline or portfolio either fails fast on the terminal CreateFailed or waits out its timeout; the project is never usable, and a genuinely failed provisioning cannot be told apart from this emulator-side one. Anything layered on a live project (the duplicate-name refusal, deletion to DeleteCompleted) is unreachable.
Fix: the CreateProject handler's template-provider provisioning path in the SageMaker crate (services/service-com-amazonaws-sagemaker-sagemaker) — the step that deploys the declared CFN template and advances the stored project through CreateInProgress to CreateCompleted — and the stored stack record the DescribeProject/ListProjects projections read.
Traces: sagemaker.project-from-s3-template-lifecycle (assert on DescribeProject: "project ended in 'CreateFailed', expected CreateCompleted"); sagemaker.project-duplicate-name-rejected (assert on the setup project: "the original project ended in 'CreateFailed'").

Related but not covering: the open issue 20261227T075814Z-sagemaker-a-cfn-template-provider-project-ends-createfailed.md describes the same provisioning defect from the WIRE corpus (fixture sagemaker-project-s3-template-lifecycle) and additionally the missing StackDetail; the suite did not mark these two behavioral checks as owned by it, so they are filed here with their own replay keys. Fixing the provisioning lifecycle should satisfy both.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service heading '### sagemaker'.

[mismatch] sagemaker.project-from-s3-template-lifecycle
  check_sagemaker_project_from_s3_template_lifecycle.py line 127:
  assert desc["ProjectStatus"] == "CreateCompleted"
  AssertionError: project ended in 'CreateFailed', expected CreateCompleted
  (the check uploads the WaitConditionHandle template to S3, calls CreateProject with CfnTemplateProvider{TemplateName:'placeholder-stack', TemplateURL:'https://<bucket>.s3.<region>.amazonaws.com/templates/project.yaml'}, then polls DescribeProject until the status is terminal.)

[mismatch] sagemaker.project-duplicate-name-rejected
  check_sagemaker_project_duplicate_name_rejected.py line 113:
  assert status == "CreateCompleted"
  AssertionError: the original project ended in 'CreateFailed'
  (same template-provider CreateProject, used only as the setup for the duplicate-name refusal; the check never reaches the refusal assertions.)

Expected (AWS): DescribeProject/ListProjects report ProjectStatus='CreateCompleted' once the template provider's CloudFormation stack is deployed, and CfnTemplateProviderDetail.StackDetail is populated with the stack's Name, Id (stack ARN) and StatusMessage.
Actual (emulator): DescribeProject answers 200 with ProjectStatus='CreateFailed' and no StackDetail; ListProjects echoes the same failed status.

## Steps to Reproduce
1. Create an S3 bucket and put a minimal CloudFormation template (one AWS::CloudFormation::WaitConditionHandle, with SageMakerProjectName/SageMakerProjectId string parameters) at a key in it.
2. Call sagemaker:CreateProject with ProjectName (<=32 chars, matching ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,31}$), a ProjectDescription, and TemplateProviders=[{"CfnTemplateProvider": {"TemplateName": "placeholder-stack", "TemplateURL": "https://<bucket>.s3.<region>.amazonaws.com/<key>"}}]. It answers 200 with ProjectArn/ProjectId.
3. Poll sagemaker:DescribeProject(ProjectName=<name>) until ProjectStatus leaves Pending/*InProgress. Observe ProjectStatus='CreateFailed' (AWS: 'CreateCompleted') and TemplateProviderDetails[0].CfnTemplateProviderDetail with no StackDetail.
4. Call sagemaker:ListProjects(NameContains=<name>) and observe the same 'CreateFailed' in the summary.
5. Re-replay behavioral checks sagemaker.project-from-s3-template-lifecycle and sagemaker.project-duplicate-name-rejected to confirm a fix.
