Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__lexv2-models__lexv2-runtime.code-hook-event-lists-slot-values-for-a-multi-valued-slot-even-holding-one lambda__lexv2-models__lexv2-runtime.code-hook-event-maps-a-single-valued-slot-as-scalar-and-a-multi-valued-slot-as-list lambda__lexv2-models__lexv2-runtime.dialog-hook-event-nests-resolved-values-under-the-slot lambda__lexv2-models__lexv2-runtime.fulfillment-hook-sees-list-shape-for-multi-valued-slot-and-scalar-otherwise lambda__lexv2-models__lexv2-runtime.multi-valued-slot-reaches-the-fulfillment-hook-as-a-list-of-scalar-values
Issue-Key: lambda__lexv2-models__lexv2-runtime.code-hook-event-lists-slot-values-for-a-multi-valued-slot-even-holding-one|run#7|AssertionError|assert two.get("size") == {"shape": "Scalar", "value": "large", "has_values": False,
Issue-Key: lambda__lexv2-models__lexv2-runtime.code-hook-event-maps-a-single-valued-slot-as-scalar-and-a-multi-valued-slot-as-list|run#35|AssertionError|assert crust == {"shape": "Scalar", "interpreted": "large", "has_values": False,
Issue-Key: lambda__lexv2-models__lexv2-runtime.dialog-hook-event-nests-resolved-values-under-the-slot|run#11|AssertionError|assert seen["slots"] == {"Cups": None, "Size": big}, (
Issue-Key: lambda__lexv2-models__lexv2-runtime.fulfillment-hook-sees-list-shape-for-multi-valued-slot-and-scalar-otherwise|run#7|AssertionError|assert seen["slots"]["extras"]["parts"] == [["Scalar", "mushroom"], ["Scalar", "olive"]], (
Issue-Key: lambda__lexv2-models__lexv2-runtime.multi-valued-slot-reaches-the-fulfillment-hook-as-a-list-of-scalar-values|<genexpr>#12|KeyError|return sorted((v["shape"], v["value"]["interpretedValue"]) for v in slot["values"])
Issue-Finder-Service: com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2 com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0
Issue-Commit: ea33e9c8cd4141a1f94d21c8762a57a57b80e200

# lexv2-runtime: the Lambda code-hook event omits Slot.shape everywhere — single-valued slots arrive with no "Scalar" marker and multi-valued entries with no shape at all

> _Note: this issue was identified against the code base at commit `ea33e9c8cd4141a1f94d21c8762a57a57b80e200`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RecognizeText

## Description
Cause 1 of 1: the Lex V2 runtime builds the dialog/elicitation/fulfillment code-hook event's `sessionState.intent.slots` without the `shape` member of the Slot structure — neither on the top-level slot object nor on any element of a multi-valued slot's `values` list.

AWS: Smithy (com.amazonaws.lexruntimev2) models `Slot` with members `value` (Value), `shape` (enum `Shape`, values Scalar | List | Composite), `values` (list of Slot) and `subSlots`. The `shape` member's own documentation states the contract: "When the `shape` value is `List`, it indicates that the `values` field contains a list of slot values. When the value is `Scalar`, it indicates that the `value` field contains a single value." So in the event AWS sends a Lex code hook, a filled single-valued slot carries `"shape": "Scalar"` alongside `value` and carries no `values` list; a filled multi-valued slot carries `"shape": "List"` plus a `values` list in which EACH element is itself a Slot carrying `"shape": "Scalar"` and its own `value`. This holds for a slot filled from a synonym too: the resolved slot is still `"shape": "Scalar"` with `value.originalValue` = what the user said, `value.interpretedValue` = the resolved value and `value.resolvedValues` = the resolution list. The shape marker is how a hook distinguishes the scalar-bearing form from the list-bearing form without guessing from which key happens to be present.

Emulator: `shape` is absent from the serialized slot at every level. Replay evidence, taken from the hook's own view of the event:
  - single-valued slot: hook received `{'has_values': False, 'parts': [], 'shape': None, 'value': 'large'}` where AWS sends shape `Scalar` with `value` 'large' and no `values` list (check code-hook-event-lists-slot-values-for-a-multi-valued-slot-even-holding-one);
  - same defect from the other direction: `{'has_values': False, 'interpreted': 'large', 'shape': None, 'values': []}`, expected shape `Scalar` (check code-hook-event-maps-a-single-valued-slot-as-scalar-and-a-multi-valued-slot-as-list);
  - synonym-resolved slot: hook received `{'Cups': None, 'Size': {'value': {'interpretedValue': 'large', 'originalValue': 'big', 'resolvedValues': ['large']}}}` — the `value` sub-structure is right and `Cups` is correctly present-but-empty, but the `Size` slot object has no `shape` key at all where AWS sends `{'shape': 'Scalar', 'value': {...}}` (check dialog-hook-event-nests-resolved-values-under-the-slot);
  - multi-valued slot elements: the `extras` values reached the hook as `[[None, 'mushroom'], [None, 'olive']]` where AWS gives each element shape `Scalar` (check fulfillment-hook-sees-list-shape-for-multi-valued-slot-and-scalar-otherwise);
  - the omission is a missing key, not a null: reading `values[i]["shape"]` on the event raises `KeyError: 'shape'` (check multi-valued-slot-reaches-the-fulfillment-hook-as-a-list-of-scalar-values).
The member names and nesting that ARE emitted (`value.interpretedValue`, `value.originalValue`, `value.resolvedValues`, `values`, slots present-but-null) match AWS; only `shape` is missing.

Why: a Lambda code hook written against AWS branches on `slot["shape"]` to decide whether to read `slot["value"]` or iterate `slot["values"]`, and iterating `values` to read each element's `shape`. Against the emulator that key lookup raises KeyError and the hook errors out mid-dialog, or — when written defensively with `.get("shape")` — the hook sees None, takes neither branch, and silently treats every filled slot as unfilled. Multi-valued-slot handling (toppings, extras, any slot with multipleValuesSetting enabled) therefore cannot be written portably at all: the one field that tells scalar from list is never sent, so correct hook code that works in AWS breaks on the emulator.

Fix: the Lex V2 runtime's code-hook event builder / Slot serializer shared by the dialog, slot-elicitation and fulfillment invocations (RecognizeText, RecognizeUtterance and the session-state path). It must set `shape` on every Slot it emits: `Scalar` for a slot carrying a single `value`, `List` for a slot carrying a `values` list, `Composite` for a slot carrying `subSlots`, and recursively `Scalar` on each element of a `values` list. The same serializer governs the slots the runtime returns in RecognizeText/RecognizeUtterance responses, so the fix belongs in the shared slot projection, not in one hook path.

Traces: the five failing checks listed in trace_ids, which observe the same missing member at the top-level slot (first three) and inside `values` elements (last two).

## Evidence
Expected (AWS, per Smithy com.amazonaws.lexruntimev2#Slot/#Shape): filled single-valued slot -> {"shape": "Scalar", "value": {"originalValue": <as said>, "interpretedValue": <resolved>, "resolvedValues": [...]}} with no "values"; filled multi-valued slot -> {"shape": "List", "values": [{"shape": "Scalar", "value": {...}}, ...]}.
Actual (emulator): single-valued slot arrives as {'has_values': False, 'parts': [], 'shape': None, 'value': 'large'} / {'has_values': False, 'interpreted': 'large', 'shape': None, 'values': []}; synonym-resolved slot arrives as {'Size': {'value': {'interpretedValue': 'large', 'originalValue': 'big', 'resolvedValues': ['large']}}} with no shape key; multi-valued elements arrive as [[None, 'mushroom'], [None, 'olive']]; direct access values[i]["shape"] raises KeyError: 'shape'. ('large', 'big', 'mushroom', 'olive', 'Size', 'Cups', 'extras' are this recording's slot names and values filling the template; the requirement is that shape is present and equals Scalar/List per the model.)

## Steps to Reproduce
1. Create a Lex V2 bot locale with an intent having one single-valued slot and one multi-valued slot (multipleValuesSetting enabled), with a slot type carrying a synonym; attach a Lambda dialog/fulfillment code hook; build the locale and alias.
2. Have the code hook dump each entry of event['sessionState']['intent']['slots'] — its 'shape' key, its 'value', whether a 'values' key exists, and each values element's 'shape' — into a session attribute.
3. Drive the dialog with RecognizeText so the single-valued slot is filled (via the synonym) and the multi-valued slot is filled with two values.
4. Read the session attribute: the emulator's slot objects have no 'shape' key at any level (KeyError on values[i]['shape']), where AWS sends shape 'Scalar' on the single-valued slot and on each values element, and 'List' on the multi-valued slot.
