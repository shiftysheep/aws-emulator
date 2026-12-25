Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-settled-domain-software-rollback-and-scheduled-actions
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-settled-domain-software-rollback-and-scheduled-actions
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|StartServiceSoftwareUpdate|4xx->2xx|$.message
Issue-Key: opensearch|StartServiceSoftwareUpdate|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: opensearch|StartServiceSoftwareUpdate|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: c4b673903c4248d5fcd0e83e34a668549761db22

# opensearch StartServiceSoftwareUpdate accepts an update on a domain that is not available for update

> _Note: this issue was identified against the code base at commit `c4b673903c4248d5fcd0e83e34a668549761db22`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartServiceSoftwareUpdate

## Description
1 cause on the `opensearch` (2021-01-01) service-software surface.

Cause 1 of 1: StartServiceSoftwareUpdate answers 200 where AWS refuses the request with 400.
  AWS: Smithy (services/service-com-amazonaws-opensearch-amazonopensearchservice) StartServiceSoftwareUpdate POST /2021-01-01/opensearch/serviceSoftwareUpdate/start, success code 200, input {DomainName (required, @length 3..28, @pattern ^[a-z][a-z0-9\-]+$), ScheduleAt, DesiredStartTime}, output ServiceSoftwareOptions; modeled errors BaseException (client, httpError 400, defaulted), ValidationException (400), ResourceNotFoundException (409), InternalException (500). When the named domain is not in a state where a service-software update can be started, AWS refuses the call: the recorded response is HTTP 400 with body member `message` = 'The domain is not available for update.' — that sentence is wholly FIXED text with no variable part — and an `x-amzn-errortype` response header naming the error type (the recording asserts the header's presence/shape, not a literal code; BaseException is the operation's defaulted 400 client error).
  Emulator: answers HTTP 200 with a ServiceSoftwareOptions body and no `message` member and no `x-amzn-errortype` header at all — the refusal is simply absent, so the precondition is never evaluated.
  Why: the caller's update request is accepted when AWS rejects it. A client that treats 200 as 'update started' then polls for PENDING_UPDATE/IN_PROGRESS that never arrives, or cancels/rolls back an update that was never scheduled; a client whose error handling depends on the 400 (to fall back to scheduling the update in the off-peak window) never takes that branch. Any negative test for this precondition passes against the emulator and fails against AWS.
  Fix: the StartServiceSoftwareUpdate handler's precondition check — it must read the domain's current service-software/processing state and refuse with 400 and the message above when the domain is not available for update, instead of unconditionally returning the ServiceSoftwareOptions projection.
  Traces: opensearch-settled-domain-software-rollback-and-scheduled-actions#task#5.

Related open issue that does NOT cover this cause (the replay reports owned_by empty and stub_path empty for this cluster): 20261224T134041Z-opensearch-2-net-new-service-software-causes-a.md concerns a STARTED update not resting in PENDING_UPDATE (so Cancel and Rollback are refused) and ListScheduledActions; it carries no replay key for this step and says nothing about the missing not-available-for-update refusal on the start call itself.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, /__admin/health 200; 135 fixtures, 811 steps, 672 passed, 139 mismatched, 0 blocked, 0 errored, score 82.9%, 25 divergence clusters). Cluster: verdict `mismatch`, key `service=opensearch|StartServiceSoftwareUpdate|status=400->200|keys=$.message,$headers.x-amzn-errortype,status`, fixture opensearch-settled-domain-software-rollback-and-scheduled-actions, step task#5, affected_count 1, expected_status 400, actual_status 200, stub_path empty, owned_by empty. detail:
  status: expected 400, got 200
  $.message: missing (expected 'The domain is not available for update.', got None)
  $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)

Smithy consulted: StartServiceSoftwareUpdate POST /2021-01-01/opensearch/serviceSoftwareUpdate/start, code 200, input StartServiceSoftwareUpdateRequest{DomainName required @length 3..28 @pattern ^[a-z][a-z0-9\-]+$, ScheduleAt, DesiredStartTime}, output StartServiceSoftwareUpdateResponse{ServiceSoftwareOptions}, errors BaseException (400, defaulted) / ValidationException (400) / ResourceNotFoundException (409) / InternalException (500). The model names the 400 client-error class; the refusal's sentence is recorded behavior.

## Steps to Reproduce
1. Clone the repo, boot the emulator built from this checkout, then replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Replay fixture `opensearch-settled-domain-software-rollback-and-scheduled-actions` through step `task#5`: the earlier steps settle the domain's service-software state, then task#5 issues POST /2021-01-01/opensearch/serviceSoftwareUpdate/start for that domain.
3. Observe the response: HTTP 200 with a ServiceSoftwareOptions body. The recording is HTTP 400 with `message` = 'The domain is not available for update.' and an `x-amzn-errortype` header.
4. Confirm the fix by re-replaying opensearch-settled-domain-software-rollback-and-scheduled-actions#task#5 — the step must answer 400 with that exact sentence and the error-type header.
