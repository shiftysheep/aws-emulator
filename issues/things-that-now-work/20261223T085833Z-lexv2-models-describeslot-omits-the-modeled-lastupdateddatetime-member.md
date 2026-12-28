Issue-Source: trace-sweep-divergence
Issue-Trace: lex-models-v2-bot-locale-slot-pipeline
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lex-models-v2-bot-locale-slot-pipeline lexv2-built-in-slot-type-as-slot-type
Issue-Shape-Id: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Key: lexv2-models|DescribeSlot|2xx->2xx|$.lastUpdatedDateTime
Issue-Finder-Service: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Trace-Services: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Commit: 8337eca6af8a50042d40570b3efbc019dd48602c

# lexv2-models DescribeSlot omits the modeled lastUpdatedDateTime member from its 200 response

> _Note: this issue was identified against the code base at commit `8337eca6af8a50042d40570b3efbc019dd48602c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSlot

## Description
Cause 1 of 1: DescribeSlot answers 200 but never emits `lastUpdatedDateTime`, so the member is absent from the JSON body entirely.

AWS: Smithy (com.amazonaws.lexmodelsv2) models DescribeSlot as GET /bots/{botId}/botversions/{botVersion}/botlocales/{localeId}/intents/{intentId}/slots/{slotId} returning 200 with DescribeSlotResponse, whose members include both `creationDateTime` and `lastUpdatedDateTime`, each targeting `Timestamp`. AWS populates `lastUpdatedDateTime` for any slot that exists: it is stamped when the slot is created and re-stamped on every UpdateSlot, so a DescribeSlot of a slot the account holds always carries it. The recorded responses confirm this — the fixture expects a timestamp value at `$.lastUpdatedDateTime`.

Emulator: status is correct (200) and the rest of the body matches, but `$.lastUpdatedDateTime` is missing — the replay reports `$.lastUpdatedDateTime: missing (expected <timestamp>, got None)`. The companion member `creationDateTime` IS emitted, so this is one member dropped, not an un-stamped record wholesale.

Why: a client relying on AWS's behavior cannot do change detection or cache invalidation on a slot. SDK clients get `None`/`null` for a member the model declares, so code that formats, compares, or sorts slots by last-modified time either renders an empty value or raises on the unwrapped optional; infrastructure tools that diff a slot's desired state against its observed state cannot tell a freshly-created slot from one updated minutes ago. Because the member is absent rather than merely stale, no amount of polling recovers it.

Fix: belongs in the DescribeSlot path of the lexv2-models service — the slot record in state must carry a last-updated timestamp that CreateSlot/UpdateSlot set, and the DescribeSlot handler/serializer must project it onto the response alongside `creationDateTime`. The value is per-run (a clock time) and is not itself a requirement; the requirement is that the member is present and tracks the slot's most recent mutation.

Traces: lex-models-v2-bot-locale-slot-pipeline#task#9 (representative), lexv2-built-in-slot-type-as-slot-type#task#10 — both DescribeSlot calls after the slot has been created/updated in the same fixture.

## Evidence
Fixture lex-models-v2-bot-locale-slot-pipeline, step task#9, operation DescribeSlot.
Expected: HTTP 200 with `$.lastUpdatedDateTime` present as a timestamp.
Actual:   HTTP 200 with `$.lastUpdatedDateTime` absent (replay detail: `$.lastUpdatedDateTime: missing (expected 1793133513.5, got None)`; the literal 1793133513.5 is this recording's clock value and is NOT the requirement — the requirement is that the member is emitted and reflects the slot's last mutation).
Same divergence on lexv2-built-in-slot-type-as-slot-type#task#10 (affected_count 2, cluster key `service=lexv2-models|DescribeSlot|status=200->200|keys=$.lastUpdatedDateTime`).
Model citation: Smithy DescribeSlotResponse members `creationDateTime` and `lastUpdatedDateTime`, both target `Timestamp`; http {method: GET, uri: /bots/{botId}/botversions/{botVersion}/botlocales/{localeId}/intents/{intentId}/slots/{slotId}, code: 200}.

## Steps to Reproduce
1. CreateBot, CreateBotLocale, CreateIntent, then CreateSlot (and/or UpdateSlot) for that intent against the emulator's lexv2-models endpoint.
2. GET /bots/{botId}/botversions/DRAFT/botlocales/{localeId}/intents/{intentId}/slots/{slotId} (DescribeSlot).
3. Inspect the 200 response body: `lastUpdatedDateTime` is absent, while `creationDateTime` is present. AWS returns both.
4. Replay fixture lex-models-v2-bot-locale-slot-pipeline step task#9 to confirm.
