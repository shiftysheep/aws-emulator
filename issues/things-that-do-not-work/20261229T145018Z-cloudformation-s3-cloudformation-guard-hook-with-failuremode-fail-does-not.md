Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__s3.deploy-guard-hook-failure-mode-outside-fail-or-warn-rejected
Issue-Key: cloudformation__s3.deploy-guard-hook-failure-mode-outside-fail-or-warn-rejected|run#18|AssertionError|assert got == ("FAILED", "UNAVAILABLE", want), (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3#AmazonS3
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# CloudFormation Guard hook with FailureMode FAIL does not fail the change set

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet

## Description
Cause 1 of 1: an AWS::CloudFormation::GuardHook whose FailureMode is FAIL is not enforced on change-set creation, and an out-of-range FailureMode is not refused.
AWS: a Guard hook registered with FailureMode FAIL that reports a PROPERTY_VALIDATION failure makes the change set end FAILED with ExecutionStatus UNAVAILABLE, and DescribeChangeSetHooks reports the hook invocation (type AWS::CloudFormation::GuardHook, invocation point PROPERTY_VALIDATION, status FAILED, failure mode FAIL, target /Resources/Hook/Properties/FailureMode). FailureMode is constrained to FAIL or WARN, and a value outside that set is refused at registration. Smithy: hook results are reported through DescribeChangeSetHooks; the enforcement rule is recorded behavior only.
Emulator: the change set reaches CREATE_COMPLETE with status AVAILABLE and reports no hook invocations at all.
Why: a client that gates deployments on Guard hooks sees every change set pass; a policy violation that AWS blocks is deployed, and a template declaring an invalid FailureMode is accepted.
Fix: the change-set creation path's hook invocation and the GuardHook resource's property validation in the cloudformation handler/state.
Traces: cloudformation__s3.deploy-guard-hook-failure-mode-outside-fail-or-warn-rejected.

## Evidence
AssertionError: FailureMode 'fail' change set: ('CREATE_COMPLETE', 'AVAILABLE', []), expected ('FAILED', 'UNAVAILABLE', [('Hook', 'AWS::CloudFormation::GuardHook', 'PROPERTY_VALIDATION', 'FAILED', 'FAIL', '/Resources/Hook/Properties/FailureMode')]).

## Steps to Reproduce
1. Deploy a stack declaring an AWS::CloudFormation::GuardHook with FailureMode FAIL whose rules reject a property of a resource in the template.
2. Create a change set against that template.
3. Observe the change set reaches CREATE_COMPLETE/AVAILABLE and DescribeChangeSetHooks returns no invocations; AWS reports FAILED/UNAVAILABLE with the hook invocation above.
