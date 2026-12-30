Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__servicecatalog.terminate-retaining-physical-resources-keeps-launched-stack
Issue-Key: cloudformation__servicecatalog.terminate-retaining-physical-resources-keeps-launched-stack|run#50|AssertionError|assert (kept["StackStatus"], kept_outputs.get("BadgeOut"), kept_params.get("Badge")) == (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: e80e83a00c274f8919f6def5569d2212e133cb36

# cloudformation__servicecatalog: TerminateProvisionedProduct with RetainPhysicalResources does not leave the launched stack as it was

> _Note: this issue was identified against the code base at commit `e80e83a00c274f8919f6def5569d2212e133cb36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TerminateProvisionedProduct

## Description
Cause 1 of 1: terminating a provisioned product with RetainPhysicalResources=true does not leave the launched CloudFormation stack in the state AWS leaves it in.
AWS: TerminateProvisionedProduct(RetainPhysicalResources=true) removes the provisioned product from Service Catalog but retains the CloudFormation stack it launched — the stack remains CREATE_COMPLETE and keeps the Outputs and Parameters it was launched with, so the launch value is still readable from both after termination.
Emulator: the retained stack does not present that triple — the check reads back (StackStatus, output, parameter) and the comparison against ('CREATE_COMPLETE', <launch value>, <launch value>) fails, with the output and parameter equality flags reported as (True, True) and the status/identity of the retained stack diverging.
Why: a client that terminates a provisioned product while retaining its resources cannot read the retained stack's status, outputs or parameters back, so it cannot confirm the resources survived or hand the stack on to another owner.
Fix: the TerminateProvisionedProduct handler's RetainPhysicalResources path — what it does to (and leaves readable on) the launched stack.
Traces: the failing check id below.

## Evidence
cloudformation__servicecatalog.terminate-retaining-physical-resources-keeps-launched-stack — AssertionError at `assert (kept["StackStatus"], kept_outputs.get("BadgeOut"), kept_params.get("Badge")) == (...)`: the retained stack is 'CREATE_COMPLETE' with output and parameter equal to the launch value: (True, True).

## Steps to Reproduce
Replay the behavioral suite and re-run the check id in trace_ids: provision a Service Catalog product that launches a CloudFormation stack, call TerminateProvisionedProduct with RetainPhysicalResources=true, then DescribeStacks the launched stack and read its StackStatus, Outputs and Parameters.
