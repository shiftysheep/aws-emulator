Issue-Source: trace-sweep-divergence
Issue-Trace: amplifygen3-network-connector-lifecycle
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifygen3-network-connector-lifecycle amplifygen3-unknown-name-refusals
Issue-Shape-Id: com.amazonaws.amplifygen3#Omega
Issue-Key: amplifygen3|CreateNetworkConnector|4xx->4xx|$.message
Issue-Key: amplifygen3|GetNetworkConnector|2xx->2xx|$.UpdatedAt
Issue-Key: amplifygen3|GetNetworkConnector|4xx->4xx|$.message
Issue-Key: amplifygen3|GetNetworkConnector|4xx->2xx|$
Issue-Key: amplifygen3|GetNetworkConnector|4xx->2xx|$.message
Issue-Key: amplifygen3|GetNetworkConnector|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: amplifygen3|GetNetworkConnector|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.amplifygen3#Omega
Issue-Trace-Services: com.amazonaws.amplifygen3#Omega
Issue-Commit: 8d04428dbe43c4f5f68479a6bf0518631fca3cd4

# amplifygen3 NetworkConnector delete, UpdatedAt and error wording diverge

> _Note: this issue was identified against the code base at commit `8d04428dbe43c4f5f68479a6bf0518631fca3cd4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetNetworkConnector

## Description
Five distinct defects in the amplifygen3 network-connector resource surface (CreateNetworkConnector / GetNetworkConnector / DeleteNetworkConnector). All five must be closed before this issue is resolved. No existing open issue covers any of them (list_existing_issues for 'network connector' returns nothing); the open amplifygen3 issues cover ListTagsForResource tagging, identity-provider config and UpdateEnvironment only.

Cause 1 of 5: CreateNetworkConnector conflict message wording.
AWS: Smithy (com-amazonaws-amplifygen3-omega) CreateNetworkConnector POST /network-connectors, error ConflictException @httpError 409. Recorded behavior only for the message text: creating a connector whose NetworkConnectorName already exists returns 409 ConflictException with message "Network connector '<NetworkConnectorName>' already exists" — fixed text "Network connector '" ... "' already exists", with the single variable part being the NetworkConnectorName taken verbatim from the request.
Emulator: returns 409 ConflictException but with the message "Network connector with name '<NetworkConnectorName>' already exists" — it interpolates an extra "with name" between the fixed prefix and the quoted name.
Why: clients and test harnesses that assert on or parse the conflict message (a very common idempotency pattern for create-if-absent flows) do not match, and human operators see wording no AWS region emits.
Fix: the CreateNetworkConnector handler's conflict-error construction — drop the "with name" fragment so the template is "Network connector '{name}' already exists".
Traces: amplifygen3-network-connector-lifecycle#task#11.

Cause 2 of 5: GetNetworkConnector omits UpdatedAt after a mutation.
AWS: Smithy GetNetworkConnectorResponse models member UpdatedAt (target Timestamp), alongside the required CreatedAt. After the connector has been mutated (UpdateNetworkConnector PATCH /network-connectors/{NetworkConnectorName}), a subsequent GetNetworkConnector 200 response carries UpdatedAt; its value is a per-run timestamp and is not itself a requirement, only its presence is.
Emulator: the 200 body omits UpdatedAt entirely (expected a shaped timestamp, got None) even after the connector was updated in the same fixture.
Why: a client that drives convergence or cache invalidation off UpdatedAt (or that deserializes into a type requiring it to distinguish an updated from a never-updated connector) cannot tell that its update was applied.
Fix: the network-connector state model and the GetNetworkConnector serializer — stamp UpdatedAt when the connector is mutated and emit the member when it is set.
Traces: amplifygen3-network-connector-lifecycle#task#12.

Cause 3 of 5: GetNetworkConnector not-found message wording.
AWS: Smithy GetNetworkConnector error ResourceNotFoundException @httpError 404. Recorded behavior only for the message text: a GET for an absent connector name returns 404 ResourceNotFoundException with message "Network connector '<NetworkConnectorName>' not found" — fixed text "Network connector '" ... "' not found", with the NetworkConnectorName from the request path label as the only variable part.
Emulator: status and error code are right (404 / ResourceNotFoundException) but the message is "Network connector with name '<NetworkConnectorName>' not found" — the same spurious "with name" fragment as Cause 1.
Why: the same message-matching failure as Cause 1, on the much more frequently exercised not-found path; it also affects a second fixture (amplifygen3-unknown-name-refusals).
Fix: the GetNetworkConnector handler's not-found error construction — template "Network connector '{name}' not found". The same shared helper almost certainly backs Cause 1.
Traces: amplifygen3-network-connector-lifecycle#task#14, amplifygen3-unknown-name-refusals#task#1.

Cause 4 of 5: DeleteNetworkConnector does not remove the connector.
AWS: Smithy DeleteNetworkConnector DELETE /network-connectors/{NetworkConnectorName}, @idempotent, output member Status (NetworkConnectorStatus, required); GetNetworkConnector declares ResourceNotFoundException @httpError 404. After a delete the connector transitions out of ACTIVE and GetNetworkConnector eventually settles on 404 ResourceNotFoundException with message "Network connector '<NetworkConnectorName>' not found".
Emulator: GetNetworkConnector keeps answering 200 with the full connector body and Status ACTIVE indefinitely — the replay polled 37 times, capped at 180s, and the status never left 200 and the error code never became ResourceNotFoundException. The delete is accepted but has no effect on state.
Why: the resource is never actually reclaimed, so a client cannot observe deletion, cannot re-create the name cleanly, and any poll-until-gone loop hangs until its own timeout. This is the severity driver for this bundle.
Fix: the DeleteNetworkConnector handler and the network-connector state — remove (or mark terminal-deleted) the entry so subsequent reads 404.
Traces: amplifygen3-network-connector-lifecycle#task#16.

Cause 5 of 5: teardown-phase read-after-delete also never reaches 404.
AWS: as Cause 4 — after DeleteNetworkConnector, GetNetworkConnector must reach 404 ResourceNotFoundException.
Emulator: the fixture's teardown read-after-delete poll likewise capped at 180s / 37 attempts with status 200 and the connector still ACTIVE. This is the teardown-phase manifestation of the same non-deleting state path and is recorded as its own cluster; a fixer must re-replay this step too, because a fix that only shortcuts the task-phase read would leave it failing.
Why: fixtures cannot tear down their own resources, so leaked connectors persist across runs and later create calls hit the Cause 1 conflict path spuriously.
Fix: same component as Cause 4 — DeleteNetworkConnector handler / network-connector state.
Traces: amplifygen3-network-connector-lifecycle#teardown#21.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200, data listener accepting):

Cause 1 — amplifygen3-network-connector-lifecycle#task#11, CreateNetworkConnector, expected 409 / actual 409:
  $.message: value_mismatch (expected "Network connector 'sim2real-probe-nc-fd053bf9' already exists", got "Network connector with name 'sim2real-probe-nc-fd053bf9' already exists")
  (the connector name shown is this run's generated value and fills the template's variable slot; only the fixed text and the slot are the requirement)

Cause 2 — amplifygen3-network-connector-lifecycle#task#12, GetNetworkConnector, expected 200 / actual 200:
  $.UpdatedAt: missing (expected '<shaped-not-asserted>', got None)

Cause 3 — amplifygen3-network-connector-lifecycle#task#14, GetNetworkConnector, expected 404 / actual 404 (also amplifygen3-unknown-name-refusals#task#1):
  $.message: value_mismatch (expected "Network connector 'sim2real-probe-nc-absent-a50c2b9c' not found", got "Network connector with name 'sim2real-probe-nc-absent-a50c2b9c' not found")

Cause 4 — amplifygen3-network-connector-lifecycle#task#16, GetNetworkConnector, expected 404 / actual 200:
  status: expected 404, got 200
  $: poll capped at 180s; poll: error code None not in ['ResourceNotFoundException'] after 37 attempt(s)
  $.message: missing (expected "Network connector '<name>' not found", got None)
  $headers.x-amzn-errortype: missing (expected shaped, got None)
  actual body still: {'NetworkConnectorName': ..., 'NetworkConnectorArn': 'arn:aws:amplifygen3:us-west-2:000000000000:network-connector/<name>', 'SubnetIds': [...], 'SecurityGroupIds': [...], 'NetworkConnectorRoleArn': ..., 'Status': 'ACTIVE', 'CreatedAt': <ts>}

Cause 5 — amplifygen3-network-connector-lifecycle#teardown#21, GetNetworkConnector, expected 404 / actual 200:
  status: expected 404, got 200
  $: poll capped at 180s; poll: status 200 not in [404] after 37 attempt(s), body still the ACTIVE connector

Smithy consulted (services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json): CreateNetworkConnector errors include ConflictException(409); GetNetworkConnector errors include ResourceNotFoundException(404) and its output models CreatedAt (required) plus optional UpdatedAt; DeleteNetworkConnector is @idempotent DELETE /network-connectors/{NetworkConnectorName}.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay fixture amplifygen3-network-connector-lifecycle from trace set simparity-wire-aws-v1.
   - step task#11 (CreateNetworkConnector with an already-used NetworkConnectorName) -> 409 whose message contains the extra 'with name' fragment (Cause 1).
   - step task#12 (GetNetworkConnector after UpdateNetworkConnector) -> 200 body with no UpdatedAt member (Cause 2).
   - step task#14 (GetNetworkConnector for an absent name) -> 404 whose message contains the extra 'with name' fragment (Cause 3); same at amplifygen3-unknown-name-refusals#task#1.
   - step task#16 (DeleteNetworkConnector, then poll GetNetworkConnector for 404) -> 200 with Status ACTIVE for all 37 poll attempts / 180s (Cause 4).
   - step teardown#21 (teardown read-after-delete poll) -> same 200/ACTIVE, never 404 (Cause 5).
3. Re-replay all five steps after fixing; each must independently reach its expected status, error code and message.
