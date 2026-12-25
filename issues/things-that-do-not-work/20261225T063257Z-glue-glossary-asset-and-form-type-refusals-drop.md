Issue-Source: trace-sweep-divergence
Issue-Trace: glue-asset-and-attachment-not-found
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-asset-and-attachment-not-found glue-not-found-error-paths glue-glossary-and-term-lifecycle glue-glossary-error-paths glue-glossary-term-crud-lifecycle glue-glossary-term-lifecycle glue-glossary-crud-lifecycle glue-glossary-idempotent-create-and-invalid-delete
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|GetAsset|4xx->4xx|$.Message
Issue-Key: glue|PutAttachment|4xx->4xx|$.Message
Issue-Key: glue|DeleteAttachment|4xx->4xx|$.Message
Issue-Key: glue|GetGlossaryTerm|4xx->4xx|$.Message
Issue-Key: glue|GetGlossary|4xx->4xx|$.Message
Issue-Key: glue|CreateGlossaryTerm|4xx->4xx|$.Message
Issue-Key: glue|CreateGlossary|4xx->4xx|$.Message
Issue-Key: glue|GetAssetType|4xx->4xx|$.Message
Issue-Key: glue|GetFormType|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: d8850de5734fb4a2af55cdac5f4dc1dd5d71932b

# Glue glossary asset and form-type refusals drop the JSON Message envelope

> _Note: this issue was identified against the code base at commit `d8850de5734fb4a2af55cdac5f4dc1dd5d71932b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAsset

## Description
The Glue metadata-catalog APIs (assets, attachments, asset types, metadata form types, business glossaries and glossary terms) all answer absent-entity and already-exists refusals with HTTP 400 and an exception whose `Message` member is itself a JSON document — the member value is the literal string `{"Message":"<text>"}`. The emulator serves the inner text only, for every one of these nine operations. Nine distinct causes, one shared serializer fault.

Cause 1 of 9 — GetAsset.
AWS: Smithy: GetAsset errors include EntityNotFoundException (errorKind client, httpError 400, member Message targeting MessageString). The JSON-document envelope around the text is recorded behavior only: the recorded 400 response carries `$.Message` = `{"Message":"Asset not found: <asset identifier>"}`. Fixed text: `Asset not found: ` plus the closing envelope; variable part: the asset identifier taken verbatim from the request's Identifier member.
Emulator: answers 400 with `$.Message` = `Asset not found: <asset identifier>` — correct status, correct text, no `{"Message":...}` envelope.
Why: a client that parses the modelled Message member as a JSON document (as the AWS metadata-catalog APIs require) fails to decode the emulator's bare string, so the error surfaces as a parse failure rather than a not-found, and retry/branching logic keyed on the decoded payload never runs.
Fix: the error serializer shared by these metadata-catalog operations — it must wrap the detail text in the `{"Message":...}` document before setting the exception's Message member.
Traces: glue-asset-and-attachment-not-found#task#2 (also glue-not-found-error-paths#task#1).

Cause 2 of 9 — PutAttachment.
AWS: same error class and envelope; recorded 400 `$.Message` = `{"Message":"Asset not found: <asset identifier>"}`.
Emulator: bare `Asset not found: <asset identifier>`.
Why: as cause 1.
Fix: same serializer, PutAttachment's refusal path.
Traces: glue-asset-and-attachment-not-found#task#4 (also glue-not-found-error-paths#task#7).

Cause 3 of 9 — DeleteAttachment.
AWS: recorded 400 `$.Message` = `{"Message":"Asset not found: <asset identifier>"}`.
Emulator: bare `Asset not found: <asset identifier>`.
Why: as cause 1.
Fix: same serializer, DeleteAttachment's refusal path.
Traces: glue-asset-and-attachment-not-found#task#5 (also glue-not-found-error-paths#task#6).

Cause 4 of 9 — GetGlossaryTerm.
AWS: Smithy: GetGlossaryTerm (like GetGlossary) declares EntityNotFoundException at httpError 400. Recorded 400 `$.Message` = `{"Message":"Business glossary term <term id> not found."}`. Fixed text: `Business glossary term ` ... ` not found.`; variable: the term id from the request's Identifier member.
Emulator: bare `Business glossary term <term id> not found.`
Why: as cause 1.
Fix: same serializer, GetGlossaryTerm's lookup path.
Traces: glue-glossary-and-term-lifecycle#task#8 (cluster also covers glue-glossary-error-paths#task#2, glue-glossary-term-crud-lifecycle#task#7, glue-glossary-term-crud-lifecycle#task#9, glue-glossary-term-lifecycle#task#9, glue-not-found-error-paths#task#5).

Cause 5 of 9 — GetGlossary.
AWS: Smithy: GetGlossary errors include EntityNotFoundException (client, httpError 400). Recorded 400 `$.Message` = `{"Message":"Business glossary <glossary id> not found."}`. Fixed text: `Business glossary ` ... ` not found.`; variable: the glossary id from the request.
Emulator: bare `Business glossary <glossary id> not found.`
Why: as cause 1.
Fix: same serializer, GetGlossary's lookup path.
Traces: glue-glossary-crud-lifecycle#teardown#5 (cluster also covers glue-glossary-error-paths#task#1, glue-glossary-idempotent-create-and-invalid-delete#task#4 and #task#6, glue-glossary-term-lifecycle#teardown#11, glue-not-found-error-paths#task#4).

Cause 6 of 9 — CreateGlossaryTerm against an absent glossary.
AWS: recorded 400 `$.Message` = `{"Message":"Business glossary <glossary name> not found."}`, the glossary name taken from the request's GlossaryIdentifier.
Emulator: bare `Business glossary <glossary name> not found.`
Why: as cause 1.
Fix: same serializer, CreateGlossaryTerm's parent-glossary validation.
Traces: glue-glossary-error-paths#task#3 (also glue-glossary-term-lifecycle#task#7).

Cause 7 of 9 — CreateGlossary name conflict.
AWS: recorded 400 `$.Message` = `{"Message":"A glossary with name '<name>' already exists."}`. Fixed text: `A glossary with name '` ... `' already exists.`; variable: the requested glossary name.
Emulator: bare `A glossary with name '<name>' already exists.`
Why: as cause 1 — and this is the idempotency branch, so a client cannot distinguish conflict from a malformed error payload.
Fix: same serializer, CreateGlossary's conflict path.
Traces: glue-glossary-idempotent-create-and-invalid-delete#task#2.

Cause 8 of 9 — GetAssetType.
AWS: recorded 400 `$.Message` = `{"Message":"Asset type <asset type id> not found."}`.
Emulator: bare `Asset type <asset type id> not found.`
Why: as cause 1.
Fix: same serializer, GetAssetType's lookup path.
Traces: glue-not-found-error-paths#task#2.

Cause 9 of 9 — GetFormType.
AWS: recorded 400 `$.Message` = `{"Message":"Metadata form type <form type id> not found."}`.
Emulator: bare `Metadata form type <form type id> not found.`
Why: as cause 1.
Fix: same serializer, GetFormType's lookup path.
Traces: glue-not-found-error-paths#task#3.

No open issue owns any of these nine clusters; the replay marked all of them unowned.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator, verdict=mismatch on all nine clusters, expected_status 400 and actual_status 400 in every case (only $.Message diverges).

GetAsset (glue-asset-and-attachment-not-found#task#2): expected '{"Message":"Asset not found: sim2real-probe-glue-ghost-asset-9b5ab220"}', got 'Asset not found: sim2real-probe-glue-ghost-asset-9b5ab220'.
PutAttachment (task#4) and DeleteAttachment (task#5): identical envelope loss on the same text.
GetGlossaryTerm (glue-glossary-and-term-lifecycle#task#8): expected '{"Message":"Business glossary term 90kc6x5t2g1e3e not found."}', got 'Business glossary term 90kc6x5t2g1e3e not found.'
GetGlossary (glue-glossary-crud-lifecycle#teardown#5): expected '{"Message":"Business glossary zrrgey6pxq5vf2 not found."}', got 'Business glossary zrrgey6pxq5vf2 not found.'
CreateGlossaryTerm (glue-glossary-error-paths#task#3): expected '{"Message":"Business glossary sim2real-probe-glue-no-such-glossary-dcfd0705 not found."}', got the bare text.
CreateGlossary (glue-glossary-idempotent-create-and-invalid-delete#task#2): expected '{"Message":"A glossary with name \'sim2real-probe-glue-glossary-idem-68a30bc9\' already exists."}', got the bare text.
GetAssetType (glue-not-found-error-paths#task#2): expected '{"Message":"Asset type assettype_missing_0000 not found."}', got the bare text.
GetFormType (glue-not-found-error-paths#task#3): expected '{"Message":"Metadata form type FormTypeMissing0000 not found."}', got the bare text.

(The identifiers above are this run's generated probe names; the requirement is the envelope and the fixed text around whatever identifier the request carried.)

## Steps to Reproduce
1. Replay fixture glue-asset-and-attachment-not-found and read step task#2: GetAsset for an asset id that was never created.
2. Compare the 400 body's $.Message against the recording: AWS serves a JSON document string, the emulator serves the inner text.
3. Repeat for the other eight bundled bindings listed in trace_ids (PutAttachment, DeleteAttachment, GetGlossaryTerm, GetGlossary, CreateGlossaryTerm, CreateGlossary, GetAssetType, GetFormType) — each is the same refusal shape on a different operation.
