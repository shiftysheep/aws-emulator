Issue-Source: trace-sweep-divergence
Issue-Trace: accessanalyzer-list-findings-sort-order-enum
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: accessanalyzer-list-findings-sort-order-enum accessanalyzer-start-resource-scan-validation-errors
Issue-Shape-Id: com.amazonaws.accessanalyzer#AccessAnalyzer
Issue-Key: access-analyzer|ListFindings|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: access-analyzer|StartResourceScan|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.accessanalyzer#AccessAnalyzer
Issue-Trace-Services: com.amazonaws.accessanalyzer#AccessAnalyzer
Issue-Commit: 30de3eaf9692b1156d653bb738441d1c2e816799

# access-analyzer 400 validation refusals send the wrong x-amzn-errortype error shape

> _Note: this issue was identified against the code base at commit `30de3eaf9692b1156d653bb738441d1c2e816799`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListFindings

## Description
Two Access Analyzer validation paths answer with HTTP 400 and a body the recording accepts, but the `x-amzn-errortype` response header names a different error shape than the recorded wire response does. restJson1 carries the error's discriminator ONLY in that header for this service (the error bodies here are `{"message", "reason", "fieldList"}` and carry no `__type`), so the header is the whole of the error code on the wire: getting the status right while getting that header wrong still hands the SDK the wrong exception class. Both causes are the same fault in the same place — the error shape this service's 400 refusal path selects/serializes for inputs that fail validation — which is why they are filed together.

Cause 1 of 2: ListFindings with an out-of-enum `sort.orderBy`. Fixture `accessanalyzer-list-findings-sort-order-enum`, step `task#6` (cluster also covers `task#7`).
  AWS: Smithy (services/service-com-amazonaws-accessanalyzer-accessanalyzer/smithy-model/com-amazonaws-accessanalyzer-accessanalyzer.json) — ListFindings POST /finding; input member `sort` targets `SortCriteria`, whose `orderBy` targets `OrderBy`, a string enum with values [ASC, DESC]; the only 400 ListFindings models is `ValidationException` (members `message` required, `reason` required -> ValidationExceptionReason [unknownOperation, cannotParse, fieldValidationFailed, other, notSupported], `fieldList`). The recorded response for this step is HTTP 400 carrying an `x-amzn-errortype` whose error shape is NOT `ValidationException` — the fixture asserts that header by shape rather than by literal, so the recording is the authority for which shape it is; recorded behavior only for the shape's identity. Because `OrderBy` is a legacy open string enum, a value outside the enum set is not a modelled-member constraint breach the service's own field validation reports, which is consistent with the recording naming a different (non-modelled) error shape for a value the protocol layer rejects.
  Emulator: answers 400 with `x-amzn-errortype: ValidationException`. Replay detail, verbatim: `$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')` (divergence_key `service=access-analyzer|ListFindings|status=400->400|keys=$headers.x-amzn-errortype`; expected_status 400, actual_status 400). The handler never sees the value: list_findings.rs documents "`orderBy` carries the model's `OrderBy` enum, so a value outside it is already refused before this handler runs", so the shape comes from the generic pre-handler constraint refusal, not from this service's own refusal wording.
  Why: an SDK/CLI client selects its exception class from `x-amzn-errortype`. A client that catches the error class AWS actually raises for a bad `sort.orderBy` catches nothing here and the call escapes as an unexpected `ValidationException`; a client that branches on `reason` gets a `reason` AWS did not send for this class. Retry/validation-handling code written against AWS therefore takes the wrong branch even though the status looks right.
  Fix: the ListFindings pre-handler validation/refusal path for `sort.orderBy` and the error serializer that stamps `x-amzn-errortype` — the out-of-enum value must produce the error shape the recording names, with the status and message class that go with it, rather than being folded into the modelled `ValidationException`.
  Hypothesis: the generic enum-constraint boundary maps every out-of-enum member to the operation's modelled 400 error, so a protocol-level enum rejection that AWS reports under its own error shape is reported here as the service's `ValidationException`.
  Traces: accessanalyzer-list-findings-sort-order-enum#task#6, accessanalyzer-list-findings-sort-order-enum#task#7.

Cause 2 of 2: StartResourceScan validation refusals. Fixture `accessanalyzer-start-resource-scan-validation-errors`, step `task#3` (cluster also covers `task#4`, `task#5`, `task#6`).
  AWS: Smithy — StartResourceScan POST /resource/scan; required `analyzerArn` (pattern ^[^:]*:[^:]*:[^:]*:[^:]*:[^:]*:analyzer/.{1,255}$), required `resourceArn` (pattern ^arn:[^:]*:[^:]*:[^:]*:[^:]*:.*$), optional `resourceOwnerAccount` (String); modelled errors AccessDeniedException 403, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400. The recorded responses for these steps are HTTP 400 with an `x-amzn-errortype` whose error shape is not `ValidationException`; recorded behavior only for the shape's identity, and the fixed text vs. variable parts of the message are whatever that class words — the variable parts being the offending member name and the value taken from the request (`resourceArn`/`resourceOwnerAccount`), never a literal from one recording.
  Emulator: answers 400 with `x-amzn-errortype: ValidationException`. Replay detail, verbatim: `$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')` (divergence_key `service=access-analyzer|StartResourceScan|status=400->400|keys=$headers.x-amzn-errortype`; expected_status 400, actual_status 400, 4 affected steps). The handler builds these refusals as `StartResourceScanErrorModeled::ValidationException` from `crate::state::resource_arn_validation_exception()` and `crate::state::validate_account_id("resourceOwnerAccount", ...)`.
  Why: same consequence as cause 1 and on an operation whose only success signal is an empty 200 — a client that cannot distinguish "scan refused for a malformed input" by error class from an unexpected validation failure will either retry a request that can never succeed or surface the wrong failure to its caller.
  Fix: StartResourceScan's validation path in the operation handler plus the shared refusal constructors in the crate's state module that it calls, and the error serializer that stamps `x-amzn-errortype`.
  Traces: accessanalyzer-start-resource-scan-validation-errors#task#3, #task#4, #task#5, #task#6.

Note: the one open Access Analyzer issue (20261127T121250Z-accessanalyzer-validatepolicy-dynamodb-finding-details-wording) is about ValidatePolicy findingDetails wording and does not cover either cause here; neither cluster was reported as owned or stub-blocked by the replay.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up true, bootstrap_signal false, 85 steps, 69 passed, 16 mismatched, score 81.2%). Two divergence clusters, both service `access-analyzer`, both verdict `mismatch`, both with empty `stub_path` and empty `owned_by`.

Cluster 1 — operation ListFindings, fixture `accessanalyzer-list-findings-sort-order-enum`, step `task#6`, affected `[accessanalyzer-list-findings-sort-order-enum#task#6, accessanalyzer-list-findings-sort-order-enum#task#7]` (affected_count 2):
  expected_status 400, actual_status 400
  detail: `$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')`
  divergence_key: `service=access-analyzer|ListFindings|status=400->400|keys=$headers.x-amzn-errortype`
  Expected: `x-amzn-errortype` naming the error shape the recorded 400 carries for an out-of-enum `sort.orderBy` (asserted by shape, literal not asserted).
  Actual: `x-amzn-errortype: ValidationException`.

Cluster 2 — operation StartResourceScan, fixture `accessanalyzer-start-resource-scan-validation-errors`, step `task#3`, affected `[accessanalyzer-start-resource-scan-validation-errors#task#3, #task#4, #task#5, #task#6]` (affected_count 4):
  expected_status 400, actual_status 400
  detail: `$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')`
  divergence_key: `service=access-analyzer|StartResourceScan|status=400->400|keys=$headers.x-amzn-errortype`
  Expected: `x-amzn-errortype` naming the error shape the recorded 400 carries for these malformed inputs.
  Actual: `x-amzn-errortype: ValidationException`.

In both clusters only the `$headers.x-amzn-errortype` key diverged — the HTTP status and the response body matched the recording — so the divergence is exactly the error shape the header names.

Model citations (services/service-com-amazonaws-accessanalyzer-accessanalyzer/smithy-model/com-amazonaws-accessanalyzer-accessanalyzer.json): service AccessAnalyzer 2019-11-01, protocol restJson1, sigv4Name/arnNamespace `access-analyzer`; `OrderBy` = string enum [ASC, DESC]; `SortCriteria` = {attributeName: String, orderBy: OrderBy}; `ValidationException` httpError 400 with required `message` and required `reason` (ValidationExceptionReason [unknownOperation, cannotParse, fieldValidationFailed, other, notSupported]) and optional `fieldList`; ListFindings and StartResourceScan each model exactly one 400 error, `ValidationException`.

Emulator code: services/service-com-amazonaws-accessanalyzer-accessanalyzer/src/ops/list_findings.rs (`sort_order`, which documents that an out-of-enum `orderBy` "is already refused before this handler runs") and services/service-com-amazonaws-accessanalyzer-accessanalyzer/src/ops/start_resource_scan.rs lines 188-208 (`resource_arn_validation_exception()` and `validate_account_id("resourceOwnerAccount", ...)` both raised as `ValidationException`).

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from the checkout (`cargo run -p aws-emulator-router`).
2. Replay the wire corpus `simparity-wire-aws-v1` (replay_wire_corpus). Both clusters below reproduce on every replay; no other service diverged.
3. Cause 1 — POST /finding (ListFindings) against the emulator with a valid stored external-access `analyzerArn` and a `sort` whose `orderBy` is a value outside the `OrderBy` enum (anything other than ASC or DESC), e.g. body `{"analyzerArn": "<stored analyzer arn>", "sort": {"attributeName": "id", "orderBy": "<not-in-enum>"}}`. Inspect the response's `x-amzn-errortype` header: the emulator returns 400 with `ValidationException`, where the recorded AWS response's header names a different error shape. Fixture `accessanalyzer-list-findings-sort-order-enum`, steps `task#6` and `task#7`.
4. Cause 2 — POST /resource/scan (StartResourceScan) with a valid `analyzerArn` and an input that fails this operation's validation: a `resourceArn` that satisfies the modelled pattern but names no scannable resource type, or a `resourceOwnerAccount` that is not a 12-digit account id. Inspect `x-amzn-errortype`: the emulator returns 400 with `ValidationException`, where the recording names a different error shape. Fixture `accessanalyzer-start-resource-scan-validation-errors`, steps `task#3` through `task#6`.
5. In both cases compare only the `x-amzn-errortype` header against the fixture — status and body already match, so that header is the sole divergence to close.
