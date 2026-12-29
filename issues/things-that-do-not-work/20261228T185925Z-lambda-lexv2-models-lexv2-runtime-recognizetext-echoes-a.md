Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__lexv2-models__lexv2-runtime.code-hook-list-shaped-reply-for-a-single-valued-slot-is-stored-as-a-scalar-value
Issue-Key: lambda__lexv2-models__lexv2-runtime.code-hook-list-shaped-reply-for-a-single-valued-slot-is-stored-as-a-scalar-value|run#31|AssertionError|assert set(craft) == {"value"} and craft["value"]["interpretedValue"] == "rowboat", (
Issue-Finder-Service: com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2 com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0
Issue-Commit: 378f53dd2edccc37de6a77c81da1bbfb878d5829

# lambda__lexv2-models__lexv2-runtime: RecognizeText echoes a `shape` member on a slot collapsed from a code hook's List-shaped reply — AWS returns the single-valued slot as `value` only

> _Note: this issue was identified against the code base at commit `378f53dd2edccc37de6a77c81da1bbfb878d5829`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RecognizeText

## Description
1 net-new root cause in this service.

Cause 1 of 1: when a Lambda code hook returns a single-valued slot wrapped in a List shape, the emulator collapses the slot to its one scalar value (correct) but then serializes a `shape` member alongside it in the RecognizeText response — and GetSession reads the same shape back out of the stored session state. AWS serves that collapsed slot as `value` alone.

AWS: Smithy (services/service-com-amazonaws-lexruntimev2-awsdeepsenseruntimeserviceapi2-0) structure `Slot` has members `value` (Value), `shape` (enum `Shape`: Scalar | List | Composite), `values` (list of Slot) and `subSlots`; `shape`'s own documentation states "When the shape value is List, it indicates that the values field contains a list of slot values. When the value is Scalar, it indicates that the value field contains a single value." All four members are optional. Recorded behavior: for a slot whose value elicitation is single-valued, a hook reply of {"shape": "List", "value": V, "values": [{"shape": "Scalar", "value": V}]} is normalised by Lex to the one scalar value, and the slot comes back in RecognizeText's sessionState.intent.slots as exactly {"value": {"originalValue": ..., "interpretedValue": ..., "resolvedValues": [...]}} — no `shape`, no `values` list — and GetSession reads back that same object. The slot's own values (originalValue / interpretedValue / resolvedValues taken from the hook's reply) are the variable part; the absent `shape` and `values` members are the rule.

Emulator: the slot is returned with an extra `shape` member set to "Scalar": the response carries {'value': {'originalValue': <hook value>, 'interpretedValue': <hook value>, 'resolvedValues': [<hook value>]}, 'shape': 'Scalar'} instead of just {'value': {...}}. The interpreted value itself, the intent state (Fulfilled) and the hook's messages are all correct; only the presence of `shape` on the collapsed slot diverges. The check's assertion `set(craft) == {"value"}` fails on the second key.

Why: a client that uses member presence to decide how to read a slot (the documented pattern is to index `values` only when `shape` is present and equal to "List", and to treat an absent `shape` as the plain scalar case) sees a slot shaped differently from AWS, and any client that round-trips a RecognizeText slot map back into PutSession / an UpdateSession-style call re-sends a `shape` AWS never emitted. Golden-response and schema-equality comparisons against recorded AWS traffic fail on the extra member.

Fix: the lex-runtime-v2 RecognizeText response serializer (and the session-state store it reads from, since GetSession returns the same object) — when a code-hook reply is normalised to a single scalar slot value, the resulting `Slot` must be emitted with `value` only and `shape`/`values` left unset, rather than stamping `shape: "Scalar"`. Note this is the OPPOSITE direction from the open issue 20261228T151232Z-lambda-lexv2-models-lexv2-runtime-the-lambda-code.md, which is about the INBOUND Lambda code-hook event omitting `shape`; that issue does not cover the outbound RecognizeText/GetSession serialization and neither does 20261226T005451Z-...-recognizeutterance-s-dialog.md or 20261225T043959Z-...-the-per-input-dialog-code-hook.md.

Traces: the failing check listed in trace_ids.

## Evidence
check lambda__lexv2-models__lexv2-runtime.code-hook-list-shaped-reply-for-a-single-valued-slot-is-stored-as-a-scalar-value (mismatch)

expected (AWS): RecognizeText sessionState.intent.slots["Craft"] == {"value": {"originalValue": "rowboat", "interpretedValue": "rowboat", "resolvedValues": ["rowboat"]}} — one scalar value, with no `shape` member and no `values` list; GetSession reads the identical object back.

actual (emulator): AssertionError: RecognizeText returned the slot as {'value': {'originalValue': 'rowboat', 'interpretedValue': 'rowboat', 'resolvedValues': ['rowboat']}, 'shape': 'Scalar'}, expected one scalar value whose interpreted value is the hook's 'rowboat', with no shape List and no values list

(The 'rowboat' value is this recording's slot value, filled in by the check's hook source; the requirement is the member set {value} only, not that literal string.)

Assertion site: check_lambda__lexv2_models__lexv2_runtime_code_hook_list_shaped_reply_for_a_single_valued_slot_is_stored_as_a_scalar_value.py line 260: `assert set(craft) == {"value"} and craft["value"]["interpretedValue"] == "rowboat"`.

Status/error: none — the call succeeds (HTTP 200); the divergence is in the response body's member set.

## Steps to Reproduce
1. Create a Lambda function whose handler fulfils the intent with the slot rewritten to one value wrapped in a List shape:
     slots = {"Craft": {"shape": "List", "value": V, "values": [{"shape": "Scalar", "value": V}]}}
   where V = {"originalValue": "rowboat", "interpretedValue": "rowboat", "resolvedValues": ["rowboat"]}, returning sessionState.dialogAction.type = "Close" and intent.state = "Fulfilled" plus one PlainText message.
2. lexv2-models: CreateBot / CreateBotLocale (en_US) / CreateSlotType "Craft" with values kayak|canoe|rowboat (TopResolution) / CreateIntent "RentBoat" with fulfillmentCodeHook enabled / CreateSlot "Craft" Required single-valued; BuildBotLocale and wait for Built.
3. Point the bot's TestBotAlias locale settings at the Lambda (codeHookInterfaceVersion 1.0), add the lex principal's lambda:InvokeFunction permission, wait for the alias to be Available.
4. lexv2-runtime RecognizeText(botId, botAliasId, localeId=en_US, sessionId=<new>, text="rent a kayak").
5. Inspect response sessionState.intent.slots["Craft"]: the emulator includes 'shape': 'Scalar' next to 'value'; AWS returns only 'value'. GetSession on the same sessionId returns the same over-populated slot.
