Issue-Source: trace-sweep-divergence
Issue-Trace: lex-models-v2-slot-and-slot-type-listing
Issue-Step: task#13
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lex-models-v2-slot-and-slot-type-listing
Issue-Shape-Id: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Key: lexv2-models|ListSlots|2xx->2xx|$.slotSummaries[*].lastUpdatedDateTime
Issue-Finder-Service: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Trace-Services: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Commit: 3ff6910720303c86a6a4e687f6d311400eebda1b

# lexv2-models ListSlots stamps lastUpdatedDateTime on slot summaries that were never updated

> _Note: this issue was identified against the code base at commit `3ff6910720303c86a6a4e687f6d311400eebda1b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSlots

## Description
Cause 1 of 1: ListSlots emits `lastUpdatedDateTime` on every entry of `slotSummaries`, including slots that have only been created and never updated, where AWS omits the member entirely. Fixture lex-models-v2-slot-and-slot-type-listing, step task#13.

AWS: Smithy (com.amazonaws.lexmodelsv2) binds ListSlots to POST /bots/{botId}/botversions/{botVersion}/botlocales/{localeId}/intents/{intentId}/slots returning 200 with ListSlotsResponse { botId, botVersion, localeId, intentId, slotSummaries: SlotSummaryList, nextToken }. SlotSummary's `lastUpdatedDateTime` targets `Timestamp` and is documented as "The timestamp of the last date and time that the slot was updated" — it is optional, and AWS only populates it on a summary once the slot has actually been mutated. The recorded 200 response for this step carries the slot summary with slotId/slotName/description/slotConstraint/slotTypeId/valueElicitationPromptSpecification and NO `lastUpdatedDateTime` key at all, for a slot that was created earlier in the same fixture and never updated. Note the contrast that makes this a real distinction rather than a recording artifact: DescribeSlotResponse's own `lastUpdatedDateTime` ("A timestamp of the date and time that the slot was last updated") IS populated in the recordings — see open issue 20261223T085833Z-lexv2-models-describeslot-omits-the-modeled-lastupdateddatetime-member.md, which is the inverse defect on DescribeSlot and does NOT cover this ListSlots cluster. So AWS's summary view and its describe view disagree on purpose: the summary member is a true last-updated marker, absent until there is an update.

Emulator: status is correct (200) and every other member of the summary matches, but the emulator adds `$.slotSummaries[0].lastUpdatedDateTime` as a timestamp. The replay reports `$.slotSummaries[0].lastUpdatedDateTime: type_mismatch (expected None, got <timestamp>)` — expected None means the recorded body has no such key, so this is an EXTRA member the emulator invents, not a clock-value skew. (The concrete number the replay printed, 1798111745.409, is this run's clock and is NOT part of the requirement; the requirement is the member's absence until the slot is updated.) The emulator appears to back the summary with whatever creation/modification stamp the slot record holds and project it unconditionally.

Why: a client relying on AWS's behavior uses the presence of `lastUpdatedDateTime` on a slot summary as the signal that the slot has diverged from its created state. With the emulator every slot in every ListSlots page looks freshly modified, so change-detection, drift reporting and "show me slots edited since X" filters built on a ListSlots sweep report every slot as updated; a tool that sorts or buckets summaries by last-update sees a value where AWS gives it nothing to sort on, and a consumer that treats the member's presence as a boolean "has been edited" flag is wrong for 100% of untouched slots. Strict response-shape assertions (round-trip or contract tests) also fail on the unexpected key.

Fix: belongs in the ListSlots handler/serializer of the lexv2-models service, together with the slot record in its state — the state must distinguish "created, never updated" from "updated at T", and the summary projection must emit `lastUpdatedDateTime` only in the latter case rather than defaulting it from the creation stamp or the current clock. Any fix must not regress the inverse DescribeSlot gap tracked separately: DescribeSlot is expected to carry the member.

Traces: lex-models-v2-slot-and-slot-type-listing#task#13 (representative and sole member of cluster `service=lexv2-models|ListSlots|status=200->200|keys=$.slotSummaries[0].lastUpdatedDateTime`, affected_count 1).

## Evidence
Fixture lex-models-v2-slot-and-slot-type-listing, step task#13, operation ListSlots, service lexv2-models.
Expected: HTTP 200 whose `slotSummaries[0]` object contains NO `lastUpdatedDateTime` key (the slot was created earlier in the fixture and never updated).
Actual:   HTTP 200 whose `slotSummaries[0]` object contains `lastUpdatedDateTime` as a timestamp. Replay detail: `$.slotSummaries[0].lastUpdatedDateTime: type_mismatch (expected None, got 1798111745.409)`; the literal 1798111745.409 is this run's clock value and is not the requirement.
Cluster: divergence_key `service=lexv2-models|ListSlots|status=200->200|keys=$.slotSummaries[0].lastUpdatedDateTime`, verdict mismatch, expected_status 200, actual_status 200, affected [lex-models-v2-slot-and-slot-type-listing#task#13], stub_path empty, owned_by empty (no open issue carries this replay key).
Model citation: Smithy com.amazonaws.lexmodelsv2 — SlotSummary.lastUpdatedDateTime targets Timestamp, doc "The timestamp of the last date and time that the slot was updated", not required; ListSlots http {method: POST, uri: /bots/{botId}/botversions/{botVersion}/botlocales/{localeId}/intents/{intentId}/slots, code: 200}; output member slotSummaries targets SlotSummaryList.
Related but NOT covering: open issue 20261223T085833Z-lexv2-models-describeslot-omits-the-modeled-lastupdateddatetime-member.md (DescribeSlot drops the member it should emit — the inverse direction, a different operation and a different replay key).

## Steps to Reproduce
1. Against the emulator's lexv2-models endpoint: CreateBot, CreateBotLocale, CreateIntent, then CreateSlot for that intent. Do NOT call UpdateSlot on the created slot.
2. POST /bots/{botId}/botversions/DRAFT/botlocales/{localeId}/intents/{intentId}/slots (ListSlots) for that intent.
3. Inspect the 200 body: each entry of `slotSummaries` carries a `lastUpdatedDateTime` timestamp. AWS omits that key for a slot that has never been updated.
4. Replay fixture lex-models-v2-slot-and-slot-type-listing step task#13 to confirm.
