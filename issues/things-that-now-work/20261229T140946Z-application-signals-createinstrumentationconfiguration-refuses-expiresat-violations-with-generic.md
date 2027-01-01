Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-signals.breakpoint-expiry-outside-window-rejected application-signals.probe-with-expiry-rejected
Issue-Shape-Id: com.amazonaws.applicationsignals#ApplicationSignals
Issue-Key: application-signals.breakpoint-expiry-outside-window-rejected|run#8|AssertionError|assert (code, message) == ("ValidationException", expected), (
Issue-Key: application-signals.probe-with-expiry-rejected|run#8|AssertionError|assert (code, message) == ("ValidationException", "expiresAt is not supported for PROBE instrumentation type."), (
Issue-Finder-Service: com.amazonaws.applicationsignals#ApplicationSignals
Issue-Trace-Services: com.amazonaws.applicationsignals#ApplicationSignals
Issue-Commit: 1b9141039065f1dec25a3839dc0bc7321450b856

# application-signals CreateInstrumentationConfiguration refuses ExpiresAt violations with generic Smithy constraint text instead of AWS's expiresAt sentences

> _Note: this issue was identified against the code base at commit `1b9141039065f1dec25a3839dc0bc7321450b856`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInstrumentationConfiguration

## Description
Two distinct causes, both application-signals, both on CreateInstrumentationConfiguration's ExpiresAt validation. In both the emulator refuses correctly (error code ValidationException, HTTP 400, and the refused create stores nothing — the follow-up GetInstrumentationConfiguration correctly answers ResourceNotFoundException), but it renders the refusal as the generic aggregated Smithy constraint-violation sentence ("N validation error(s) detected: Value at '<path>' failed to satisfy constraint: <clause>") rather than the bespoke, rule-specific sentence AWS words for these two rules. The error message is a requirement, so each is a defect. NOTE: this is NOT covered by the open issue 20261229T120301Z-application-signals-validationexception-messages-diverge-from-aws-wording, which concerns the OPPOSITE direction on OTHER operations (GetService / CreateServiceLevelObjective / ListServiceLevelObjectives / UntagResource / ListServices collection-member paths, where AWS uses the aggregated format and the emulator does not); here AWS uses a plain sentence and the emulator substitutes the aggregated format. It is also unrelated to the two open CreateServiceLevelObjective ConflictException issues (409 wording). Two causes must be closed before submitting.

=== Cause 1 of 2: the BREAKPOINT expiry-window refusal is worded as a Smithy range constraint ===
AWS: recorded behavior only — Smithy states nothing about an ExpiresAt window (CreateInstrumentationConfiguration.ExpiresAt is an unconstrained Timestamp member; the only modeled grounding is error ValidationException with httpError 400). The recording shows that for InstrumentationType=BREAKPOINT the expiry must lie between 5 minutes and 24 hours ahead of the request time, and that a value outside it is refused with HTTP 400, error code ValidationException, and a plain sentence naming the rule: below the floor, "expiresAt must be at least 5 minutes in the future for BREAKPOINT type."; above the ceiling, "expiresAt must be at most 24 hours in the future for BREAKPOINT type." Each message is entirely FIXED text — the wire member name 'expiresAt', the bound as the rule states it (5 minutes / 24 hours) and the instrumentation type word are part of the sentence, and NO value from the request (not the submitted timestamp, not the computed delta, not the request time) is interpolated. An in-window expiry (e.g. 3 hours ahead) is accepted and the exact timestamp sent is stored and read back unchanged.
Emulator: answers ValidationException with "1 validation error detected: Value at 'expiresAt' failed to satisfy constraint: Member must have value greater than or equal to 300 seconds after the time of the request" — the aggregated Smithy constraint frame wrapped around a seconds-expressed restatement of the floor, instead of AWS's sentence. (The ceiling case is in the same check and the same validator; the check asserts the floor first and stops there, so the 24-hour wording must be corrected alongside it.)
Why: a client or test that matches AWS's documented refusal sentence — or that surfaces it to a user to explain which window the expiry must fall in — never matches against the emulator, and the emulator's text frames an API-level business rule as a generic member constraint, so error-mapping code that routes generic constraint violations differently from rule violations takes the wrong branch.
Fix: CreateInstrumentationConfiguration's request validation for ExpiresAt — emit the rule-specific sentence for each bound rather than routing the window check through the shared Smithy constraint-message serializer.
Traces: application-signals.breakpoint-expiry-outside-window-rejected.

=== Cause 2 of 2: the PROBE "expiry not supported" refusal is worded as a Smithy nullability constraint ===
AWS: recorded behavior only — the model marks ExpiresAt optional for every InstrumentationType and states no PROBE exclusion; the modeled grounding is again ValidationException, httpError 400. The recording shows a PROBE is permanent, so any CreateInstrumentationConfiguration with InstrumentationType=PROBE and an ExpiresAt present is refused with HTTP 400, error code ValidationException, and the message "expiresAt is not supported for PROBE instrumentation type." — entirely fixed text, with the wire member name 'expiresAt' and the type word PROBE as part of the sentence and nothing interpolated from the request. The same request without ExpiresAt is created as a PROBE with no ExpiresAt in the response and a 16-hex-digit LocationHash.
Emulator: answers ValidationException with "1 validation error detected: Value at 'expiresAt' failed to satisfy constraint: Member must be null for a PROBE instrumentation configuration" — the aggregated Smithy frame around an invented nullability clause, instead of AWS's sentence.
Why: same client impact as Cause 1 — the sentence a client asserts on or displays is absent, and a per-type API rule is reported as a generic member constraint.
Fix: CreateInstrumentationConfiguration's request validation for the PROBE/ExpiresAt exclusion — emit the plain unsupported-member sentence instead of the shared constraint-message serializer's output.
Traces: application-signals.probe-with-expiry-rejected.

## Evidence
Replay of behavioral suite simparity-behavioral-aws-v1 against the emulator built from this checkout: 27/29 passed; the 2 failures are both application-signals and both listed below. Both are [mismatch] — the emulator answered, with the right error code and a 4xx, but the wrong message. Expected values are AWS's recorded wording as asserted by the checks; actual values are the emulator's.

Cause 1 — CreateInstrumentationConfiguration, check application-signals.breakpoint-expiry-outside-window-rejected (ValidationException -> ValidationException; only the message diverges):
  expected Error.Message: "expiresAt must be at least 5 minutes in the future for BREAKPOINT type."
  actual   Error.Message: "1 validation error detected: Value at 'expiresAt' failed to satisfy constraint: Member must have value greater than or equal to 300 seconds after the time of the request"
  (assertion: check_application_signals_breakpoint_expiry_outside_window_rejected.py line 87, `assert (code, message) == ("ValidationException", expected)`, for an expiry 2 minutes ahead. The same check's second expectation, for an expiry 25 hours ahead, is "expiresAt must be at most 24 hours in the future for BREAKPOINT type." and is not reached because the floor case fails first.)

Cause 2 — CreateInstrumentationConfiguration, check application-signals.probe-with-expiry-rejected (ValidationException -> ValidationException; only the message diverges):
  expected Error.Message: "expiresAt is not supported for PROBE instrumentation type."
  actual   Error.Message: "1 validation error detected: Value at 'expiresAt' failed to satisfy constraint: Member must be null for a PROBE instrumentation configuration"
  (assertion: check_application_signals_probe_with_expiry_rejected.py line 77.)

Model grounding (smithy_query on services/service-com-amazonaws-applicationsignals-applicationsignals/smithy-model/com-amazonaws-applicationsignals-applicationsignals.json): CreateInstrumentationConfiguration input member ExpiresAt targets Timestamp with NO length/range constraint and is not required; InstrumentationType is a required enum; modeled errors include ValidationException (errorKind client, httpError 400). The model therefore states neither the 5-minute/24-hour window nor the PROBE exclusion — both rules, and both of AWS's sentences, are recorded behavior only. The emulator already enforces both rules and already stores nothing on refusal; only the wording is wrong.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay behavioral suite simparity-behavioral-aws-v1; both causes reproduce as message mismatches on a correctly-coded ValidationException.
3. Per cause, individually:
   a. Cause 1 — CreateInstrumentationConfiguration with InstrumentationType=BREAKPOINT, SignalType=SNAPSHOT, a CodeLocation Location, a CaptureConfiguration, and ExpiresAt set 2 minutes after the request time. Expect HTTP 400 / ValidationException with exactly "expiresAt must be at least 5 minutes in the future for BREAKPOINT type."; observe the "1 validation error detected: Value at 'expiresAt' failed to satisfy constraint: Member must have value greater than or equal to 300 seconds after the time of the request" sentence. Repeat with ExpiresAt 25 hours ahead and expect "expiresAt must be at most 24 hours in the future for BREAKPOINT type.". Confirm the regression guard still holds: GetInstrumentationConfiguration on the same key answers ResourceNotFoundException "The requested instrumentation configuration does not exist.", and a create with ExpiresAt 3 hours ahead succeeds and returns/reads back that exact timestamp. Check application-signals.breakpoint-expiry-outside-window-rejected.
   b. Cause 2 — CreateInstrumentationConfiguration with InstrumentationType=PROBE, SignalType=SNAPSHOT, a CodeLocation Location, a CaptureConfiguration, and any ExpiresAt (e.g. 1 hour ahead). Expect HTTP 400 / ValidationException with exactly "expiresAt is not supported for PROBE instrumentation type."; observe the "...Member must be null for a PROBE instrumentation configuration" sentence. Confirm the guards still hold: the key reads back as ResourceNotFoundException, and the same request WITHOUT ExpiresAt creates a PROBE with no ExpiresAt and a 16-hex-digit LocationHash that the read returns unchanged. Check application-signals.probe-with-expiry-rejected.
