Issue-Source: trace-sweep-divergence
Issue-Trace: mediatailor-function-type-enum-refused-then-stored
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mediatailor-function-type-enum-refused-then-stored
Issue-Shape-Id: com.amazonaws.mediatailor#MediaTailor
Issue-Key: mediatailor|PutFunction|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.mediatailor#MediaTailor
Issue-Trace-Services: com.amazonaws.mediatailor#MediaTailor
Issue-Commit: 79b043d55b208a52320e41375f997d370ae21b49

# mediatailor PutFunction FunctionType validation message omits GRACENOTE_TMS_LOOKUP and drops the configuration-mismatch clause

> _Note: this issue was identified against the code base at commit `79b043d55b208a52320e41375f997d370ae21b49`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutFunction

## Description
PutFunction rejects an unmodelled FunctionType with the right HTTP status (400) and the right general message shape, but the message body it emits is not the message AWS emits. There is one root cause surface — the validation message assembled by the PutFunction request validator — with two distinct defects in it.

Cause 1 of 2: the accepted-value list in the message is short by one value.
  AWS: when FunctionType is not one of the accepted values, MediaTailor answers HTTP 400 and the message enumerates the complete accepted set. The recorded response enumerates nine values: "functionType must be one of [HTTP_REQUEST, AWS_SERVICE_REQUEST, CUSTOM_OUTPUT, CONCURRENT_EXECUTOR, SEQUENTIAL_EXECUTOR, VAST_REQUEST, HLS_TAG_PROCESSOR, DASH_NODE_PROCESSOR, GRACENOTE_TMS_LOOKUP], got '<value>'". Fixed text: "functionType must be one of [", the bracketed value list, "], got '" and the closing quote; the only variable part is <value>, the FunctionType string taken verbatim from the request. Smithy: PutFunction.FunctionType -> enum FunctionType, required; the on-disk model (services/service-com-amazonaws-mediatailor-mediatailor/smithy-model/com-amazonaws-mediatailor-mediatailor.json) lists only eight values and does NOT contain GRACENOTE_TMS_LOOKUP, so for that ninth value this is recorded behavior only — the live service knows a value the bundled model predates.
  Emulator: returns 400 with the same template but an eight-value list, omitting GRACENOTE_TMS_LOOKUP: "functionType must be one of [HTTP_REQUEST, AWS_SERVICE_REQUEST, CUSTOM_OUTPUT, CONCURRENT_EXECUTOR, SEQUENTIAL_EXECUTOR, VAST_REQUEST, HLS_TAG_PROCESSOR, DASH_NODE_PROCESSOR], got 'LAMBDA_INVOKE'".
  Why: a client that parses the advertised value set (or a user reading the error) is told GRACENOTE_TMS_LOOKUP is not a legal function type. Worse, an emulator that derives acceptance from that same list will REJECT a PutFunction carrying FunctionType=GRACENOTE_TMS_LOOKUP that real MediaTailor accepts, so a valid workload cannot be exercised at all.
  Fix: the PutFunction input validation for FunctionType — the accepted-value set used both to admit the request and to render the message must include GRACENOTE_TMS_LOOKUP (extend the emulator's FunctionType value set; the bundled Smithy enum is stale).

Cause 2 of 2: the per-FunctionType configuration-member check is missing, so the second validation clause never appears.
  AWS: MediaTailor validates the FunctionType and the supplied configuration member together and reports BOTH failures in one 400 message, the clauses joined by ", ". The recorded response is "... got '<value>', customOutputConfiguration must not be provided for FunctionType '<value>'" — i.e. a configuration member that does not belong to the requested FunctionType is itself an error. Fixed text: "<member> must not be provided for FunctionType '" plus the closing quote; the variable parts are <member> (the offending configuration member name from the request, lower-camel on the wire, e.g. customOutputConfiguration) and <value> (the FunctionType from the request). Smithy: PutFunction's input carries one optional configuration member per function type (HttpRequestConfiguration, AwsServiceRequestConfiguration, CustomOutputConfiguration, ConcurrentExecutorConfiguration, SequentialExecutorConfiguration, VastRequestConfiguration, HlsTagProcessorConfiguration, DashNodeProcessorConfiguration) and models no structural exclusivity between them, so the pairing rule and this clause are recorded behavior only.
  Emulator: emits only the functionType clause and stops; the ", customOutputConfiguration must not be provided for FunctionType '<value>'" clause is absent from the message entirely, on both the initial refusal (task#1) and the repeat (task#5).
  Why: a client is told only that the type is wrong and never that its configuration member is also wrong. After fixing the type it gets a second, surprise 400 against AWS, and against the emulator it gets silent acceptance of a configuration member that does not belong to the function type — the stored function then differs between AWS and the emulator. Validation-error tests that assert on the full message text fail.
  Fix: the PutFunction validation component — add the FunctionType/configuration-member pairing check and make the validator accumulate all violations into one comma-joined message rather than returning on the first.

No open issue covers PutFunction; the nearest mediatailor message issues (20261230T134036Z-mediatailor-source-location-child-not-found-messages-and.md and 20261230T225440Z-mediatailor-getplaybackconfiguration-not-found-message-is-emulator-authored.md) are about not-found messages on other operations and do not carry this replay key.

## Evidence
Replay of fixture mediatailor-function-type-enum-refused-then-stored, step task#1 (cluster also covers task#5), verdict=mismatch, expected_status=400, actual_status=200->400 (status matches; body diverges).
$.message value_mismatch:
  expected: "functionType must be one of [HTTP_REQUEST, AWS_SERVICE_REQUEST, CUSTOM_OUTPUT, CONCURRENT_EXECUTOR, SEQUENTIAL_EXECUTOR, VAST_REQUEST, HLS_TAG_PROCESSOR, DASH_NODE_PROCESSOR, GRACENOTE_TMS_LOOKUP], got 'LAMBDA_INVOKE', customOutputConfiguration must not be provided for FunctionType 'LAMBDA_INVOKE'"
  actual:   "functionType must be one of [HTTP_REQUEST, AWS_SERVICE_REQUEST, CUSTOM_OUTPUT, CONCURRENT_EXECUTOR, SEQUENTIAL_EXECUTOR, VAST_REQUEST, HLS_TAG_PROCESSOR, DASH_NODE_PROCESSOR], got 'LAMBDA_INVOKE'"
Differences: (a) GRACENOTE_TMS_LOOKUP missing from the accepted-value list; (b) the whole second clause about the configuration member that does not match the FunctionType is missing.
Model cross-check (smithy_query, services/service-com-amazonaws-mediatailor-mediatailor/smithy-model/com-amazonaws-mediatailor-mediatailor.json): enum FunctionType = [HTTP_REQUEST, AWS_SERVICE_REQUEST, CUSTOM_OUTPUT, CONCURRENT_EXECUTOR, SEQUENTIAL_EXECUTOR, VAST_REQUEST, HLS_TAG_PROCESSOR, DASH_NODE_PROCESSOR] (8 values, no GRACENOTE_TMS_LOOKUP); PutFunction http = PUT /function/{FunctionId}, FunctionType required, one optional configuration member per type, no modeled errors. 'LAMBDA_INVOKE' is the request's value filling the template, not part of the requirement.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture mediatailor-function-type-enum-refused-then-stored.
2. Step task#1 issues PUT /function/{FunctionId} with FunctionType set to a value outside the accepted set (the recording uses 'LAMBDA_INVOKE') while also supplying customOutputConfiguration, a configuration member that does not belong to that FunctionType.
3. Compare the 400 response body's $.message against the recording: the emulator's list omits GRACENOTE_TMS_LOOKUP and the message stops after the functionType clause instead of appending ", customOutputConfiguration must not be provided for FunctionType '<value>'".
4. Step task#5 repeats the same refusal and diverges identically.
5. Additionally: PUT /function/{FunctionId} with FunctionType=GRACENOTE_TMS_LOOKUP — the emulator refuses a value real MediaTailor accepts.
