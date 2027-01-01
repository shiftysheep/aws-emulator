Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.runbook-create-tags-step-naming-a-missing-vpc-rejected-and-tags-nothing
Issue-Key: ec2__ssm.runbook-create-tags-step-naming-a-missing-vpc-rejected-and-tags-nothing|run#20|AssertionError|assert (details.get("FailureStage"), details.get("FailureType")) == ("Invocation", "Action"), (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: d216f9cac7da42e9671bf4746e2767b1e3dfd05f

# ec2__ssm: an SSM Automation aws:createTags step refused by EC2 is classified FailureType 'Verification' instead of 'Action'

> _Note: this issue was identified against the code base at commit `d216f9cac7da42e9671bf4746e2767b1e3dfd05f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAutomationExecution

## Description
One net-new root cause, grounded in a failing behavioral check and not covered by an open issue.

Cause 1 of 1: when an Automation document's aws:createTags step is refused by the EC2 API it invokes, the step's FailureDetails classify the failure as FailureStage 'Invocation' / FailureType 'Verification' instead of 'Invocation' / 'Action'.
AWS: recorded behavior only — the SSM model types StepExecution.FailureDetails with FailureStage, FailureType and a Details map, but states no values for them, so the classification comes from the recording. An Automation run of a document whose single aws:createTags step names a mix of a real VPC id and a well-formed id EC2 never issued ends with AutomationExecutionStatus 'Failed' and one step ('stampAll', 'Failed'), and that step's FailureDetails report FailureStage 'Invocation' with FailureType 'Action' — i.e. the step's own action call is what failed. The Details map names the refused call (ServiceName ['ec2'], APIName ['CreateTags'], StatusCode ['400']), carries exactly one ExceptionMessage of the form "The ID '<vpc-id>' is not valid (Service: AmazonEC2; Status Code: 400; Error Code: InvalidID; Request ID: <request-id>; Proxy: null)" and an ErrorCode equal to the code that message quotes. The refused step must tag nothing: a tag key the failed run would have written must be absent from the real VPC, while the earlier control run's tag stays.
Emulator: ends the run Failed with the step Failed, but reports FailureStage 'Invocation' with FailureType 'Verification'.
Why: FailureType is how a client tells a step whose ACTION call was refused by the target service from a step whose post-execution VERIFICATION did not hold. A pipeline that retries or escalates on 'Action' (a bad request to the target API) and treats 'Verification' as a convergence timeout takes the wrong branch, and an operator reading the execution is pointed at a verification stage this document does not even have.
Fix: the Automation step-execution failure classification in the aws:createTags action's execution path — a refusal returned by the invoked service API must be recorded as FailureType 'Action'.
Traces: ec2__ssm.runbook-create-tags-step-naming-a-missing-vpc-rejected-and-tags-nothing.

## Evidence
ec2__ssm.runbook-create-tags-step-naming-a-missing-vpc-rejected-and-tags-nothing: AssertionError: the step failed at 'Invocation'/'Verification'; the check asserts (FailureDetails.FailureStage, FailureDetails.FailureType) == ('Invocation', 'Action') for the single 'stampAll' step of a run whose aws:createTags step named a real VPC plus the never-issued id 'vpc-00000000000000000'. The run reaches AutomationExecutionStatus 'Failed' with that one Failed step, so only the failure classification diverges. The vpc id, execution id and request id of a run are per-run values.

## Steps to Reproduce
Create a VPC. Create an SSM Automation document whose only step 'stampAll' is an aws:createTags action tagging the resource ids given as a parameter. Start an execution naming only the real VPC id (it must succeed and the tag must appear). Start a second execution naming [the real VPC id, 'vpc-00000000000000000']. Poll GetAutomationExecution until it ends: the status is Failed with one Failed 'stampAll' step, but StepExecutions[0].FailureDetails.FailureType reads 'Verification' where AWS reports 'Action'. Re-read the real VPC's tags to confirm the refused run wrote nothing.
