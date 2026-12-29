Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-project-s3-template-lifecycle
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-project-s3-template-lifecycle
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeProject|2xx->2xx|$.ProjectStatus
Issue-Key: sagemaker|DescribeProject|2xx->2xx|$.TemplateProviderDetails[*].CfnTemplateProviderDetail.StackDetail
Issue-Key: sagemaker|ListProjects|2xx->2xx|$.ProjectSummaryList[*].ProjectStatus
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 6fc154a52b5a6e5bfe2d41bff7e8b377b9407846

# sagemaker: a CFN template-provider project ends CreateFailed and never records its stack detail

> _Note: this issue was identified against the code base at commit `6fc154a52b5a6e5bfe2d41bff7e8b377b9407846`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeProject

## Description
3 net-new causes, all in the SageMaker project plane for a project created with a CloudFormation template provider: the project never provisions (it settles CreateFailed instead of CreateCompleted), the list view echoes that failed status, and the CloudFormation stack detail the project is supposed to publish is never populated — not at create, and not after delete.

Cause 1 of 3: DescribeProject reports ProjectStatus CreateFailed and no TemplateProviderDetails[0].CfnTemplateProviderDetail.StackDetail for a project created with a CFN template provider.
AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json): DescribeProject output declares ProjectStatus as a REQUIRED member targeting enum ProjectStatus (Pending | CreateInProgress | CreateCompleted | CreateFailed | DeleteInProgress | DeleteFailed | DeleteCompleted | UpdateInProgress | UpdateCompleted | UpdateFailed) and TemplateProviderDetails as TemplateProviderDetailList (@length min 1, max 1) of TemplateProviderDetail{CfnTemplateProviderDetail}, where CfnTemplateProviderDetail carries required TemplateName and TemplateURL plus StackDetail -> CfnStackDetail{Name (@pattern ^[A-Za-z][A-Za-z0-9-]{0,127}$), Id (@pattern ^arn:aws[a-z\-]*:cloudformation:...:stack/<name>/...$), StatusMessage (required, 'A human-readable message about the stack's current status')}. Recorded behavior: CreateProject with a CFN template provider whose TemplateURL is an S3 URL converges to ProjectStatus='CreateCompleted' and fills StackDetail with a stack Name derived from the project ('SP-<account-id>-<project-id>-<template-name>-stack'), a CloudFormation stack ARN in Id and StatusMessage='CreateCompleted'. The Name/Id values are templates filled from the account id, the minted project id and the request's TemplateName — only the fixed 'SP-' prefix and '-stack' suffix are fixed text.
Emulator: DescribeProject answers 200 but ProjectStatus='CreateFailed' on the very first read (the fixture's poll aborts after 1 attempt because CreateFailed is in fail_on), and TemplateProviderDetails[0].CfnTemplateProviderDetail.StackDetail is absent entirely.
Why: the project is never usable — every client that waits for CreateCompleted before seeding a repository, a pipeline or a portfolio either fails fast on the terminal CreateFailed or waits out its timeout, and a client reading StackDetail to find the provisioned CloudFormation stack (to inspect or to tear it down) finds no stack id at all.
Fix: the CreateProject handler's template-provider provisioning path in the SageMaker crate — the step that deploys the declared CFN template and advances the project through CreateInProgress to CreateCompleted — plus the DescribeProject response projection of TemplateProviderDetails[].CfnTemplateProviderDetail.StackDetail, which must publish the stack Name, the stack ARN and a StatusMessage tracking the stack's status.
Traces: sagemaker-project-s3-template-lifecycle#task#4.

Cause 2 of 3: ListProjects reports the same failed status in its summary, so no list-based wait can ever succeed.
AWS: Smithy: ListProjects output ProjectSummaryList (required) of project summaries, each carrying ProjectStatus from the same ProjectStatus enum. Recorded behavior: the project created in this flow is listed with ProjectStatus='CreateCompleted'.
Emulator: ListProjects answers 200 with $.ProjectSummaryList[0].ProjectStatus='CreateFailed'.
Why: list-driven readiness checks and consoles show the project as failed, so a caller never proceeds and cannot distinguish a genuinely failed provisioning from this emulator-side one.
Fix: same provisioning state as Cause 1; the ListProjects summary projection reads the project's stored status, so correcting the lifecycle fixes both readers.
Traces: sagemaker-project-s3-template-lifecycle#task#5.

Cause 3 of 3: after DeleteProject, DescribeProject still publishes no StackDetail, so the stack teardown is unobservable.
AWS: Smithy: CfnStackDetail.StatusMessage is a required member of the stack detail. Recorded behavior: once the project is deleted, DescribeProject still returns the template provider detail with StackDetail present — the same stack Name ('SP-<account-id>-<project-id>-<template-name>-stack') and StatusMessage='DeleteCompleted'.
Emulator: DescribeProject answers 200 with TemplateProviderDetails[0].CfnTemplateProviderDetail.StackDetail missing.
Why: a client that polls the project after DeleteProject to confirm the template provider's stack was torn down never sees the DeleteCompleted stack status, so a delete-and-verify flow cannot complete.
Fix: the project state must retain the stack record across delete and the DescribeProject projection must emit it with the delete-phase StatusMessage.
Traces: sagemaker-project-s3-template-lifecycle#task#8.

None of the three clusters carries a stub_path and none is owned by an open issue (owned_by empty for all three). No open issue in issues/things-that-do-not-work/ covers the SageMaker project / CFN template-provider plane; the nearby open issues 20261024T160943Z-sagemaker-runs-no-job-work-processing-pipeline-step.md and 20261221T044404Z-cloudformation-sagemaker-6-net-new-causes-seven-aws.md are about job execution and CloudFormation resource types respectively, not CreateProject's own template provider.

## Evidence
Fixture sagemaker-project-s3-template-lifecycle, replayed against the emulator.

Cause 1 — step task#4, DescribeProject, expected 200 / actual 200:
  $.ProjectStatus: value_mismatch (expected 'CreateCompleted', got 'CreateFailed')
  $.TemplateProviderDetails[0].CfnTemplateProviderDetail.StackDetail: missing (expected {'Id': '<shaped-not-asserted>', 'Name': 'SP-<account-id>-<project-id>-<template-name>-stack', 'StatusMessage': 'CreateCompleted'}, got None)
  $.ProjectStatus: poll: 'CreateFailed' is in fail_on after 1 attempt(s) (expected 'CreateCompleted', got 'CreateFailed')

Cause 2 — step task#5, ListProjects, expected 200 / actual 200:
  $.ProjectSummaryList[0].ProjectStatus: value_mismatch (expected 'CreateCompleted', got 'CreateFailed')

Cause 3 — step task#8, DescribeProject (after DeleteProject), expected 200 / actual 200:
  $.TemplateProviderDetails[0].CfnTemplateProviderDetail.StackDetail: missing (expected {'Id': '<shaped-not-asserted>', 'Name': 'SP-<account-id>-<project-id>-<template-name>-stack', 'StatusMessage': 'DeleteCompleted'}, got None)

The stack Id is shaped-not-asserted (a CloudFormation stack ARN); the account id, project id and template name inside the stack Name come from the request/state and are not themselves requirements. The requirement is that the status reach CreateCompleted and that StackDetail be present with the documented Name/Id/StatusMessage members.

## Steps to Reproduce
1. Replay fixture sagemaker-project-s3-template-lifecycle against the emulator (it uploads a CloudFormation template to S3, then calls CreateProject with a CFN template provider pointing at that TemplateURL).
2. Stop at step task#4: DescribeProject answers 200 with ProjectStatus='CreateFailed' immediately, instead of progressing to 'CreateCompleted', and TemplateProviderDetails[0].CfnTemplateProviderDetail has no StackDetail.
3. Step task#5: ListProjects reports the same project with ProjectStatus='CreateFailed'.
4. Let the fixture run DeleteProject and stop at step task#8: DescribeProject still returns no TemplateProviderDetails[0].CfnTemplateProviderDetail.StackDetail, so the stack's 'DeleteCompleted' status is never observable.
