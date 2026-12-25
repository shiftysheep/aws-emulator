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
Issue-Commit: 9f3889717bd853ec359cb4ab2b16abf9023cfbb9

# access-analyzer restJson1 error responses carry a Coral-qualified x-amzn-errortype

> _Note: this issue was identified against the code base at commit `9f3889717bd853ec359cb4ab2b16abf9023cfbb9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListFindings

## Description
Two causes, both the same defect in how the access-analyzer emulator serializes the `x-amzn-errortype` header on modelled client errors: it appends the Coral/awsQuery-style namespace qualifier `:http://internal.amazon.com/coral/com.amazonaws.accessanalyzer/` to the error shape name. AccessAnalyzer is a restJson1 service, where that header must carry the bare error shape name and nothing else. This issue bundles 2 causes; both must be closed before submitting.

Cause 1 of 2: ListFindings validation error header (fixture accessanalyzer-list-findings-sort-order-enum, step task#6; cluster also covers task#7).
  AWS: Smithy: service AccessAnalyzer (2019-11-01), protocols [restJson1], arnNamespace `access-analyzer`; ListFindings POST /finding with modelled error ValidationException (errorKind client, httpError 400, required members `message` and `reason` of ValidationExceptionReason, optional `fieldList`). Under restJson1 a modelled error is returned with the HTTP status from its @httpError and the discriminating header `x-amzn-errortype` set to the error shape's name alone — for this error the single token `ValidationException`. No namespace suffix, no URI, no `:` separator is part of the restJson1 error-type token; the Coral-qualified `Shape:http://internal.amazon.com/coral/<namespace>/` form belongs to the awsQuery/Coral family, not to restJson1. The recorded response for this step is HTTP 400 with the shaped error-type token (the fixture asserts the token's shape, reported as `<shaped-not-asserted>`, rather than one run's literal).
  Emulator: returns the correct status 400, but emits `x-amzn-errortype: ValidationException:http://internal.amazon.com/coral/com.amazonaws.accessanalyzer/`. Replay verdict `mismatch`, key `$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException:http://internal.amazon.com/coral/com.amazonaws.accessanalyzer/')`; expected_status 400, actual_status 400, so only the header diverges.
  Why: a client keys its error classification off `x-amzn-errortype`. Any consumer that compares the header to the modelled shape name exactly — an SDK error-code equality test, a retry/catch policy matched on `ValidationException`, a proxy or log pipeline recording the error code, or any non-AWS-SDK HTTP client — sees the error code as the whole qualified string and fails to recognise ValidationException. It then surfaces an unknown/unmodelled error instead of the modelled validation failure, so the `reason`/`fieldList` detail is never reached and a bad SortCriteria looks like an opaque 400.
  Fix: the access-analyzer error serializer — the shared restJson1 error-response path that writes the `x-amzn-errortype` header. It must write the error shape's unqualified name; the Coral namespace qualifier must not be appended for a restJson1 service.
  Traces: accessanalyzer-list-findings-sort-order-enum#task#6 (cluster also: accessanalyzer-list-findings-sort-order-enum#task#7).

Cause 2 of 2: StartResourceScan validation error header (fixture accessanalyzer-start-resource-scan-validation-errors, step task#3; cluster also covers task#4, task#5, task#6).
  AWS: Smithy: StartResourceScan POST /resource/scan, required input members `analyzerArn` (pattern ^[^:]*:[^:]*:[^:]*:[^:]*:[^:]*:analyzer/.{1,255}$) and `resourceArn` (pattern ^arn:[^:]*:[^:]*:[^:]*:[^:]*:.*$); modelled error ValidationException (client, httpError 400). As above, restJson1 requires `x-amzn-errortype` to be the bare shape name `ValidationException`. The recorded responses for these steps are HTTP 400 with that shaped token.
  Emulator: same defect on this operation — status 400 is right, but the header is `x-amzn-errortype: ValidationException:http://internal.amazon.com/coral/com.amazonaws.accessanalyzer/`. Replay verdict `mismatch`, same `$headers.x-amzn-errortype` shape_mismatch detail, across all four validation steps of the fixture.
  Why: identical client impact, and it reproduces across every malformed-input case of the operation rather than one input, so a caller validating analyzerArn/resourceArn rejection cannot distinguish a modelled validation failure from an unknown service error on any of them.
  Fix: the same access-analyzer restJson1 error serializer; the header must be emitted unqualified for every modelled error of the service, not patched per operation.
  Traces: accessanalyzer-start-resource-scan-validation-errors#task#3 (cluster also: task#4, task#5, task#6).

Note on existing issues: open issues 20261215T073144Z-datazone-... and 20261217T202116Z-kinesis-video-signaling-... concern `x-amzn-errortype` on other services (datazone, kinesis-video-signaling) and do not cover access-analyzer; neither divergence here was reported as owned or stub-blocked by the replay.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up true, bootstrap_signal false, score 81.2%).

Cause 1 — fixture accessanalyzer-list-findings-sort-order-enum, step task#6, operation ListFindings, service access-analyzer, verdict mismatch, affected_count 2:
  expected_status 400 / actual_status 400
  detail: $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException:http://internal.amazon.com/coral/com.amazonaws.accessanalyzer/')
  Expected header value: `ValidationException` (bare restJson1 error-type token; fixed text is the shape name, there is no variable part).
  Actual header value: `ValidationException:http://internal.amazon.com/coral/com.amazonaws.accessanalyzer/` — the shape name followed by a Coral namespace qualifier that restJson1 does not define.
  divergence_key: service=access-analyzer|ListFindings|status=400->400|keys=$headers.x-amzn-errortype

Cause 2 — fixture accessanalyzer-start-resource-scan-validation-errors, step task#3, operation StartResourceScan, service access-analyzer, verdict mismatch, affected_count 4 (task#3, task#4, task#5, task#6):
  expected_status 400 / actual_status 400
  detail: $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException:http://internal.amazon.com/coral/com.amazonaws.accessanalyzer/')
  divergence_key: service=access-analyzer|StartResourceScan|status=400->400|keys=$headers.x-amzn-errortype

Model evidence (services/service-com-amazonaws-accessanalyzer-accessanalyzer/smithy-model/com-amazonaws-accessanalyzer-accessanalyzer.json):
  service_info: protocols ['restJson1'], sdk_id AccessAnalyzer, version 2019-11-01, sigv4Name access-analyzer, common_errors include ValidationException.
  ValidationException: structure, errorKind client, httpError 400, members message (required), reason (required, ValidationExceptionReason), fieldList.
  ListFindings: POST /finding, errors include ValidationException @httpError 400.
  StartResourceScan: POST /resource/scan, errors include ValidationException @httpError 400.

In both causes the HTTP status and the error shape are correct; the sole divergence is the extra `:http://internal.amazon.com/coral/com.amazonaws.accessanalyzer/` qualifier on the error-type header.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture `accessanalyzer-list-findings-sort-order-enum`, step `task#6` — POST /finding (ListFindings) with a `sort` whose SortCriteria order value is not a member of the modelled enum. Inspect the response headers: status is 400 as expected, but `x-amzn-errortype` is `ValidationException:http://internal.amazon.com/coral/com.amazonaws.accessanalyzer/` instead of `ValidationException`. Step `task#7` of the same fixture reproduces it.
4. Cause 2: replay fixture `accessanalyzer-start-resource-scan-validation-errors`, step `task#3` — POST /resource/scan (StartResourceScan) with input that violates the required analyzerArn/resourceArn constraints. Same result: 400 with the Coral-qualified `x-amzn-errortype`. Steps `task#4`, `task#5` and `task#6` of that fixture reproduce it.
5. Expected in both: `x-amzn-errortype: ValidationException` — the unqualified error shape name, as restJson1 requires.
