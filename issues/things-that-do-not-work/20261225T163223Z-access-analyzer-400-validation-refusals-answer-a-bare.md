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
Issue-Commit: fec535315b82d4616d07e0d553690d6ff75766f5

# access-analyzer: 400 validation refusals answer a bare x-amzn-errortype token instead of the recorded error-type value

> _Note: this issue was identified against the code base at commit `fec535315b82d4616d07e0d553690d6ff75766f5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListFindings

## Description
2 causes. Both are the SAME fault seen on two operations: when IAM Access Analyzer refuses a request at the input-validation layer with HTTP 400, the emulator stamps the response's `x-amzn-errortype` header with the bare token `ValidationException`, which is not the value shape the recorded AWS responses carry for this error class. The status code (400) and the choice of error family are right in both cases; it is the identity carried on the wire that diverges, so every one of these refusals is reported as a shape mismatch on `$headers.x-amzn-errortype` while the rest of the response matches.

Cause 1 of 2: ListFindings, an out-of-range value for the `sort` ordering member.
  AWS: Smithy (com.amazonaws.accessanalyzer#ListFindings) — POST /finding, input ListFindingsRequest with `sort` -> SortCriteria, and modelled error `ValidationException` @httpError 400 ("Validation exception error"). The model declares the error SHAPE and its status, and says nothing about the serialized `x-amzn-errortype` value, so for the header this is recorded behavior only: the corpus asserts that header by shape rather than as a literal (`<shaped-not-asserted>`), and the recorded AWS value does NOT have the shape of the bare token `ValidationException`. Hypothesis (stated by neither the model nor the recording): this service's validation layer emits the compound Coral form `ValidationException:<validation-namespace-uri>`, whose trailing namespace is exactly the volatile part the corpus declines to assert literally.
  Emulator: answers 400 with `x-amzn-errortype: ValidationException` — detail `$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')`. Cluster of 2 steps (task#6, task#7).
  Why: a client that routes on the raw `x-amzn-errortype` header rather than on the parsed body — a proxy, a gateway, an SDK error-shape resolver fed the header, a recorded-wire assertion — does not see the value AWS sends for a validation refusal, so error dispatch and any header-based retry/alarm classification keyed to that value never fires, even though the parsed exception name happens to be the same.
  Fix: the error serializer that writes the protocol's error-identity header for restJson1 refusals raised by this service's input-validation stage (the ListFindings error channel's serialization of `ValidationException`), not the handler's decision to refuse.
  Traces: accessanalyzer-list-findings-sort-order-enum#task#6, accessanalyzer-list-findings-sort-order-enum#task#7.

Cause 2 of 2: StartResourceScan, the operation's validation refusals.
  AWS: Smithy (com.amazonaws.accessanalyzer#StartResourceScan) — POST /resource/scan, required `analyzerArn` (AnalyzerArn, pattern ^[^:]*:[^:]*:[^:]*:[^:]*:[^:]*:analyzer/.{1,255}$) and required `resourceArn` (ResourceArn, pattern ^arn:[^:]*:[^:]*:[^:]*:[^:]*:.*$), modelled error `ValidationException` @httpError 400. As above, the model fixes the error shape and status but not the header value; for the header this is recorded behavior only — the corpus asserts it by shape and the recorded value does not match the bare token `ValidationException`.
  Emulator: answers 400 with `x-amzn-errortype: ValidationException` for all four recorded validation refusals — detail `$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')`. Cluster of 4 steps (task#3..task#6).
  Why: same consequence as cause 1, on the operation whose entire failure surface for malformed input is this one error — a caller validating its ARNs against the service sees an error identity on the wire AWS does not send.
  Fix: the same error-identity serialization, reached through the StartResourceScan error channel (`services/service-com-amazonaws-accessanalyzer-accessanalyzer/src/ops/start_resource_scan.rs` returns `StartResourceScanErrorModeled::ValidationException` from `crate::state::resource_arn_validation_exception` / `crate::state::validate_account_id`; the divergence is in how that modelled error is written to the wire, not in which error is chosen).
  Traces: accessanalyzer-start-resource-scan-validation-errors#task#3 (representative), #task#4, #task#5, #task#6.

No open issue covers access-analyzer (a keyword listing for 'access-analyzer' returns none), so both causes are net-new.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200, 85 steps, 69 passed, score 81.2%) reports exactly 2 divergence clusters, both access-analyzer, both verdict=mismatch:

1) fixture_id=accessanalyzer-list-findings-sort-order-enum, step_key=task#6, operation=ListFindings,
   expected_status=400, actual_status=400,
   detail: "$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')",
   affected (2): accessanalyzer-list-findings-sort-order-enum#task#6, #task#7.

2) fixture_id=accessanalyzer-start-resource-scan-validation-errors, step_key=task#3, operation=StartResourceScan,
   expected_status=400, actual_status=400,
   detail: "$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')",
   affected (4): accessanalyzer-start-resource-scan-validation-errors#task#3, #task#4, #task#5, #task#6.

Expected (AWS, per recording): HTTP 400 whose `x-amzn-errortype` header carries the value shape the recorded validation refusal carries — a value the corpus asserts by shape, which the bare token does not satisfy. Fixed text of the header is the error name `ValidationException`; the part the corpus will not assert literally is the remainder of the value (the validation namespace), which is environment/namespace data and not a per-request value.
Actual (emulator): HTTP 400 with `x-amzn-errortype: ValidationException` exactly, in all 6 steps.
Everything else about these responses matched — the status, the body and the remaining headers — so the divergence is isolated to the serialized error identity.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from the checkout.
2. Replay trace set simparity-wire-aws-v1 (replay_wire_corpus) and read the two divergence clusters.
3. Cause 1: replay fixture accessanalyzer-list-findings-sort-order-enum, step task#6 — POST /finding to the access-analyzer endpoint with a valid `analyzerArn` and a `sort` whose ordering value is outside the modelled enum. Observe the response is 400 with header `x-amzn-errortype: ValidationException` rather than the recorded error-type value. Step task#7 is the same cause.
4. Cause 2: replay fixture accessanalyzer-start-resource-scan-validation-errors, step task#3 — POST /resource/scan with a `resourceArn` the operation refuses. Observe the same bare `x-amzn-errortype: ValidationException`. Steps task#4, task#5 and task#6 of that fixture are the same cause.
5. Compare each response's `x-amzn-errortype` against the fixture's recorded assertion for that header; the status (400) and body already match.
