Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__pipes.deploy-cloudformation-pipe-source-change-on-custom-name-rejected
Issue-Key: cloudformation__pipes.deploy-cloudformation-pipe-source-change-on-custom-name-rejected|run#15|AssertionError|assert planned["Status"] == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.pipes#Pipes
Issue-Commit: 6e7fa626ab3412265c0a72d84e8096ee4def7b51

# cloudformation__pipes: a change set that moves an AWS::Pipes::Pipe's create-only Source ends FAILED instead of planning a Modify with Replacement=True

> _Note: this issue was identified against the code base at commit `6e7fa626ab3412265c0a72d84e8096ee4def7b51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet

## Description
This issue has 1 cause; it must be closed before submitting.

Cause 1 of 1: CreateChangeSet on a deployed stack whose AWS::Pipes::Pipe template is re-submitted with the pipe's Source pointing at a different queue produces a change set whose Status settles at FAILED, so the create-only-property replacement plan it must carry never exists. Failing check: cloudformation__pipes.deploy-cloudformation-pipe-source-change-on-custom-name-rejected.

AWS: recorded behavior only for the change set's content (the CloudFormation Smithy model types Status as ChangeSetStatus with CREATE_PENDING/CREATE_IN_PROGRESS/CREATE_COMPLETE/DELETE_*/FAILED and carries StatusReason, but says nothing about per-resource-type properties). The AWS::Pipes::Pipe resource reference documents Source with "Update requires: Replacement" — it is create-only. So a template difference confined to that property IS a difference CloudFormation can plan: DescribeChangeSet reaches Status 'CREATE_COMPLETE' and its Changes carry exactly one ResourceChange for the pipe with Action 'Modify', Replacement 'True' and one Details entry whose Target is {Attribute: 'Properties', Name: 'Source', RequiresRecreation: 'Always'}. FAILED is the status CloudFormation uses when it could not create the change set at all, and for the no-difference case it comes with StatusReason "The submitted information didn't contain changes. Submit different information to create a change set." — which is not this request, because Source differs. Executing that plan is the next thing the check grades: because the pipe carries an explicit Name, the replacement cannot stand up a second pipe under the same name, so the stack ends UPDATE_ROLLBACK_COMPLETE with a ('Pipe','UPDATE_FAILED') event and the original pipe keeps its Arn, Source and CreationTime; with a generated name the same Source change is applied as a replacement (UPDATE_COMPLETE, Ref is a new pipe name, ListPipes(SourcePrefix=<second queue arn>) lists exactly it, and the old name stops resolving with NotFoundException "Pipe <name> does not exist.").

Emulator: the change set never becomes plannable. Replay reports the assertion `assert planned["Status"] == "CREATE_COMPLETE"` failing with "change set for the source move ended 'FAILED'" — DescribeChangeSet settles at FAILED, so the planned-change assertion, ExecuteChangeSet, the UPDATE_ROLLBACK_COMPLETE rollback with the pipe intact, and the generated-name replacement control are all unreachable. The stack's own CreateStack/DescribeStacks half works: the check got CREATE_COMPLETE for the initial deploy and DescribePipe reported the templated pipe reading the first queue's ARN before the change set was created.

Why: a client that changes a pipe's Source in a template is doing the one thing that forces a replacement, and the change set is how it finds that out before executing. Here CloudFormation claims there is nothing to plan: a deploy tool reads FAILED, reports "no changes" (or an opaque failure) and leaves the pipe reading the old queue, while the plan the user needed — Modify with Replacement True, pinned to Properties/Source with RequiresRecreation Always — is never shown. A named pipe's refusal-and-rollback is likewise never exercised, so the emulator cannot tell a user that a custom-named pipe blocks the replacement.

Fix: the CloudFormation change-set planner's resource-type knowledge for AWS::Pipes::Pipe in the CloudFormation service crate (services/service-com-amazonaws-cloudformation-cloudformation) — the diff between the deployed resource and the submitted template must recognise a changed Source as a property difference and classify it as create-only, emitting a ResourceChange with Action Modify, Replacement True and a Details entry Target {Properties, Source, RequiresRecreation Always} and letting the change set reach CREATE_COMPLETE; FAILED with the "didn't contain changes" reason must be reserved for a template that really is identical. The execute path then needs the replacement to fail on the pipe (UPDATE_FAILED -> UPDATE_ROLLBACK_COMPLETE, original pipe untouched) when the pipe's Name is explicit, and to succeed by creating the new pipe and deleting the old one when the name is generated.

Traces: cloudformation__pipes.deploy-cloudformation-pipe-source-change-on-custom-name-rejected.

## Evidence
Behavioral suite (simparity-behavioral-aws-v1): 229/243 passed; cloudformation__pipes 3/4. The emulator was serving — CreateStack, DescribeStacks, DescribeStackEvents, GetTemplate outputs, CreateChangeSet and DescribeChangeSet all answered, and pipes.DescribePipe reported the templated pipe.

[mismatch] cloudformation__pipes.deploy-cloudformation-pipe-source-change-on-custom-name-rejected
  File check_cloudformation__pipes_deploy_cloudformation_pipe_source_change_on_custom_name_rejected.py, line 268:
    assert planned["Status"] == "CREATE_COMPLETE"
  AssertionError: change set for the source move ended 'FAILED'

Stack template (one pipe, two source queues, one sink, one role); the change set re-submits the same template with the pipe's Source switched from {"Fn::GetAtt": ["FirstSource","Arn"]} to {"Fn::GetAtt": ["SecondSource","Arn"]}.
Expected: DescribeChangeSet(Status) == 'CREATE_COMPLETE' and the planned changes read exactly [('Pipe', 'Modify', 'True', [('Properties', 'Source', 'Always')])]; then ExecuteChangeSet leaves the stack UPDATE_ROLLBACK_COMPLETE with a ('Pipe','UPDATE_FAILED') event, DescribePipe(<custom name>) unchanged in Arn/Source/CreationTime, and ListPipes(SourcePrefix=<second queue arn>) empty.
Actual: Status 'FAILED'; no Changes to read, and every later stage of the check is unreachable.

Stack, pipe and queue names, ARNs, request ids and timestamps are per-run values and are examples only; the requirement is the status and the shape of the planned change.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite (run_behavioral_suite); the check above fails with "change set for the source move ended 'FAILED'".
2. By hand: CreateStack with Capabilities=['CAPABILITY_IAM'] and a template containing three AWS::SQS::Queue resources (FirstSource, SecondSource, Sink), an AWS::IAM::Role trusting pipes.amazonaws.com with receive/delete/get-attributes on the two sources and send on the sink, and an AWS::Pipes::Pipe with an explicit Name, RoleArn=GetAtt PipeRole.Arn, Source=GetAtt FirstSource.Arn, Target=GetAtt Sink.Arn, DesiredState=STOPPED. Wait for CREATE_COMPLETE and confirm pipes:DescribePipe(Name) reports Source == the FirstSource ARN.
3. CreateChangeSet(StackName=<stack id>, ChangeSetName=..., TemplateBody=<the same template with Source=GetAtt SecondSource.Arn>, Capabilities=['CAPABILITY_IAM']).
4. Poll DescribeChangeSet until Status is CREATE_COMPLETE or FAILED. It must be CREATE_COMPLETE with one ResourceChange: LogicalResourceId 'Pipe', Action 'Modify', Replacement 'True', Details [{Target: {Attribute: 'Properties', Name: 'Source', RequiresRecreation: 'Always'}}]. Today it is FAILED — this is the defect. Inspect StatusReason to see whether the planner reported "no changes".
5. After the plan is produced: ExecuteChangeSet and confirm the stack ends UPDATE_ROLLBACK_COMPLETE with ('Pipe','UPDATE_FAILED') and the original pipe intact; then UpdateStack with the same Source change but no explicit pipe Name and confirm UPDATE_COMPLETE, a new Ref, ListPipes(SourcePrefix=<SecondSource arn>) listing exactly the replacement, and DescribePipe(<old name>) refusing with NotFoundException "Pipe <old name> does not exist.".
6. Re-replay cloudformation__pipes.deploy-cloudformation-pipe-source-change-on-custom-name-rejected to confirm the fix.
