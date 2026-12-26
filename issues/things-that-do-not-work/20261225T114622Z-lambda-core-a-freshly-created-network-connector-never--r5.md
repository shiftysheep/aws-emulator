Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda-core.network-connector-create-nonexistent-subnet-rejected
Issue-Shape-Id: com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Key: lambda-core.network-connector-create-nonexistent-subnet-rejected|_poll_until#4|AssertionError|raise AssertionError(f"condition not met within {timeout_s}s (last={last!r})")
Issue-Finder-Service: com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Trace-Services: com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Commit: 0c7885523fa126d97358f2abcb2cad7d75707c17

# lambda-core: a freshly created network connector never reports ACTIVE to a polling client — PENDING→ACTIVE is again held behind a fixed 3-second wall-clock span (PROVISIONING_COMPLETES_AFTER)

> _Note: this issue was identified against the code base at commit `0c7885523fa126d97358f2abcb2cad7d75707c17`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetNetworkConnector

## Description
Cause 1 of 1: CreateNetworkConnector accepts a well-formed VPC-egress connector and answers State=PENDING (correct), but a client that then runs the poll loop the model prescribes never sees the connector reach ACTIVE. The emulator owes the PENDING→ACTIVE change at a fixed WALL-CLOCK offset after the create and materialises it only on a read that arrives past that instant, so a poller whose remaining budget is shorter than that offset only ever observes the transient. The check's positive control therefore fails before it can exercise the rejection the check is really about.

This is a regression of behaviour previously claimed fixed: 20261214T180308Z-lambda-core-a-freshly-created-network-connector-never--r4.md (status fixed) carries this exact check as its only trace id and describes this exact cause, and so do the earlier fixed issues 20261206T220321Z-...--r3.md, 20261202T023443Z-...--r2.md, 20261125T055424Z-... and 20261115T130902Z-.... The fix has oscillated: the sibling fixed issues 20261219T055104Z-lambda-core-network-connectors-never-dwell-in-pending.md, 20261202T130620Z-... and 20261124T010834Z-... require the opposite — a PENDING window of non-zero length so the state-gated ResourceConflictException arms of UpdateNetworkConnector/DeleteNetworkConnector stay reachable. Both requirements must hold at once; see Fix.

AWS: the lambda-core Smithy model documents CreateNetworkConnector as asynchronous — the connector starts in PENDING while ENIs are provisioned and the client is told to use GetNetworkConnector to poll the connector state until it reaches ACTIVE. CreateNetworkConnector is POST /2026-04-04/network-connectors with success code 202 and its output State targets NetworkConnectorState (PENDING | ACTIVE | INACTIVE | FAILED | DELETING | DELETE_FAILED; PENDING = "Being created, resources provisioning", ACTIVE = "Active and ready for use"). GetNetworkConnector is GET /2026-04-04/network-connectors/{Identifier}, success code 200, and reports State, StateReason, StateReasonCode, LastModified. The model states NO duration binding on the emulator's side of the window ("provisioning typically takes up to 10 minutes" is a typical, not a rule); it states only the client's side — the poll of GetNetworkConnector must converge on ACTIVE. Recorded behavior only for any concrete timing: the recording shows a real subnet/security group/operator role converging on State=ACTIVE.

Emulator: every GetNetworkConnector issued inside the client's poll window answers HTTP 200 with State='PENDING', StateReason='Initial creation', and the loop never observes a terminal state. The create stores the PENDING→ACTIVE change as a pending transition due at settles_at(now) = now + PROVISIONING_COMPLETES_AFTER, a fixed 3-second wall-clock span, materialised only by a later call that reports the record. A client that probes immediately after the create and whose remaining budget (or probe interval) is under that span only ever sees the transient, so the connector is created but never becomes usable.

Why: a client doing exactly what the documentation prescribes — create, then poll GetNetworkConnector until ACTIVE — hangs on PENDING and fails. Everything gated on an ACTIVE connector is then unreachable: attaching the connector to a MicroVm or WebFunction, and UpdateNetworkConnector, which the model refuses unless the connector is ACTIVE. The second half of this check — CreateNetworkConnector against a well-formed but non-existent subnet must be refused synchronously with InvalidParameterValueException (HTTP 400) and the message "Error occurred while DescribeSubnets. EC2 Error Code: InvalidSubnetID.NotFound. EC2 Error Message: The subnet ID '<SubnetIds entry from the request>' does not exist" (that sentence is the fixed text; only the quoted subnet id is taken from the request) and must persist no connector — is never reached, so it is unverified too.

Fix: the network-connector state module and the CreateNetworkConnector/GetNetworkConnector handlers — specifically how the settle window is measured and when a pending transition is materialised. The window must be measured in the REQUESTS a client sends, not in wall-clock seconds: the create's own 202 carries PENDING (modeled, and asserted), the immediately following call still meets the transient so the state-gated Update/Delete ResourceConflictException arms stay reachable, and a subsequent GetNetworkConnector converges on ACTIVE regardless of how little wall-clock budget the poller has left. Replacing a fixed 3-second deadline with a request-counted (or read-count-based) settle satisfies both sibling requirements and stops the fix oscillating between "never reaches ACTIVE" and "never dwells in PENDING".

Traces: lambda-core.network-connector-create-nonexistent-subnet-rejected.

## Evidence
Check lambda-core.network-connector-create-nonexistent-subnet-rejected, verdict [mismatch].

Expected (model + recording): after CreateNetworkConnector answers 202 with State=PENDING for a connector over a real subnet and security group with a valid OperatorRole, a poll of GetNetworkConnector(Identifier=<Id>) converges on State in {ACTIVE, FAILED}; the positive control ends ACTIVE.

Actual: every GetNetworkConnector in the poll window answered HTTP 200 with the connector still transient —
  AssertionError: condition not met within 1.0s (last={'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'Arn': 'arn:aws:lambda:us-west-2:000000000000:network-connector:nc-b7fb832037d546f4', 'Id': 'nc-b7fb832037d546f4', 'Version': 1, 'LatestVersion': 1, 'Configuration': {'VpcEgressConfiguration': {'SubnetIds': [...], 'SecurityGroupIds': [...], 'NetworkProtocol': 'IPv4', 'AssociatedComputeResourceTypes': ['MicroVm']}}, 'State': 'PENDING', 'StateReason': 'Initial creation', 'LastModified': ...})
(the ARN, connector id, generated name, subnet/sg ids, timestamps and request id are per-run values and are not part of the requirement; the requirement is that State becomes ACTIVE on a read the polling client can actually issue.)

Source grounding: services/service-com-amazonaws-lambdacore-lambdacoreapiservice/src/state.rs line 178 sets PROVISIONING_COMPLETES_AFTER = Duration::from_secs(3); lines 200-204 define settles_at(started) = started + PROVISIONING_COMPLETES_AFTER; lines 194-199 state that nothing sleeps and the transition is materialised only by whichever later call reports the record. The create path records the PENDING→ACTIVE change as a PendingTransition due at settles_at(now) in services/service-com-amazonaws-lambdacore-lambdacoreapiservice/src/ops/create_network_connector.rs. The same file's own doc comment states the requirement being violated: the span must be "short enough that the poll the documentation prescribes converges far inside the budget any client gives that loop".

## Steps to Reproduce
1. Create the supporting VPC, subnet and security group, plus an operator role with the network-connector operator policy attached (as the check's _setup_operator_role_and_vpc does).
2. lambda-core CreateNetworkConnector(Name=<unique>, Configuration={VpcEgressConfiguration:{SubnetIds:[<real subnet>], SecurityGroupIds:[<real sg>], NetworkProtocol:'IPv4', AssociatedComputeResourceTypes:['MicroVm']}}, OperatorRole=<role arn>) -> 202 with State='PENDING' (correct).
3. Immediately call GetNetworkConnector(Identifier=<Id>) and keep polling with an interval/budget shorter than the emulator's 3-second settle span (the check polls at 2 s with the budget it has left, 1 s).
4. Observe every response is HTTP 200 with State='PENDING' / StateReason='Initial creation'; the loop never sees ACTIVE. Expected: a GetNetworkConnector that follows the create reports State='ACTIVE' without the client having to wait out a fixed wall-clock delay.
5. Re-replay lambda-core.network-connector-create-nonexistent-subnet-rejected, including its second half (synchronous InvalidParameterValueException naming the missing subnet, and no connector persisted), which the positive-control failure prevented from running.
