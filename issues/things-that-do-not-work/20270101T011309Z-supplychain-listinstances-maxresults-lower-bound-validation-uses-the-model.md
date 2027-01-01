Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: supplychain.list-instances-maxresults-out-of-range-rejected
Issue-Shape-Id: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Key: supplychain.list-instances-maxresults-out-of-range-rejected|run#9|AssertionError|assert message_low == expected_low, f"expected {expected_low!r}, got {message_low!r}"
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Trace-Services: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: 0c4f1872797e837566458aed877886904935215c

# ListInstances maxResults lower-bound validation uses the model's min 0 instead of AWS's effective min 1 (wrong ValidationException message, and maxResults=0 is accepted)

> _Note: this issue was identified against the code base at commit `0c4f1872797e837566458aed877886904935215c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInstances

## Description
Cause 1 of 1: ListInstances rejects an out-of-range `maxResults` with a ValidationException whose constraint sentence quotes the wrong lower bound, because the emulator echoes the Smithy `@range` min (0) rather than the bound AWS actually enforces (1).

AWS: Smithy `ListInstancesRequest.maxResults` -> `InstanceMaxResults`, `@httpQuery("maxResults")`, `@default(10)`, `@range(min: 0, max: 20)`; modeled error `ValidationException` (client, httpError 400). The model's declared minimum is 0, but recorded behavior only: real AWS enforces a minimum of **1** and answers `maxResults=-1` with HTTP 400, `Error.Code` = `ValidationException` and the message
  `1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1`
That message is AWS's standard validation template: the fixed text is `<n> validation error detected: Value at '<member>' failed to satisfy constraint: Member must have value greater than or equal to <min>`; the variable parts are the error count, the member path taken from the request (`maxResults`) and the enforced bound. The upper bound is handled correctly in the same call path — `maxResults=21` already yields `... Member must have value less than or equal to 20`, so only the lower bound diverges. Because AWS's effective minimum is 1, `maxResults=0` is also a rejection at AWS, while the emulator's `>= 0` rule accepts it.

Emulator: for `maxResults=-1` it returns `ValidationException` (correct code) but with the message `1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 0` — the bound in the constraint sentence is `0`, not `1`. By the same rule it accepts `maxResults=0`, which AWS refuses.

Why: a client that asserts on the error message (AWS's validation messages are stable, documented text and are commonly matched in tests, retry policies and user-facing error surfacing) sees a different limit than AWS reports, so it reports the wrong permitted range to its user. Worse, the emulator is overly permissive at the boundary: code that passes `maxResults=0` (e.g. a paging loop computing a remaining-items count that reaches zero) succeeds against the emulator and fails with ValidationException against AWS, so the defect hides a real client bug until production.

Fix: the ListInstances input validation for `maxResults` in that operation's handler — the lower-bound check and the bound interpolated into the ValidationException message must both be 1, not the model's `@range` min of 0. The upper-bound check (20) is already correct and should not change.

Traces: behavioral check `supplychain.list-instances-maxresults-out-of-range-rejected` (group `overly-permissive`, axis:rejection) — asserts the exact ValidationException message for `maxResults=-1` and `maxResults=21` with client-side parameter validation disabled, plus a positive control that `maxResults=5` returns an `instances` key.

## Evidence
Check: supplychain.list-instances-maxresults-out-of-range-rejected

maxResults=21 (passes):
  code    = ValidationException
  message = "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 20"

maxResults=-1 (FAILS):
  expected code    = ValidationException          -> got ValidationException (OK)
  expected message = "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1"
  actual   message = "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 0"

AssertionError raised at check_supplychain_list_instances_maxresults_out_of_range_rejected.py line 35.

Smithy (services/service-com-amazonaws-supplychain-galaxypublicapigateway/smithy-model/com-amazonaws-supplychain-galaxypublicapigateway.json):
  ListInstances input member maxResults -> InstanceMaxResults, httpQuery "maxResults", default 10, range {min: 0, max: 20}
  errors include ValidationException (client, httpError 400)

Implication beyond the message text: with a `>= 0` rule the emulator accepts maxResults=0, which AWS rejects with the same ValidationException.

## Steps to Reproduce
1. Build and boot the emulator, then point a botocore supplychain client at it with client-side validation disabled:
   `sc = session.client("supplychain", endpoint_url=<emulator>, config=Config(parameter_validation=False))`
2. Call `sc.list_instances(maxResults=-1)` and read `e.response["Error"]["Code"]` and `["Message"]`.
   Expected (AWS): ValidationException / "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1".
   Actual: same code, but the message ends "... greater than or equal to 0".
3. Call `sc.list_instances(maxResults=0)`. Expected (AWS): the same ValidationException (effective minimum is 1). Actual: the emulator accepts the request.
4. Control, both agree: `sc.list_instances(maxResults=21)` -> ValidationException "... less than or equal to 20"; `sc.list_instances(maxResults=5)` -> 200 with an `instances` key.
