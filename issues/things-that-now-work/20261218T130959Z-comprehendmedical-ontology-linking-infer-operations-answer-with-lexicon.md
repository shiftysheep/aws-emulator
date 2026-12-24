Issue-Source: trace-sweep-divergence
Issue-Trace: comprehendmedical-infer-icd10cm-conditions
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: comprehendmedical-infer-icd10cm-conditions comprehendmedical-infer-rxnorm-medications comprehendmedical-infer-snomedct-concepts
Issue-Shape-Id: com.amazonaws.comprehendmedical#ComprehendMedical_20181030
Issue-Key: comprehendmedical|InferICD10CM|2xx->2xx|$.Entities[*]
Issue-Key: comprehendmedical|InferRxNorm|2xx->2xx|$.Entities[*]
Issue-Key: comprehendmedical|InferRxNorm|2xx->2xx|$.ModelVersion
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*]
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*]
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].SNOMEDCTConcepts
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].SNOMEDCTConcepts[*]
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].SNOMEDCTConcepts[*].Code
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].SNOMEDCTConcepts[*].Description
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Category
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].EndOffset
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].SNOMEDCTConcepts[*]
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].SNOMEDCTConcepts[*].Code
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].SNOMEDCTConcepts[*].Description
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Text
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Traits[*]
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Type
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.SNOMEDCTDetails.VersionDate
Issue-Finder-Service: com.amazonaws.comprehendmedical#ComprehendMedical_20181030
Issue-Trace-Services: com.amazonaws.comprehendmedical#ComprehendMedical_20181030
Issue-Commit: 45ac5e5342598784795728d1d9b3dc3cfe169110

# comprehendmedical ontology-linking Infer* operations answer with lexicon-invented analysis instead of AWS's (3 causes)

> _Note: this issue was identified against the code base at commit `45ac5e5342598784795728d1d9b3dc3cfe169110`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InferICD10CM

## Description
The three synchronous ontology-linking operations of ComprehendMedical (`InferICD10CM`, `InferRxNorm`, `InferSNOMEDCT`) now answer HTTP 200 (they are no longer the 501 scaffolds described in the open issue `20261022T000000Z-stub-text-inference-service-com-amazonaws-comprehendmedical-comprehendmedical-20181030.md`, which that issue still describes and which therefore does NOT cover these failures). Each is implemented by the in-process rule/lexicon engine in `src/ops/infer_icd10_cm.rs` (the shared clinical-text pass) and its per-ontology siblings. For every recorded clinical text in the corpus the engine produces a DIFFERENT analysis than AWS: it misses entities AWS detects, places attribute spans on the cue word instead of the phrase, renumbers the monotonically-increasing `Id`s accordingly, and links mentions to a different, shorter and differently ordered list of ontology concepts. The shared root cause is that the lexicon/rule engine is treated as if it reproduced the service's analysis; it does not, and the response therefore misreports the clinical content of the submitted text. 3 causes, one per ontology-linking operation.

Cause 1 of 3: InferICD10CM drops detected MEDICAL_CONDITION entities and truncates attribute spans (fixture `comprehendmedical-infer-icd10cm-conditions`, step `task#1`).
AWS: Smithy: `InferICD10CM` -> `InferICD10CMResponse.Entities` (required, `ICD10CMEntityList`) + `ModelVersion`; `ICD10CMEntity` carries `Id` ("monotonically increasing id unique within this response"), `Text`, `Category` (`MEDICAL_CONDITION`), `Type` (`DX_NAME`|`TIME_EXPRESSION`), `BeginOffset`/`EndOffset` ("0-based character offset in the input text"), `Traits`, `Attributes` (`ICD10CMAttribute`: `Type` of ACUITY|DIRECTION|SYSTEM_ORGAN_SITE|QUALITY|QUANTITY|TIME_TO_DX_NAME|TIME_EXPRESSION, plus `RelationshipScore`) and `ICD10CMConcepts` ("the ICD-10-CM concepts that the entity could refer to, along with a score indicating the likelihood of the match"). Recorded behavior (HTTP 200): for the recorded note the response lists, among the entities, a `DX_NAME` 'chest pain' at offsets 139..149 whose `Attributes` include BOTH the `SYSTEM_ORGAN_SITE` spans ('chest' 139..144 and 'left arm' 167..175) and a `QUALITY` span covering the WHOLE qualifying phrase ('radiating to the left arm', 150..175) alongside the `DIRECTION` 'left', and whose `ICD10CMConcepts` is the five-code list headed by R07.9 'Chest pain, unspecified', then M79.602, R07.89, M79.632, M79.603 in descending `Score`.
Emulator: the same entity comes back with only two attributes — `QUALITY` 'radiating' clipped to 150..159 (the cue word, not the phrase) and `DIRECTION` 'left' — no `SYSTEM_ORGAN_SITE` attribute at all, and the entity is numbered `Id` 5 rather than 9 because the preceding entities AWS reports were never emitted (replay: `$.Entities[2]: missing`, whole-object divergence; cluster key `service=comprehendmedical|InferICD10CM|status=200->200|keys=$.Entities[2]`). The attributes additionally carry `Category`/`RelationshipType` members the recorded response omits for those spans.
Why: a client that reads `Entities[*].Attributes` to find the anatomy a condition is sited in, or that uses `BeginOffset`/`EndOffset` to highlight the qualifying phrase in the source note, gets no organ/site at all and highlights one word of a five-word phrase; entity `Id`s differ from AWS's, so any client that cross-references attributes to entities by id resolves to the wrong entity.
Fix: the ICD-10-CM mapping and the shared clinical-text pass this operation runs — the condition lexicon, the attribute/cue rules that decide a span's extent, and the entity ordering/id assignment feeding the response serializer.
Traces: `comprehendmedical-infer-icd10cm-conditions#task#1`.

Cause 2 of 3: InferRxNorm omits the medication entities AWS reports and links the ones it does report to the wrong RxNorm concept list (fixture `comprehendmedical-infer-rxnorm-medications`, step `task#1`).
AWS: Smithy: `InferRxNorm` -> `InferRxNormResponse.Entities` (required, `RxNormEntityList`) + `ModelVersion` ("The version of the model used to analyze the documents, in the format n.n.n"); `RxNormAttribute` types are DOSAGE|DURATION|FORM|FREQUENCY|RATE|ROUTE_OR_MODE; each entity carries `RxNormConcepts` (code/description/score). Recorded behavior (HTTP 200): the medication 'metformin' at 188..197 is reported as `GENERIC_NAME` in category `MEDICATION` with `Id` 13, its sig attributes DOSAGE '500 mg' (198..204), ROUTE_OR_MODE 'orally' (205..211) and FREQUENCY 'twice daily' (212..223), and an `RxNormConcepts` list of five concepts headed by 861007 'metformin hydrochloride 500 mg oral tablet' and continuing 860975, 6809, 1807917, 861819 in descending `Score`.
Emulator: the response's entity list does not line up with the recorded one at all — the replay reports `$.Entities[0]: missing` as a whole-object divergence plus `$.Entities[1]` and `$.ModelVersion` (cluster key `...|InferRxNorm|status=200->200|keys=$.Entities[0],$.Entities[1],$.ModelVersion`). The emulator emits 'metformin' as `Id` 1 with the sig attributes but no `RxNormConcepts` matching AWS's five-code list, and reports its own constant `MODEL_VERSION` (`src/ops/infer_rx_norm.rs`, set on `InferRxNormOutput.model_version`) rather than the model version the recording carries.
Why: RxNorm linking is the entire point of the call — a client resolving a free-text medication to a normalized RXCUI gets either no concept or a different concept than AWS returns, so downstream reconciliation keys on the wrong drug; entity ids again differ from AWS's.
Fix: the RxNorm lexicon-to-concept mapping and medication detection in this operation's handler, plus the `ModelVersion` the handler emits.
Traces: `comprehendmedical-infer-rxnorm-medications#task#1`.

Cause 3 of 3: InferSNOMEDCT returns wrong SNOMED-CT concept codes/descriptions, short concept lists, missing entities and a divergent ontology version (fixture `comprehendmedical-infer-snomedct-concepts`, step `task#1`).
AWS: Smithy: `InferSNOMEDCT` -> `Entities` (required, `SNOMEDCTEntityList`), `ModelVersion`, `Characters`, and `SNOMEDCTDetails` {`Edition`, `Language`, `VersionDate` — "the version date of the SNOMED-CT ontology used"}. Each entity and each attribute carries its own `SNOMEDCTConcepts` list of candidate concepts in descending `Score`. Recorded behavior (HTTP 200): for the diabetes/hypertension note the entity's candidate list runs 422014003 'Disorder due to type 2 diabetes mellitus (disorder)', 472969004 'History of diabetes mellitus type 2 (situation)', 237599002 'Insulin treated type 2 diabetes mellitus (disorder)' at ranks 2..4, its attribute's list runs 258199000 'Type 3 (qualifier value)', 410657003 'Type (attribute)', 405751000 'Diabetes type (observable entity)' at ranks 2..4, the hypertension entity's list runs 161501007 'History of hypertension (situation)' then 160357008 at ranks 1..2, and the response reports six entities plus a `SNOMEDCTDetails.VersionDate`.
Emulator: every one of those candidate slots holds a different concept (e.g. rank 2 of the first entity is 237599002 'Insulin treated type 2 diabetes mellitus (disorder)' instead of 422014003; rank 3 is 422034002 'Diabetic retinopathy associated with type 2 diabetes mellitus (disorder)' instead of 472969004; the hypertension entity's rank 1 is 59621000 'Essential hypertension (disorder)' instead of 161501007 'History of hypertension (situation)'); `$.Entities[0].Attributes[0].SNOMEDCTConcepts[4]` is absent entirely (the list is short), `$.Entities[2].Attributes[*].SNOMEDCTConcepts` are empty where AWS fills them, `$.Entities[3]` differs in `Text`/`Type`/`Category`/`EndOffset`/`Traits`/`Attributes` and all five of its concepts, and `$.Entities[4]`/`$.Entities[5]` are missing, as is a matching `$.SNOMEDCTDetails.VersionDate` (cluster key `...|InferSNOMEDCT|status=200->200|keys=...`, 40+ paths).
Why: the response asserts the patient has conditions the note does not state (insulin-treated diabetes, diabetic retinopathy, essential hypertension where AWS reports a HISTORY-OF situation concept) and silently drops two whole entities — a client building a problem list from the response gets clinically wrong codes, and the reported `SNOMEDCTDetails.VersionDate` names an ontology revision the codes do not come from.
Fix: the SNOMED-CT concept catalogue and candidate ranking in this operation's handler (`src/ops/infer_snomedct.rs`), the attribute concept-linking path that currently yields empty lists, the entity detection feeding the entity list, and the `SNOMEDCTDetails` the handler emits.
Traces: `comprehendmedical-infer-snomedct-concepts#task#1`.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 32 steps, 27 passed, 5 mismatched, 3 divergence clusters — all three on service `comprehendmedical`, all with `stub_path` empty and `owned_by` empty (not covered by any filed issue), all expected 200 / actual 200 with diverging bodies.

1. `comprehendmedical-infer-icd10cm-conditions#task#1` — InferICD10CM. Expected `$.Entities[2]` = DX_NAME 'chest pain' (139..149), Id 9, Attributes [SYSTEM_ORGAN_SITE 'chest' 139..144, QUALITY 'radiating to the left arm' 150..175, DIRECTION 'left' 167..171, SYSTEM_ORGAN_SITE 'left arm' 167..175], ICD10CMConcepts [R07.9 'Chest pain, unspecified', M79.602 'Pain in left arm', R07.89 'Other chest pain', M79.632 'Pain in left forearm', M79.603 'Pain in arm, unspecified'], Traits [SYMPTOM]. Actual: the same mention as Id 5 with Attributes [QUALITY 'radiating' 150..159 (+Category DX_NAME, +RelationshipType QUALITY), DIRECTION 'left' 167..171] and no SYSTEM_ORGAN_SITE attribute; verdict `mismatch`, path `$.Entities[2]: missing`.

2. `comprehendmedical-infer-rxnorm-medications#task#1` — InferRxNorm. Expected `$.Entities[0]` = GENERIC_NAME 'metformin' (188..197), Id 13, Attributes [DOSAGE '500 mg' 198..204, ROUTE_OR_MODE 'orally' 205..211, FREQUENCY 'twice daily' 212..223], RxNormConcepts [861007, 860975, 6809, 1807917, 861819]. Actual: Id 1, same offsets, attributes Id 2..4, and the concepts/ModelVersion do not match; diverging paths `$.Entities[0]`, `$.Entities[1]`, `$.ModelVersion`.

3. `comprehendmedical-infer-snomedct-concepts#task#1` — InferSNOMEDCT. 40+ diverging paths, including: `$.Entities[0].SNOMEDCTConcepts[2].Code` expected '422014003' got '237599002'; `[3].Code` expected '472969004' got '422034002'; `[4].Code` expected '237599002' got '46635009' ('Diabetes mellitus type 1 (disorder)'); `$.Entities[0].Attributes[0].SNOMEDCTConcepts[2].Code` expected '258199000' got '237599002'; `...Attributes[0].SNOMEDCTConcepts[4]` expected {405751000, 'Diabetes type (observable entity)'} got None; `$.Entities[1].SNOMEDCTConcepts[1].Code` expected '161501007' got '59621000'; `$.Entities[2].Attributes[0..1].SNOMEDCTConcepts` and `$.Entities[2].SNOMEDCTConcepts[1..4]` diverge; `$.Entities[3]` differs in Text/Type/Category/EndOffset/Traits/Attributes and all concepts; `$.Entities[4]`, `$.Entities[5]` missing; `$.SNOMEDCTDetails.VersionDate` diverges.

Source: the handlers are implemented over an in-process rule/lexicon engine — `services/service-com-amazonaws-comprehendmedical-comprehendmedical-20181030/src/ops/infer_icd10_cm.rs` (shared clinical-text pass: tokenization, spans, lexicon matching, cue handling, confidence weights), `.../src/ops/infer_rx_norm.rs` (medication lexicon, sig vocabularies, `MODEL_VERSION` emitted at line ~1245), `.../src/ops/infer_snomedct.rs` (SNOMED-CT catalogue).

## Steps to Reproduce
1. Build the emulator from this checkout and start it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1); the three `comprehendmedical` fixtures above all mismatch at step `task#1`.
3. By hand: point an AWS SDK/CLI `comprehendmedical` client at the emulator and submit the clinical note recorded in `comprehendmedical-infer-icd10cm-conditions`:
   `aws comprehendmedical infer-icd10cm --text '<recorded note>'` -> HTTP 200, but the 'chest pain' entity comes back without any SYSTEM_ORGAN_SITE attribute, with the QUALITY span clipped to 'radiating', with a different entity Id, and with ICD10CMConcepts other than R07.9/M79.602/R07.89/M79.632/M79.603.
4. `aws comprehendmedical infer-rx-norm --text '<recorded note>'` -> HTTP 200 with 'metformin' detected but a different RxNormConcepts list and a different ModelVersion than the recording.
5. `aws comprehendmedical infer-snomedct --text '<recorded note>'` -> HTTP 200 with different SNOMEDCTConcepts codes/descriptions at nearly every rank, empty attribute concept lists, two fewer entities, and a different SNOMEDCTDetails.VersionDate.

## Resolution

What the rule behind this report asks for is served; what it asks for beyond a rule is recorded
here as declined, so a later reader does not read this file as "the three fixtures match".

Fixed — a modifier modifies the mention it is written WITH, and an attribute's own span is the
whole segment of text that modifier is written as. The pass read only ONE of the three ways a
record writes that (a single token standing beside the mention), so the site a condition's own
name states was reported by no attribute at all and a quality stated over a phrase was clipped
to the word heading it. The one modifier rule now lives in `modifier_spans`
(`src/ops/infer_icd10_cm.rs`, the shared clinical-text pass) and replaces the copy each of the
two passes whose model names these attribute types carried, so `InferICD10CM` and
`InferSNOMEDCT` read a note the same way:

* a modifier written inside the mention's own written form is reported as its attribute,
  overlapping it — the relationship both modelled relationship-type enums carry `OVERLAP` for;
* a `QUALITY` modifier spans the phrase it governs — the function words joined to it and the
  run of modifier words they introduce;
* the laterality and the site written inside that phrase are themselves attributes of the same
  mention.

`span_ids` now numbers a span by the stretch of text it covers rather than by the character it
begins at, so an attribute lying inside its entity keeps an `Id` of its own. Pinned by
`tests/all/synchronous_inference_shape.rs`'s
`a_site_the_mention_itself_names_is_reported_as_its_system_organ_site` (four body sites from
four body systems, the site written as the noun and as the adjective, mentions of two and of
three words) and `a_quality_modifier_is_reported_over_the_phrase_it_governs` (three
prepositions, three sites, and both polarities), each driven against both operations.

Declined, with the reason each cannot be derived:

* The MEMBERSHIP and the ORDER of a candidate list past the concepts this crate's ontology data
  links, and a list shorter than the five a recording carries (causes 1-3) — the content of the
  NLM RxNorm and SNOMED CT US Edition releases and of the ICD-10-CM limb-pain blocks. Writing
  the recorded clinical-drug or qualifier concepts of the one ingredient and the one qualifier a
  recording names would be a table entry fitted to that recorded input.
* The entities a recording carries that this service's clinical vocabularies do not name, and
  the `Id` sequence that follows from them (causes 1-3) — the recall of AWS's trained entity
  model. `Entity$Id` is modelled as "a monotonically increasing id unique within this response
  rather than a global unique identifier", which numbering the spans this pass placed satisfies;
  the wider numbering a recording carries is evidence of a detection pass this response does not
  carry, and the replay withholds the recorded values, so which written form is missing cannot
  be read off anything but that recording.
* The extent a site span is given when the text writes laterality in front of it (cause 1) — the
  trained model's segmentation. `DIRECTION` and `SYSTEM_ORGAN_SITE` are two modelled attribute
  types, so this pass reports the site by the noun that names the structure and the laterality
  as the `DIRECTION` it is.
* `$.ModelVersion` of `InferRxNorm` and `$.SNOMEDCTDetails.VersionDate` (causes 2-3) — AWS's
  internal model release and ontology revision strings, which the replay withholds and no model
  doc determines. The modelled form is reported (`n.n.n`, a date, `Edition` "US", `Language`
  "en"), and the constant the other passes report MATCHES the recording there.
