Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__emr-serverless.deploy-cfn-emrserverless-application-invalid-type-update-rejected
Issue-Key: cloudformation__emr-serverless.deploy-cfn-emrserverless-application-invalid-type-update-rejected|run#28|AssertionError|assert status == "UPDATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.emrserverless#AwsToledoWebService
Issue-Commit: 75f428ee636989b8cb5bc651b5b3feea14371a48

# cloudformation__emr-serverless: an UpdateStack that changes AWS::EMRServerless::Application Type to a supported engine still fails the resource and rolls the stack back instead of replacing the application

> _Note: this issue was identified against the code base at commit `75f428ee636989b8cb5bc651b5b3feea14371a48`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
1 root cause, grounded in the failing behavioral check the replay report lists under the heading '### cloudformation__emr-serverless'. The check is NOT marked ALREADY FILED or OWNED in this report, so no open issue carries its replay key. The open issue 20261222T043214Z-cloudformation-emr-serverless-2-net-new-causes-an.md describes this same defect as its Cause 1 for the sibling check deploy-cfn-emrserverless-application-type-change-replaces-application, and it does not cover this check: that issue's second cause (the rollback of a REFUSED replacement recording no DELETE_COMPLETE cleanup row) now reproduces as fixed — the emulator records the cleanup row — so this check no longer fails where that issue recorded it and now fails later, on the legal-neighbour replacement, under a key no open issue holds.

=== Cause 1 of 1: a create-only Type change is planned as a replacement but its execution fails the resource. Failing check: cloudformation__emr-serverless.deploy-cfn-emrserverless-application-invalid-type-update-rejected ===

AWS: Smithy (com.amazonaws.emrserverless) makes the engine type create-only — CreateApplication's input member type (target EngineType) is required, while UpdateApplication's input declares NO type member at all. Because the API cannot mutate an application's engine type, Type is a create-only property of AWS::EMRServerless::Application and an UpdateStack that changes it from one SUPPORTED engine to another (here Spark -> Hive) is executed as a REPLACEMENT: CloudFormation creates a new application for the new engine, re-points the logical id and the stack outputs at the new physical id, settles the stack at StackStatus UPDATE_COMPLETE and deletes the superseded application (which then reads state TERMINATED through GetApplication). After the replacement, the stack's Ref output is a NEW applicationId matching the modeled ApplicationId pattern ^[0-9a-z]+$ (length 1-64) and GetApplication on it reports (name, type, state) = (the template's Name, 'Hive', 'CREATED').
Emulator: the stack settles at UPDATE_ROLLBACK_COMPLETE instead of UPDATE_COMPLETE. The resource's decisive (non-*_IN_PROGRESS) DescribeStackEvents rows show the update failing and being rolled back — UPDATE_FAILED, then the rollback's UPDATE_COMPLETE, then DELETE_COMPLETE — so no Hive application is ever created, the Ref output still names the original Spark application and that application stays CREATED rather than TERMINATED. Hypothesis: the AWS::EMRServerless::Application provider has no create-new-then-delete-old execution path for a create-only property change, so it fails the resource update even though the planner correctly marks the change RequiresRecreation 'Always'.
Why: a client can never evolve a deployed EMR Serverless application's engine type through CloudFormation — every such deploy reports failure and rolls back. The replacement semantics a template author depends on (a new applicationId in Ref, the new application reading type 'Hive' and state 'CREATED', the superseded application reaching TERMINATED, and only the new id listed under the shared name) are unobservable, and a pipeline that changes Type sees a rolled-back stack with no actionable reason.
Fix: the replacement execution path of the AWS::EMRServerless::Application resource provider in the CloudFormation provisioning engine — a change to a create-only property (at minimum Type, which UpdateApplication cannot carry) must be executed as a replacement rather than failed, with the logical id and stack outputs re-pointed at the newly created application and the superseded one deleted; the in-place path must stay for the members UpdateApplication does accept.
Traces: cloudformation__emr-serverless.deploy-cfn-emrserverless-application-invalid-type-update-rejected.

## Evidence
Replay report, service heading '### cloudformation__emr-serverless' (2 of 5 checks failed; this one unowned and not ALREADY FILED):

  #### [mismatch] cloudformation__emr-serverless.deploy-cfn-emrserverless-application-invalid-type-update-rejected
  File "check_cloudformation__emr_serverless_deploy_cfn_emrserverless_application_invalid_type_update_rejected.py", line 220, in run
  assert status == "UPDATE_COMPLETE", (
  AssertionError: update with Type HIVE ended 'UPDATE_ROLLBACK_COMPLETE': [('Pool', 'CREATE_COMPLETE'), ('Pool', 'UPDATE_FAILED'), ('Pool', 'UPDATE_COMPLETE'), ('Pool', 'DELETE_COMPLETE'), ('Pool', 'UPDATE_FAILED'), ('Pool', 'UPDATE_COMPLETE'), ('Pool', 'DELETE_COMPLETE')]

  Expected (AWS): after UpdateStack with the supported Type 'HIVE', DescribeStacks reports StackStatus 'UPDATE_COMPLETE'; the Ref output is a NEW applicationId (pattern ^[0-9a-z]{1,64}$) different from the Spark one; GetApplication(new id) reports (name, type, state) = (the template's Name, 'Hive', 'CREATED'); after DeleteStack both applications read state TERMINATED.
  Actual (emulator): StackStatus settles at 'UPDATE_ROLLBACK_COMPLETE' and the resource's decisive rows end UPDATE_FAILED -> UPDATE_COMPLETE -> DELETE_COMPLETE for the HIVE update as well, so none of the post-update reads are reached. The earlier arm of the same check — the refused replacement with an UNSUPPORTED Type — now passes end to end, including the four decisive rows CREATE_COMPLETE, UPDATE_FAILED, UPDATE_COMPLETE, DELETE_COMPLETE visible as the first four entries above; only the supported-engine replacement still diverges.

  The logical id 'Pool' is this template's name for the resource, and the stack name, application name and generated applicationIds are per-run values — none of them are requirements.

Model evidence (services/service-com-amazonaws-emrserverless-awstoledowebservice/smithy-model/com-amazonaws-emrserverless-awstoledowebservice.json): CreateApplication input `type` -> EngineType, required; UpdateApplication input has no `type` member; ApplicationId pattern ^[0-9a-z]+$, length 1-64.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1), check cloudformation__emr-serverless.deploy-cfn-emrserverless-application-invalid-type-update-rejected.
2. CreateStack with a single AWS::EMRServerless::Application whose Properties are {Name: <app name>, ReleaseLabel: <release label>, Type: 'SPARK', AutoStartConfiguration: {Enabled: false}} and an Output carrying the resource's Ref; poll DescribeStacks to CREATE_COMPLETE and note the Ref (the Spark applicationId).
3. UpdateStack with the identical template but an unsupported Type and poll to UPDATE_ROLLBACK_COMPLETE (this arm now behaves correctly, original application retained).
4. UpdateStack again with the identical template but Type: 'HIVE' (a supported engine) and poll DescribeStacks: it settles at UPDATE_ROLLBACK_COMPLETE instead of UPDATE_COMPLETE, and DescribeStackEvents shows that resource going UPDATE_FAILED -> UPDATE_COMPLETE -> DELETE_COMPLETE. Read the UPDATE_FAILED row's ResourceStatusReason for the provider's own failure reason.
5. Expected after a fix: UPDATE_COMPLETE; the Ref output is a new applicationId matching ^[0-9a-z]{1,64}$ and different from the Spark id; GetApplication(new id) reports type 'Hive' and state 'CREATED'; GetApplication(the Spark id) eventually reports TERMINATED; after DeleteStack both applications read TERMINATED.
