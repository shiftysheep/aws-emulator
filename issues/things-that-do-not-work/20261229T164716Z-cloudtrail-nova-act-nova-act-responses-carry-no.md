Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__nova-act.workflow-management-calls-land-in-event-history
Issue-Key: cloudtrail__nova-act.workflow-management-calls-land-in-event-history|_rid#9|KeyError|return resp["ResponseMetadata"]["RequestId"]
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.novaact#AmazonNovaAgentsDataPlane
Issue-Commit: 12bd91930609551ed0126f4bdf353dbd595e6c3c

# cloudtrail__nova-act: Nova Act responses carry no request id, so ResponseMetadata has no RequestId

> _Note: this issue was identified against the code base at commit `12bd91930609551ed0126f4bdf353dbd595e6c3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkflowDefinition

## Description
Cause 1 of 1: Nova Act responses are served without a request-id header.

AWS: Nova Act (Smithy: sdkId `Nova Act`, protocol restJson1, endpointPrefix `nova-act`, arnNamespace `nova-act`) returns a request id header on every response, success or failure; botocore surfaces it as `ResponseMetadata.RequestId`, and the CloudTrail record of the same call carries it as `requestID`, which is how a management call is joined to its audit record. Recorded behavior only for the header's name and format: a non-empty opaque id present on every response.

Emulator: the header is absent, so the response's `ResponseMetadata` has no `RequestId` key at all and a client reading it fails with `KeyError: 'RequestId'`. This was observed on `CreateWorkflowDefinition`; the check reads the request id of every workflow management call it makes, so the whole management-call audit flow is unreachable behind it.

Why: any client that records a request id for support escalation, that keys a retry or an idempotency log on it, or that correlates a call with its CloudTrail record, crashes or silently loses attribution on every Nova Act call; the service's calls become unauditable even if CloudTrail did record them.

Fix: the Nova Act crate's response serialization — the common response-header path that must emit the request-id header on every operation's success and error responses.

Traces: cloudtrail__nova-act.workflow-management-calls-land-in-event-history.

## Evidence
Verdict error, detail: `calls["CreateWorkflowDefinition"] = _rid(created)` → `return resp["ResponseMetadata"]["RequestId"]` → `KeyError: 'RequestId'` (check_cloudtrail__nova_act_workflow_management_calls_land_in_event_history.py:58).

Expected: every Nova Act response carries a request-id header, exposed as a non-empty ResponseMetadata.RequestId.
Actual: the key is absent from ResponseMetadata — no request-id header was sent on the CreateWorkflowDefinition response.

## Steps to Reproduce
1. In us-east-1, call nova-act CreateWorkflowDefinition with a valid definition.
2. Read response["ResponseMetadata"]["RequestId"].
3. AWS returns a non-empty request id; the emulator raises KeyError: 'RequestId' because the response carried no request-id header.
