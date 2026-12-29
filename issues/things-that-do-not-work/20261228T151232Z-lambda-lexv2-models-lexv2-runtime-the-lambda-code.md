Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__lexv2-models__lexv2-runtime.code-hook-event-lists-slot-values-for-a-multi-valued-slot-even-holding-one lambda__lexv2-models__lexv2-runtime.code-hook-event-maps-a-single-valued-slot-as-scalar-and-a-multi-valued-slot-as-list lambda__lexv2-models__lexv2-runtime.dialog-hook-event-nests-resolved-values-under-the-slot lambda__lexv2-models__lexv2-runtime.fulfillment-hook-sees-list-shape-for-multi-valued-slot-and-scalar-otherwise lambda__lexv2-models__lexv2-runtime.multi-valued-slot-reaches-the-fulfillment-hook-as-a-list-of-scalar-values
Issue-Key: lambda__lexv2-models__lexv2-runtime.code-hook-event-lists-slot-values-for-a-multi-valued-slot-even-holding-one|run#7|AssertionError|assert two.get("size") == {"shape": "Scalar", "value": "large", "has_values": False,
Issue-Key: lambda__lexv2-models__lexv2-runtime.code-hook-event-maps-a-single-valued-slot-as-scalar-and-a-multi-valued-slot-as-list|run#35|AssertionError|assert crust == {"shape": "Scalar", "interpreted": "large", "has_values": False,
Issue-Key: lambda__lexv2-models__lexv2-runtime.dialog-hook-event-nests-resolved-values-under-the-slot|run#11|AssertionError|assert seen["slots"] == {"Cups": None, "Size": big}, (
Issue-Key: lambda__lexv2-models__lexv2-runtime.fulfillment-hook-sees-list-shape-for-multi-valued-slot-and-scalar-otherwise|run#7|AssertionError|assert seen["slots"]["extras"]["parts"] == [["Scalar", "mushroom"], ["Scalar", "olive"]], (
Issue-Key: lambda__lexv2-models__lexv2-runtime.multi-valued-slot-reaches-the-fulfillment-hook-as-a-list-of-scalar-values|<genexpr>#12|KeyError|return sorted((v["shape"], v["value"]["interpretedValue"]) for v in slot["values"])
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2 com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0
Issue-Commit: 4b6cb72e6941bb5d98af9044a2a49b9db06ca5a7

# lambda__lexv2-models__lexv2-runtime: the Lambda code-hook event's slot objects omit the `shape` member, so every filled slot reaches the hook with no Scalar/List discriminator

> _Note: this issue was identified against the code base at commit `4b6cb72e6941bb5d98af9044a2a49b9db06ca5a7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RecognizeText

## Description
1 net-new root cause in this service.

Cause 1 of 1: the Lex V2 Lambda code-hook event (dialog hook and fulfillment hook alike) serializes each filled slot WITHOUT the `shape` member, both on the slot object itself and on every element of a multi-valued slot's `values` list.

AWS: the code-hook event's `sessionState.intent.slots` map carries the wire `Slot` structure of lex-runtime-v2. Smithy (services/service-com-amazonaws-lexruntimev2-awsdeepsenseruntimeserviceapi2-0): structure `Slot` has members `value` (Value), `shape` (enum `Shape`, values Scalar | List | Composite), `values` (list of Slot) and `subSlots`; the `shape` member's own documentation states "When the shape value is List, it indicates that the values field contains a list of slot values. When the value is Scalar, it indicates that the value field contains a single value." So a single-valued filled slot arrives as {"shape": "Scalar", "value": {"originalValue": ..., "interpretedValue": ..., "resolvedValues": [...]}} with no `values` list, and a multi-valued filled slot arrives as {"shape": "List", "values": [{"shape": "Scalar", "value": {...}}, ...]} — each element of `values` being itself a Slot carrying `shape: "Scalar"`. An unfilled slot is present in the map with a null value.

Emulator: `shape` is absent from every slot object in the event. A single-valued slot reaches the hook as {'value': {'interpretedValue': 'large', 'originalValue': 'big', 'resolvedValues': ['large']}} — the hook reads shape as None/absent. Each element of a multi-valued slot's `values` list likewise has no `shape`, so a handler that reads v["shape"] raises KeyError: 'shape'. `value`, `interpretedValue`, `originalValue`, `resolvedValues` and the `values` list itself are populated correctly; only the `shape` discriminator is missing. The unfilled-slot-present-as-null behavior is already correct.

Why: a Lambda code hook cannot tell a scalar slot from a list slot. Every published Lex V2 hook pattern branches on slot["shape"] (or indexes slot["values"] only when shape == "List"); against the emulator such a handler either takes the wrong branch or crashes with KeyError, so bots that fill multi-valued slots cannot be developed or tested at all.

Fix: the lex-runtime-v2 code-hook event serializer — the component that builds the `slots` map handed to the dialog/fulfillment Lambda must set `Slot.shape` to "Scalar" for a single-valued filled slot and "List" for a multi-valued one, and set `shape`: "Scalar" on every element it places in the `values` list.

Traces: the five failing checks listed in trace_ids. No open issue covers this — the nearest, 20261226T005451Z-lambda-lexv2-models-lexv2-runtime-recognizeutterance-s-dialog.md, is about RecognizeUtterance transcriptions carrying an empty resolvedSlots, and 20261225T043959Z-...-the-per-input-dialog-code-hook.md is about the hook not being invoked for a confirmation answer; both are different causes from the missing `shape` member.

## Evidence
code-hook-event-maps-a-single-valued-slot-as-scalar-and-a-multi-valued-slot-as-list:
  expected: shape Scalar, interpreted 'large' and no values list
  actual:   AssertionError: the single-valued slot reached the hook as {'has_values': False, 'interpreted': 'large', 'shape': None, 'values': []}

code-hook-event-lists-slot-values-for-a-multi-valued-slot-even-holding-one:
  expected: a Scalar 'large' with no values list
  actual:   AssertionError: the single-valued slot reached the hook as {'has_values': False, 'parts': [], 'shape': None, 'value': 'large'}

dialog-hook-event-nests-resolved-values-under-the-slot:
  expected: Size resolved from the synonym as {'shape': 'Scalar', 'value': {'originalValue': 'big', 'interpretedValue': 'large', 'resolvedValues': ['large']}} and Cups present but empty
  actual:   AssertionError: the hook received slots {'Cups': None, 'Size': {'value': {'interpretedValue': 'large', 'originalValue': 'big', 'resolvedValues': ['large']}}} — the Size slot carries no `shape` at all

fulfillment-hook-sees-list-shape-for-multi-valued-slot-and-scalar-otherwise:
  expected: [["Scalar", "mushroom"], ["Scalar", "olive"]]
  actual:   AssertionError: the extras values reached the hook as [[None, 'mushroom'], [None, 'olive']]

multi-valued-slot-reaches-the-fulfillment-hook-as-a-list-of-scalar-values:
  expected: each element of slot["values"] is a Slot with shape "Scalar"
  actual:   KeyError: 'shape' raised by `sorted((v["shape"], v["value"]["interpretedValue"]) for v in slot["values"])`

## Steps to Reproduce
1. CreateBot / CreateBotLocale / CreateIntent (lexv2-models) for an intent with one single-valued slot (e.g. Crust, with a synonym such as big -> large) and one multi-valued slot (e.g. Toppings, valueElicitationSetting multipleValuesSetting.allowMultipleValues = true); attach a Lambda dialog or fulfillment code hook to the locale and build + alias the bot.
2. Call lexv2-runtime RecognizeText against the alias with an utterance that fills both slots, e.g. text="build me a thin pizza with basil and onion".
3. In the Lambda hook, read event["sessionState"]["intent"]["slots"]: the single-valued slot object has no "shape" key (AWS: "Scalar"), the multi-valued slot object has no "shape" key (AWS: "List"), and every element of its "values" list has no "shape" key (AWS: "Scalar"). Reading slot["shape"] raises KeyError.
