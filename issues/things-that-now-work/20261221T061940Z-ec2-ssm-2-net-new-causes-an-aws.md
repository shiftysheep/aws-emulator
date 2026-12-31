Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.runbook-create-tags-step-naming-a-missing-vpc-rejected-and-tags-nothing
Issue-Key: ec2__ssm.runbook-create-tags-step-naming-a-missing-vpc-rejected-and-tags-nothing|run#20|AssertionError|assert (details.get("FailureStage"), details.get("FailureType")) == ("Invocation", "Action"), (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 0aca573bb0aa42d604fdcec1cccf4b110d6fa462

# EC2/SSM: an aws:createTags runbook step whose EC2 call is refused fails as FailureType 'Verification' instead of 'Action'

> _Note: this issue was identified against the code base at commit `0aca573bb0aa42d604fdcec1cccf4b110d6fa462`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._
>
> _This report was filed with two root causes. Only the first — the failure
> classification below — is fixed, so it is the only one this record now carries. The second,
> the two in-guest network data-plane flows that never settle, is filed on its own, with the
> measurements its root cause needs, as
> `issues/things-that-do-not-work/20261221T061941Z-ec2-ssm-in-guest-network-flows-never-settle-inside-a-clients-budget.md`._

## Operation
GetAutomationExecution

## Description
Cause 1 of 1: a runbook step whose EC2 call is refused is classified as a Verification failure, not an Action failure.
AWS: recorded behavior only — when an Automation document's `aws:createTags` step names a VPC that does not exist, EC2 refuses the CreateTags call, the step fails, and the step execution AWS reports carries `FailureDetails.FailureStage = "Invocation"` together with `FailureDetails.FailureType = "Action"`: the failure happened while invoking the step's action, not while verifying its result. Both members are fixed strings of the failure classification, not values from the request.
Emulator: reports the right stage but the wrong type — `FailureStage = "Invocation"` with `FailureType = "Verification"`.
Why: a client that branches on FailureType to tell an action error (the API call was refused — retryable or a request defect) from a verification error (the action ran but its post-condition did not hold) takes the wrong branch; runbook-failure dashboards and automation retry policies keyed on the type misreport every refused action step.
Fix: the SSM Automation step executor's failure classification — the FailureDetails it records when a step's underlying service call returns an error — and the GetAutomationExecution/DescribeAutomationStepExecutions serializer that surfaces it.
Traces: ec2__ssm.runbook-create-tags-step-naming-a-missing-vpc-rejected-and-tags-nothing.

## Evidence
  assert (details.get('FailureStage'), details.get('FailureType')) == ('Invocation', 'Action')
  AssertionError: the step failed at 'Invocation'/'Verification'
  i.e. expected FailureType 'Action', got 'Verification' (FailureStage 'Invocation' is correct).

## Steps to Reproduce
Register an Automation document with an `aws:createTags` step whose ResourceIds name a VPC id that does not exist, StartAutomationExecution on it, wait for the execution to fail, then read the step via DescribeAutomationStepExecutions/GetAutomationExecution and inspect FailureDetails: expected FailureStage='Invocation', FailureType='Action'; observed FailureType='Verification'. Also confirm nothing was tagged.
