Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__lexv2-models__lexv2-runtime.code-hook-list-shaped-reply-for-a-single-valued-slot-is-stored-as-a-scalar-value
Issue-Key: lambda__lexv2-models__lexv2-runtime.code-hook-list-shaped-reply-for-a-single-valued-slot-is-stored-as-a-scalar-value|run#31|AssertionError|assert set(craft) == {"value"} and craft["value"]["interpretedValue"] == "rowboat", (
Issue-Finder-Service: com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2 com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0
Issue-Commit: 92f8b6cb262a1f5c92c297e86590f47d59d1f0c1

# lexv2-runtime: a single-valued slot is serialized with an explicit shape="Scalar" member that AWS omits, after a code hook replies with a List-shaped slot

> _Note: this issue was identified against the code base at commit `92f8b6cb262a1f5c92c297e86590f47d59d1f0c1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RecognizeText

## Description
One cause (Cause 1 of 1).

AWS: When a Lambda fulfillment code hook returns a slot wrapped in a List shape (`{"shape": "List", "value": <v>, "values": [{"shape": "Scalar", "value": <v>}]}`) for a slot that is modeled single-valued (slotConstraint Required, no multi-value setting), Lex V2 collapses it to one scalar value. The Slot it then returns from RecognizeText — and stores for GetSession — carries ONLY the `value` member: no `shape` and no `values`. Smithy (com.amazonaws.lexruntimev2#Slot): `value` -> Value, `shape` -> Shape enum [Scalar|List|Composite], `values` -> Values list, `subSlots` -> Slots map; all members are optional, and the `shape` doc states it exists to signal "When the shape value is List, it indicates that the values field contains a list of slot values" — i.e. Lex emits it to mark the list case, not the scalar case. Recorded behavior: a filled single-valued slot comes back as `{"value": {"originalValue": ..., "interpretedValue": ..., "resolvedValues": [...]}}` with no sibling members. (Reference the check cites: https://docs.aws.amazon.com/lexv2/latest/dg/lambda-common-structures.html)

Emulator: the collapse itself is right — the interpreted value is the hook's rewritten value and no `values` list is returned — but the emulator additionally emits an explicit `shape` member set to `"Scalar"`. RecognizeText returned the slot as `{'value': {'originalValue': 'rowboat', 'interpretedValue': 'rowboat', 'resolvedValues': ['rowboat']}, 'shape': 'Scalar'}` where AWS returns the `value`-only Slot. The same extra member is then read back by GetSession, since it is what the emulator persisted into session state. (Fixed text of the divergence is the member name `shape` and its value `Scalar`; `rowboat`, the originalValue/interpretedValue/resolvedValues contents and the slot name `Craft` are values taken from the request and the hook's reply, not part of the requirement.)

Why: a client that distinguishes multi-valued from single-valued fills by testing for the PRESENCE of `shape` (the idiomatic test, because AWS only sets it when it means List) classifies every scalar fill as shape-bearing, and a client that compares a returned/stored slot map for exact equality against an AWS-shaped payload — including SDK round-trip fixtures and session-state diffing — sees an unexpected member on every filled slot. No error is raised, so the divergence is silent.

Fix: the lexv2-runtime slot representation — where a code hook's reply slots are normalized/collapsed for a single-valued slot and written into session state, and the Slot serializer for RecognizeText/GetSession. The scalar case must leave `shape` unset rather than defaulting it to `Scalar`; `shape` should only be emitted for the List (and Composite) cases.

Traces: lambda__lexv2-models__lexv2-runtime.code-hook-list-shaped-reply-for-a-single-valued-slot-is-stored-as-a-scalar-value.

## Evidence
Check: [mismatch] lambda__lexv2-models__lexv2-runtime.code-hook-list-shaped-reply-for-a-single-valued-slot-is-stored-as-a-scalar-value

Assertion (check line 260):
  assert set(craft) == {"value"} and craft["value"]["interpretedValue"] == "rowboat"
AssertionError: RecognizeText returned the slot as {'value': {'originalValue': 'rowboat', 'interpretedValue': 'rowboat', 'resolvedValues': ['rowboat']}, 'shape': 'Scalar'}, expected one scalar value whose interpreted value is the hook's 'rowboat', with no shape List and no values list

Expected (AWS): sessionState.intent.slots['<slot>'] == {"value": {"originalValue": <v>, "interpretedValue": <v>, "resolvedValues": [<v>]}} — member set exactly {"value"}.
Actual (emulator): member set {"value", "shape"} with shape == "Scalar".
HTTP status 200 in both cases; this is a response-body member divergence, not an error-code divergence. GetSession reads back the same extra member because it is persisted in session state.

## Steps to Reproduce
1. Create a Lambda function whose handler fulfils the intent and rewrites the slot as a List-shaped slot:
     value = {"originalValue": "rowboat", "interpretedValue": "rowboat", "resolvedValues": ["rowboat"]}
     slots = {"Craft": {"shape": "List", "value": value, "values": [{"shape": "Scalar", "value": value}]}}
   returning sessionState.dialogAction.type=Close, intent.state=Fulfilled and one PlainText message.
2. lexv2-models: CreateBot, CreateBotLocale(en_US), CreateSlotType 'Craft' with TopResolution over [kayak, canoe, rowboat], CreateIntent 'RentBoat' with fulfillmentCodeHook.enabled=true, CreateSlot 'Craft' with slotConstraint=Required, UpdateIntent with the slot priority, BuildBotLocale and wait for Built.
3. Attach the function to TestBotAlias via UpdateBotAlias botAliasLocaleSettings[en_US].codeHookSpecification.lambdaCodeHook (codeHookInterfaceVersion 1.0) and wait for Available.
4. lexv2-runtime RecognizeText(botId, botAliasId, localeId=en_US, sessionId=<new>, text="rent a kayak").
5. Inspect response.sessionState.intent.slots['Craft']: the emulator returns {"value": {...}, "shape": "Scalar"}; AWS returns {"value": {...}} with no `shape` member.
6. lexv2-runtime GetSession for the same sessionId: the stored slot carries the same extra `shape`: "Scalar".
