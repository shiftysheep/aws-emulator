Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.approval-needing-more-approvals-than-approvers-fails-the-run
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.approval-needing-more-approvals-than-approvers-fails-the-run|run#12|AssertionError|assert seen == ("Failed", expected, "Pending"), (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: ca91f98c2430616c5f603e2c16977111a96e2244

# ssm Automation: an aws:approve step whose MinRequiredApprovals exceeds its Approvers count fails with an emulator-authored FailureMessage instead of AWS's input-resolution sentence

> _Note: this issue was identified against the code base at commit `ca91f98c2430616c5f603e2c16977111a96e2244`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAutomationStepExecutions

## Description
Cause 1 of 1: the `FailureMessage` an `aws:approve` step carries when its `MinRequiredApprovals` input is larger than the number of approvers its `Approvers` input names.

AWS: Smithy model `com.amazonaws.ssm#StepExecution$FailureMessage` — "If a step failed, this message explains why the execution failed." The model does not state the text of any particular automation step failure, so this is recorded behavior only. For an `aws:approve` step whose `MinRequiredApprovals` exceeds the count of valid approvers, the recorded behaviour is that the run ends `AutomationExecutionStatus` = `Failed` at once, the gate step reads `StepStatus` = `Failed`, the following step stays `Pending`, and the gate step's `FailureMessage` is AWS's generic input-resolution failure sentence with the offending numbers substituted:

  "Step fails when it is validating and resolving the step inputs. MinRequiredApprovals (<N>) exceeds the number of valid approver (<M>).. Please refer to Automation Service Troubleshooting Guide for more diagnosis details."

Its FIXED text is everything except the two parenthesised numbers: the leading sentence "Step fails when it is validating and resolving the step inputs. ", the reason template "MinRequiredApprovals (<N>) exceeds the number of valid approver (<M>).", the literal doubled period that joins reason to trailer (".. "), and the trailer "Please refer to Automation Service Troubleshooting Guide for more diagnosis details." — including its non-pluralised "approver". Its VARIABLE parts are only `<N>`, the step's requested `MinRequiredApprovals`, and `<M>`, the number of approvers the step's `Approvers` input resolves to; the replayed check happens to exercise N=2, M=1, but those two integers come from the request, not from the recording.

Emulator: the run does end `Failed`, the gate step does read `Failed` and the next step does stay `Pending` — those three are already right. The gate step's `FailureMessage` instead reads an emulator-authored sentence of its own composition:

  "The approval step gate requires 2 approvals and names 1 approver(s), so no set of approvals can release it"

which is not AWS's wording, substitutes the step NAME (`gate`) for AWS's fixed lead-in, drops the "Step fails when it is validating and resolving the step inputs." prefix and the troubleshooting-guide trailer entirely, and has no trailing period.

Why: a client that reads `StepExecution.FailureMessage` to classify why an approval gate failed — log scrapers, CI gates, runbook wrappers and support tooling that match on "MinRequiredApprovals" / "exceeds the number of valid approver" or on the "validating and resolving the step inputs" prefix that AWS puts on every input-resolution failure — sees none of those tokens and cannot tell an over-quorum gate from any other step failure. The message is the only machine-readable signal here, because the status triple is identical to every other failed step.

Fix: the `aws:approve` step's input validation in the automation step executor — where the over-quorum condition is detected and the step's `FailureMessage` is composed. It should emit AWS's input-resolution failure envelope (fixed prefix + reason + fixed trailer) with `MinRequiredApprovals` and the resolved approver count interpolated, rather than a bespoke sentence. Note the related open issue `20261208T090000Z-ssm-automation-signal-and-idempotency-refusal-wording.md` covers the refusal MESSAGES of `SendAutomationSignal`/`StartAutomationExecution` and the `ApproverDecisions` entry members; it does not cover this step-level `FailureMessage`, and unlike those causes the expected sentence here IS disclosed verbatim by the failing check, so this one is directly actionable.

Traces: ssm.approval-needing-more-approvals-than-approvers-fails-the-run.

## Evidence
Check `ssm.approval-needing-more-approvals-than-approvers-fails-the-run` asserts on the tuple (gate StepStatus, gate FailureMessage, next-step StepStatus) read from `DescribeAutomationStepExecutions` after starting a runbook whose `mainSteps` are an `aws:approve` step (`Approvers` = [one role ARN], `MinRequiredApprovals` = 2, `timeoutSeconds` 600) followed by an `aws:sleep`.

Expected (AWS, recorded):
  ('Failed',
   'Step fails when it is validating and resolving the step inputs. MinRequiredApprovals (2) exceeds the number of valid approver (1).. Please refer to Automation Service Troubleshooting Guide for more diagnosis details.',
   'Pending')

Actual (emulator):
  ('Failed',
   'The approval step gate requires 2 approvals and names 1 approver(s), so no set of approvals can release it',
   'Pending')

Replay output:
  AssertionError: the over-quorum gate reads (status, failure message, next step) ('Failed', 'The approval step gate requires 2 approvals and names 1 approver(s), so no set of approvals can release it', 'Pending')

Only the middle element diverges; `AutomationExecutionStatus` = `Failed`, gate `StepStatus` = `Failed` and next `StepStatus` = `Pending` all match, and the sibling one-of-one-approver run correctly reads `Waiting` and succeeds once approved.

## Steps to Reproduce
1. Create an IAM role in the calling account trusted by the account root and allowed `ssm:SendAutomationSignal`.
2. `CreateDocument` with `DocumentType=Automation`, schemaVersion 0.3 and mainSteps:
   - {"name": "gate", "action": "aws:approve", "timeoutSeconds": 600, "inputs": {"Approvers": [<role ARN>], "MinRequiredApprovals": 2}}
   - {"name": "next", "action": "aws:sleep", "inputs": {"Duration": "PT1S"}}
3. `StartAutomationExecution` with that document name and poll `GetAutomationExecution` until `AutomationExecutionStatus` leaves the running states: it reads `Failed`.
4. `DescribeAutomationStepExecutions` for that execution id and read the `gate` step: its `StepStatus` is `Failed` and `FailureMessage` is the emulator-authored sentence above, where AWS serves "Step fails when it is validating and resolving the step inputs. MinRequiredApprovals (2) exceeds the number of valid approver (1).. Please refer to Automation Service Troubleshooting Guide for more diagnosis details."
5. Repeat with `MinRequiredApprovals` = 1 and one approver to confirm the contrast case still reaches `Waiting` and succeeds after an `Approve` signal.
