Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: amp__cloudtrail.create-workspace-event-records-creating-status amp__cloudtrail.create-alert-manager-definition-event-records-creating-status amp__cloudtrail.second-alert-manager-definition-create-rejected-and-audited
Issue-Key: amp__cloudtrail.create-workspace-event-records-creating-status|_find_event#13|AssertionError|raise AssertionError(f"no {name} record for this run's resource within {budget_s:.0f}s")
Issue-Key: amp__cloudtrail.create-alert-manager-definition-event-records-creating-status|_find_event#13|AssertionError|raise AssertionError(f"no {name} record for this run's workspace within {budget_s:.0f}s")
Issue-Key: amp__cloudtrail.second-alert-manager-definition-create-rejected-and-audited|_records#17|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.amp#AmazonPrometheusService com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: db62a63a29ba7078a650bae01b9dc7103edd4af0

# Amazon Managed Prometheus (amp) calls never reach CloudTrail event history

> _Note: this issue was identified against the code base at commit `db62a63a29ba7078a650bae01b9dc7103edd4af0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
LookupEvents

## Description
Cause 1 of 1: no amp (Amazon Managed Service for Prometheus) management event is recorded in CloudTrail event history, so LookupEvents returns nothing for CreateWorkspace or CreateAlertManagerDefinition, whether the call was served or refused.

AWS: amp is CloudTrail-supported; CreateWorkspace and CreateAlertManagerDefinition appear in event history with eventSource aps.amazonaws.com, the workspace id in requestParameters, responseElements carrying the resource's creating status, and errorCode/errorMessage on a refused second create. Smithy says nothing about auditing, so this is recorded behavior only: the checks show one record per call, found by EventName with the run's workspace named in the record.

Emulator: the underlying amp calls behave, but a LookupEvents poll finds zero records — "no CreateWorkspace record for this run's resource within 5s", "no CreateAlertManagerDefinition record for this run's workspace within 5s", and the refused-second-create check settles on an empty list [].

Why: a client cannot audit workspace or alert-manager provisioning, and any flow that waits for the creating-status event or for the refusal's errorCode never advances.

Fix: the CloudTrail event-history recorder/state — amp operations must emit management events (served and refused) into the store LookupEvents reads.

Traces: the three amp__cloudtrail checks in trace_ids.

## Evidence
Expected: one CreateWorkspace record and one CreateAlertManagerDefinition record naming the run's workspace, plus an accepted and a refused CreateAlertManagerDefinition pair.
Actual: AssertionError "no CreateWorkspace record for this run's resource within 5s"; "no CreateAlertManagerDefinition record for this run's workspace within 5s"; "CreateAlertManagerDefinition records for this workspace did not settle within 5s: []".

## Steps to Reproduce
1. amp CreateWorkspace, then CreateAlertManagerDefinition on it, then a second CreateAlertManagerDefinition (refused).
2. Poll cloudtrail LookupEvents for EventName=CreateWorkspace / CreateAlertManagerDefinition.
3. Observe no records.
