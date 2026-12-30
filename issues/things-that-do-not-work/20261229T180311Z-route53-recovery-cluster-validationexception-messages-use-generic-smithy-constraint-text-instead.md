Issue-Source: trace-sweep-divergence
Issue-Trace: route53-recovery-cluster-read-request-bounds
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53-recovery-cluster-read-request-bounds route53-recovery-cluster-update-states-entry-validation
Issue-Shape-Id: com.amazonaws.route53recoverycluster#ToggleCustomerAPI
Issue-Key: route53-recovery-cluster|GetRoutingControlState|4xx->4xx|$.message
Issue-Key: route53-recovery-cluster|ListRoutingControls|4xx->4xx|$.message
Issue-Key: route53-recovery-cluster|UpdateRoutingControlStates|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.route53recoverycluster#ToggleCustomerAPI
Issue-Trace-Services: com.amazonaws.route53recoverycluster#ToggleCustomerAPI
Issue-Commit: 495093fe9e5d32bda08a0817eff3b59bc385e22e

# ValidationException messages use generic Smithy constraint text instead of Route 53 ARC cluster wording

> _Note: this issue was identified against the code base at commit `495093fe9e5d32bda08a0817eff3b59bc385e22e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRoutingControlState

## Description
This issue bundles 3 causes, all one root fault: the route53-recovery-cluster emulator rejects malformed input with a generic, framework-generated Smithy constraint message ("N validation error detected: Value 'X' at '<member path>' failed to satisfy constraint: ...") instead of the service-specific ValidationException message the real Route 53 Application Recovery Controller cluster data plane returns. The HTTP status (400) and the error shape (ValidationException, com.amazonaws.route53recoverycluster#ValidationException, httpError 400) are already correct in every case; only the human-readable `message` member diverges. The generic text is emitted from a shared constraint-validation layer, so all three operations show the same symptom and one fix in that layer (plus per-operation message templates) closes all three. Each cause must be closed before submitting.

Cause 1 of 4 is not present — there are exactly 3 causes; they are numbered below.

Cause 1 of 3: GetRoutingControlState with a RoutingControlArn that is absent or does not satisfy the modelled constraints. Fixture route53-recovery-cluster-read-request-bounds, step task#10.
  AWS: Smithy: GetRoutingControlState.RoutingControlArn targets Arn, @required, @length min 1 max 255, @pattern ^[A-Za-z0-9:./_-]*$; modelled error ValidationException (client, httpError 400). The model does not state the message text, so: recorded behavior only — the recording shows HTTP 400 with message `Invalid RoutingControl arn`. The whole string is fixed text for this error class; there are no request- or state-derived variable parts in it (the service does not echo the offending ARN).
  Emulator: HTTP 400 with message `Missing or invalid resource arn` — a generic/invented string belonging to no AWS error class.
  Why: a client that branches on, logs or surfaces the validation message (and SDK/CLI users reading it) sees wording that never appears from AWS, so message-based assertions and operator runbooks that key on "Invalid RoutingControl arn" fail against the emulator while the status and error code look correct.
  Fix: the GetRoutingControlState handler's input validation / the shared ARN-validation helper that produces the ValidationException message.
  Traces: route53-recovery-cluster-read-request-bounds#task#10.

Cause 2 of 3: ListRoutingControls with MaxResults below the modelled minimum. Fixture route53-recovery-cluster-read-request-bounds, step task#12.
  AWS: Smithy: ListRoutingControls.MaxResults targets MaxResults, @range min 1; modelled error ValidationException (client, httpError 400). Message text is recorded behavior only — the recording shows HTTP 400 with message `The number of objects specified for MaxResults must be a positive integer.` The entire sentence is fixed text for this error class, including the member name MaxResults as spelled in the model; no value from the request is interpolated.
  Emulator: HTTP 400 with message `1 validation error detected: Value '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1` — the generic Smithy constraint template, which additionally lower-cases the member to `maxResults`.
  Why: clients and paginator wrappers that detect an out-of-range page size by matching the documented MaxResults message get no match, and the leaked framework template exposes an internal member spelling that differs from the modelled member name.
  Fix: ListRoutingControls' input validation (the MaxResults range check) and the ValidationException message construction it calls.
  Traces: route53-recovery-cluster-read-request-bounds#task#12.

Cause 3 of 3: UpdateRoutingControlStates with an entry whose RoutingControlState is not a member of the enum. Fixture route53-recovery-cluster-update-states-entry-validation, steps task#7 and task#14 (same cluster, 2 affected steps).
  AWS: Smithy: UpdateRoutingControlStateEntry.RoutingControlState targets enum RoutingControlState with values [On, Off], @required; modelled error ValidationException (client, httpError 400). Message text is recorded behavior only — the recording shows HTTP 400 with message `Unexpected state ON`. Fixed text is `Unexpected state ` and the variable part is the rejected state token taken verbatim from the request entry (here `ON`); the message names neither the entry index nor the member path.
  Emulator: HTTP 400 with message `1 validation error detected: Value 'ON' at 'updateRoutingControlStateEntries.1.member.routingControlState' failed to satisfy constraint: Member must satisfy enum value set: [On, Off]` — again the generic constraint template, with an internal lower-camel member path.
  Why: callers that toggle routing controls and distinguish a bad state token from other validation failures by message cannot do so, and the emitted member path (`updateRoutingControlStateEntries.1.member.routingControlState`) is an emulator-internal path AWS never returns, so diffing responses against recorded AWS traffic fails.
  Fix: UpdateRoutingControlStates' per-entry validation, where the enum check for RoutingControlState builds its ValidationException message.
  Traces: route53-recovery-cluster-update-states-entry-validation#task#7, route53-recovery-cluster-update-states-entry-validation#task#14.

Note: the only other open issue for this service (20261229T012139Z-route53-recovery-cluster-updateroutingcontrolstate-maintainability--r4, a maintainability refactor of the write-path refusal-to-error-class mapping) does not cover these: it carries no replay key for these steps and concerns error-class mapping, not ValidationException message text.

## Evidence
Replay of trace set simparity-wire-aws-v1 (57/61 steps passed, 4 mismatched, 3 divergence clusters, all route53-recovery-cluster, all verdict=mismatch with expected_status 400 == actual_status 400 and the only differing JSON key $.message):

1) GetRoutingControlState — route53-recovery-cluster-read-request-bounds#task#10
   expected $.message: 'Invalid RoutingControl arn'
   actual   $.message: 'Missing or invalid resource arn'

2) ListRoutingControls — route53-recovery-cluster-read-request-bounds#task#12
   expected $.message: 'The number of objects specified for MaxResults must be a positive integer.'
   actual   $.message: "1 validation error detected: Value '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1"

3) UpdateRoutingControlStates — route53-recovery-cluster-update-states-entry-validation#task#7 (and #task#14)
   expected $.message: 'Unexpected state ON'
   actual   $.message: "1 validation error detected: Value 'ON' at 'updateRoutingControlStateEntries.1.member.routingControlState' failed to satisfy constraint: Member must satisfy enum value set: [On, Off]"

Model evidence (services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/smithy-model/com-amazonaws-route53recoverycluster-togglecustomerapi.json): GetRoutingControlState.RoutingControlArn @required @length(1,255) @pattern ^[A-Za-z0-9:./_-]*$; ListRoutingControls.MaxResults @range(min=1); RoutingControlState enum values [On, Off]; ValidationException errorKind client, httpError 400, required member `message`. All three operations list ValidationException among their errors.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: replay fixture route53-recovery-cluster-read-request-bounds step task#10 — call GetRoutingControlState with a RoutingControlArn that violates the Arn constraints (empty/malformed). Observe HTTP 400 ValidationException whose message is 'Missing or invalid resource arn' instead of 'Invalid RoutingControl arn'.
3. Cause 2: replay the same fixture's step task#12 — call ListRoutingControls with MaxResults=0. Observe the generic '1 validation error detected: ... maxResults ...' message instead of 'The number of objects specified for MaxResults must be a positive integer.'.
4. Cause 3: replay fixture route53-recovery-cluster-update-states-entry-validation steps task#7 and task#14 — call UpdateRoutingControlStates with an entry whose RoutingControlState is 'ON' (wrong case / not in [On, Off]). Observe the generic enum-constraint message instead of 'Unexpected state ON'.
5. In each case the HTTP status 400 and the ValidationException error code match; only $.message diverges.
