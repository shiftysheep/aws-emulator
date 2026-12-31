Issue-Source: trace-sweep-divergence
Issue-Trace: bcm-dashboards-list-dashboards-max-results-above-range-rejected
Issue-Step: task#1
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bcm-dashboards-list-dashboards-max-results-above-range-rejected
Issue-Shape-Id: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Key: bcm-dashboards|ListDashboards|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Trace-Services: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Commit: e937354d247e1c0e605c9efb4fa40ed13b2b0c9c

# ListDashboards @range ValidationException message renders a quoted rejected value AWS does not emit

> _Note: this issue was identified against the code base at commit `e937354d247e1c0e605c9efb4fa40ed13b2b0c9c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDashboards

## Description
One root cause, grounded in one wire divergence cluster (1 affected step).

=== Cause 1 of 1: the @range violation message inserts a quoted rejected value into the 'Value ...' slot, which the recorded AWS response leaves bare ===

AWS: Smithy (services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/smithy-model/com-amazonaws-bcmdashboards-awsbcmdashboardsservice.json) — ListDashboards.maxResults targets MaxResults, an integer with @range min 1 / max 100 and @default 20; ListDashboards models ValidationException with httpError 400, whose single required member is `message` (GenericString, @length 0..1024). The model fixes the status (400) and the error code (ValidationException) but says nothing about the message wording, so for the wording this is recorded behavior only. The recorded AWS response for a maxResults above the modeled maximum is HTTP 400, code ValidationException, message:

  1 validation error detected: Value at '<member path>' failed to satisfy constraint: Member must have value less than or equal to <max>

In that template the FIXED text is `1 validation error detected: Value at '`, `' failed to satisfy constraint: Member must have value less than or equal to ` — note there is NO quoted value between `Value` and `at`. The VARIABLE parts are the member path, taken from the request (`maxResults` for this input), and the modeled maximum, taken from the model (`100` for MaxResults). The concrete value 101 in the replayed step is one recording filling that template, not part of it.

Emulator: the HTTP status (400), the error code (ValidationException) and the member path and limit are all correct, but the emulator renders an extra quoted value in the leading position: "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" where the recording has "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100". The replay reports this as $.message value_mismatch on an otherwise status-matching 400->400 response. The handler itself does not format this message — it records that "its @range 1..100 is already enforced at the boundary" (services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/src/ops/list_dashboards.rs:174-179) — so the text comes from the shared boundary request-validation layer's @range message formatter.

Why: the ValidationException message is a requirement, and a client, CLI user or assertion that compares it to what AWS emits for this error class sees a message AWS never produced. Anything matching the AWS template (exact equality, or a regex anchored on `Value at '<member>'`) fails even though the request was refused with the right status and code, and a client that parses the slot after `Value` to recover the member path reads the rejected number there instead.

Fix: the shared boundary request-validation layer's constraint-violation message formatter for @range violations on numeric members (the layer ListDashboards delegates @range 1..100 to) — it must emit the bare `Value at '<member>'` form for this service's numeric @range violations rather than interpolating the request's value. NOTE: this directly contradicts the open behavioral issue 20261227T123210Z-bcm-dashboards-listdashboards-range-validationexception-message-omits-the-rejected-value.md, which asserts the opposite requirement (that the quoted value MUST be present) from a behavioral check expectation; that issue does not own this replay key, and the current emulator text is exactly what that issue asked for, so the two expectations cannot both be satisfied. Hypothesis: the behavioral check encodes the generic AWS constraint template while this service's recorded responses use the value-less variant; the recorded wire response is the authority for this corpus, so whoever fixes this must reconcile the two and not simply revert the formatter back and forth. Resolve the conflict against the recording before editing the shared formatter, since any change there also moves the @length message reported in 20261022T215638Z-bcm-dashboards-dashboardname-pattern-unenforced-constraint-not-found.md (Cause 2).

Traces: bcm-dashboards-list-dashboards-max-results-above-range-rejected#task#1 (the cluster's only affected step).

## Evidence
Wire replay, trace set simparity-wire-aws-v1: 49 steps over 9 fixtures, 48 passed, 1 mismatched (score 98.0%), emulator up (/__admin/health 200).

[mismatch] fixture bcm-dashboards-list-dashboards-max-results-above-range-rejected, step task#1
  divergence_key: service=bcm-dashboards|ListDashboards|status=400->400|keys=$.message
  Expected status: 400   Actual status: 400 (MATCHES)
  Error code: ValidationException (MATCHES)
  detail: $.message: value_mismatch
    expected "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"
    actual   "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"
  affected (1): bcm-dashboards-list-dashboards-max-results-above-range-rejected#task#1
  stub_path: (none)   owned_by: (none) — not covered by any open issue's replay key.

Model evidence (smithy_query, model_path=services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/smithy-model/com-amazonaws-bcmdashboards-awsbcmdashboardsservice.json):
  - ListDashboards input member maxResults -> MaxResults, type integer, range {min: 1, max: 100}, default 20.
  - MaxResults carries no @sensitive trait, so sensitivity does not explain the value-less recorded form.
  - ListDashboards errors: AccessDeniedException(403), InternalServerException(500), ThrottlingException(429), ValidationException(400).
  - ValidationException: structure, client error, httpError 400, required member `message` (GenericString, @length 0..1024, pattern ^[\S\s]*$) — no modeled message wording.

Code evidence: services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/src/ops/list_dashboards.rs:174-179 states the @range 1..100 is enforced at the boundary, so the diverging text originates in the shared boundary validator's @range formatter, not in this handler.

The divergence is confined to the message text; status, error code, member path and the limit all already match the recording.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus), or point a client at the bcm-dashboards endpoint directly.
2. Replay fixture bcm-dashboards-list-dashboards-max-results-above-range-rejected, step task#1 — a ListDashboards call whose maxResults exceeds the modeled maximum of 100.
3. Read the response status, the error code and the error message.
   Expected (recorded AWS): HTTP 400, code ValidationException, message "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" — fixed text with the member path from the request and the limit from the model, and NO quoted value.
   Observed: HTTP 400 and code ValidationException, but message "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" — an extra quoted request value before `at`.
4. Repeat with a different out-of-range value (e.g. maxResults=1000) to confirm the emulator always interpolates the request's value rather than failing on one input.
5. Positive control that must keep passing: ListDashboards with maxResults=100 succeeds and returns a `dashboards` key; the other 48 replayed steps must still pass after the fix.
