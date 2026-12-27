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
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].SNOMEDCTConcepts
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].SNOMEDCTConcepts[*]
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].SNOMEDCTConcepts[*].Code
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].SNOMEDCTConcepts[*].Description
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].SNOMEDCTConcepts[*]
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].SNOMEDCTConcepts[*].Code
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].SNOMEDCTConcepts[*].Description
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.SNOMEDCTDetails.VersionDate
Issue-Finder-Service: com.amazonaws.comprehendmedical#ComprehendMedical_20181030
Issue-Trace-Services: com.amazonaws.comprehendmedical#ComprehendMedical_20181030
Issue-Commit: 483cd76242cf605c28fbe74d44994b12506dc36d

# ComprehendMedical Infer* ontology linking returns fabricated entities instead of ontology concepts (3 causes)

> _Note: this issue was identified against the code base at commit `483cd76242cf605c28fbe74d44994b12506dc36d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InferICD10CM

## Description
The three synchronous ontology-linking operations of ComprehendMedical (InferICD10CM, InferRxNorm, InferSNOMEDCT) all answer HTTP 200 with a well-formed envelope, but the `Entities` payload they serve is generated from a hand-written term/score table rather than from entity detection plus ontology linking. In every recorded fixture the span detection roughly agrees (same `Text`, same `BeginOffset`/`EndOffset`) while every modelled detail that depends on the ontology or on the model is wrong or absent: the per-entity ontology concept lists (`ICD10CMConcepts` / `RxNormConcepts` / `SNOMEDCTConcepts`), the entity `Traits`, the monotonic `Id` numbering, the `Score` / `RelationshipScore` values (constants such as 0.95 and 0.9 recur across unrelated attributes), the attribute member set, and the response-level `ModelVersion` / `SNOMEDCTDetails.VersionDate`. This is one defect — the shared inference/linking component behind the three handlers — expressed three times, so it is filed as one issue with three causes. All three are plain 200-vs-200 body mismatches; no status code or error code diverges, so no error message is at issue.

Related but NOT covering: the open issue `20261022T000000Z-stub-text-inference-service-com-amazonaws-comprehendmedical-comprehendmedical-20181030.md` describes these same six synchronous operations as answering HTTP 501 NotImplemented and explicitly instructs that a hand-written term table with digest-derived scores must NOT be re-introduced. The replay shows the Infer* three now answering 200 from exactly such a table, so the current behaviour is a divergence in its own right and none of the replay clusters was reported as owned by that issue.

Cause 1 of 3: InferICD10CM returns no ICD10CMConcepts and invents attribute members (fixture `comprehendmedical-infer-icd10cm-conditions`, step `task#1`).
  AWS: Smithy (com.amazonaws.comprehendmedical, InferICD10CM) — output member `Entities` is @required, target `ICD10CMEntityList` of `ICD10CMEntity`. `ICD10CMEntity` carries `ICD10CMConcepts` ("The ICD-10-CM concepts that the entity could refer to, along with a score indicating the likelihood of the match") and `Traits` ("The traits recognized by InferICD10CM are DIAGNOSIS, SIGN, SYMPTOM, and NEGATION"), plus a monotonically increasing per-response `Id`. For a MEDICAL_CONDITION/DX_NAME entity AWS returns a ranked ICD10CMConcepts list (recorded behavior: five concepts, highest-scoring first) and the applicable Traits.
  Emulator: at `$.Entities[2]` the entity covering the same span ("chest pain", BeginOffset 139, EndOffset 149, Category MEDICAL_CONDITION, Type DX_NAME) carries NO `ICD10CMConcepts` member at all and an empty `Traits` list where the recording has the SYMPTOM trait; its `Id` and its attributes' `Id`s are renumbered; its `Score` and its attributes' `RelationshipScore` are table constants (0.95 repeated across attributes); and its attributes carry extra members `Category` and `RelationshipType` that the recorded attributes do not populate.
  Why: a client doing ICD-10-CM coding reads `ICD10CMConcepts` to get candidate codes and `Traits` to tell a symptom from a diagnosis or a negation. Against this emulator the concept list is absent, so every coding path either throws on a missing member or silently codes nothing, and trait-driven logic (negation handling in particular) never fires.
  Fix: the InferICD10CM handler's entity-extraction/ontology-linking component and its response serializer — the entity must come back with a ranked ICD10CMConcepts list and its Traits, with per-response monotonic Ids, and attributes must be serialized with only the members the service populates.
  Traces: comprehendmedical-infer-icd10cm-conditions#task#1.

Cause 2 of 3: InferRxNorm returns no RxNormConcepts and a wrong ModelVersion (fixture `comprehendmedical-infer-rxnorm-medications`, step `task#1`).
  AWS: Smithy (InferRxNorm) — `Entities` is @required, target `RxNormEntityList`; `RxNormEntity` carries `RxNormConcepts` ("The RxNorm concepts that the entity could refer to, along with a score indicating the likelihood of the match") and `Attributes` whose recognized types are DOSAGE, DURATION, FORM, FREQUENCY, RATE, ROUTE_OR_MODE and STRENGTH; output also carries `ModelVersion` (@length min 1). For a MEDICATION/GENERIC_NAME entity AWS returns a ranked RxNormConcepts list (recorded behavior: five RxNorm codes with descriptions and scores) alongside the dosage/route/frequency attributes.
  Emulator: the divergence covers `$.Entities[0]`, `$.Entities[1]` and `$.ModelVersion`. The entity for the generic medication span (BeginOffset 188, EndOffset 197, Category MEDICATION, Type GENERIC_NAME) comes back with NO `RxNormConcepts` member, a renumbered `Id`, a table-constant `Score`, and attribute `Score`/`RelationshipScore` values drawn from the same constant table rather than from the model; `ModelVersion` does not match the version the recording reports.
  Why: medication-reconciliation clients resolve a free-text drug mention to an RxNorm code through `RxNormConcepts`. With the member absent, nothing can be resolved, and a client that pins behaviour to `ModelVersion` sees a version string the service never served.
  Fix: the InferRxNorm handler's ontology-linking component (RxNorm concept lookup and ranking) plus the output serializer that fills `ModelVersion`.
  Traces: comprehendmedical-infer-rxnorm-medications#task#1.

Cause 3 of 3: InferSNOMEDCT returns wrong SNOMED-CT concept codes, omits attribute concept lists and entities, and a wrong SNOMEDCTDetails.VersionDate (fixture `comprehendmedical-infer-snomedct-concepts`, step `task#1`).
  AWS: Smithy (InferSNOMEDCT) — `Entities` is @required, target `SNOMEDCTEntityList`; both `SNOMEDCTEntity` and `SNOMEDCTAttribute` carry `SNOMEDCTConcepts` ("The SNOMED concepts that the entity could refer to, along with a score indicating the likelihood of the match" / "The SNOMED-CT concepts specific to an attribute"), and the output carries `SNOMEDCTDetails` {Edition, Language, VersionDate} describing the ontology revision actually used. The concept list is ranked by descending score and the codes/descriptions come from the SNOMED-CT US edition.
  Emulator: concept codes diverge from the second-ranked entry onward across the whole response — e.g. at `$.Entities[0].Attributes[0].SNOMEDCTConcepts[2]` expected Code '258199000' / Description 'Type 3 (qualifier value)' but got '422014003' / 'Disorder due to type 2 diabetes mellitus (disorder)', and at `$.Entities[1].SNOMEDCTConcepts[2]` expected '160357008' / 'Family history: Hypertension (situation)' but got '59621000' / 'Essential hypertension (disorder)'. Attribute concept lists are absent entirely at `$.Entities[2].Attributes[0].SNOMEDCTConcepts` and `$.Entities[2].Attributes[1].SNOMEDCTConcepts`, as are several `$.Entities[4].Attributes[*].SNOMEDCTConcepts` tails; entities at `$.Entities[3]` and `$.Entities[5]` are not produced at all; and `$.SNOMEDCTDetails.VersionDate` does not match the recorded ontology revision.
  Why: the emulator's codes are topically plausible but are not the concepts the service links, so a client cannot distinguish a real linking result from a substituted one: SNOMED-coded records written against this emulator carry wrong concept ids, lose every attribute-level concept, and drop whole entities. A client that keys cached linking results on `SNOMEDCTDetails.VersionDate` caches them under an ontology revision that was never used.
  Fix: the InferSNOMEDCT handler's entity detection and SNOMED-CT linking component (concept lookup and score-ordered ranking, for attributes as well as entities) plus the serializer that fills `SNOMEDCTDetails`.
  Traces: comprehendmedical-infer-snomedct-concepts#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200; 32 steps, 27 passed, 5 mismatched, 3 divergence clusters — all three on service `comprehendmedical`, verdict `mismatch`, expected 200 / actual 200, no stub_path, no owned_by).

Cause 1 — comprehendmedical-infer-icd10cm-conditions#task#1, InferICD10CM, divergence_key `service=comprehendmedical|InferICD10CM|status=200->200|keys=$.Entities[2]`:
  Expected $.Entities[2]: {Id 9, Text 'chest pain', Category MEDICAL_CONDITION, Type DX_NAME, BeginOffset 139, EndOffset 149, Traits [{Name 'SYMPTOM', Score 0.8787732124328613}], ICD10CMConcepts [{R07.9 'Chest pain, unspecified'}, {M79.602 'Pain in left arm'}, {R07.89 'Other chest pain'}, {M79.632 'Pain in left forearm'}, {M79.603 'Pain in arm, unspecified'}], Attributes [{Type SYSTEM_ORGAN_SITE, Id 8, 139-144 'chest'}, {Type QUALITY, Id 10, 150-175}, {Type DIRECTION, Id 11, 167-171 'left'}, {Type SYSTEM_ORGAN_SITE, Id 12, 167-175 'left arm'}]}.
  Actual: {Id 6, Text 'chest pain', Category MEDICAL_CONDITION, Type DX_NAME, Score 0.9240000247955322, BeginOffset 139, EndOffset 149, Attributes [{Type SYSTEM_ORGAN_SITE, Score 0.8999999761581421, RelationshipScore 0.949999988079071, Id 5, 139-144 'chest', Traits [], Category 'DX_NAME', RelationshipType 'SYSTEM_ORGAN_SITE'}, {Type QUALITY, Score 0.978335976600647, RelationshipScore 0.949999988079071, Id 7, 150-175, ...}, ...]} — no ICD10CMConcepts member, empty entity Traits, renumbered Ids, repeated constant RelationshipScore 0.949999988079071, extra attribute members Category/RelationshipType.

Cause 2 — comprehendmedical-infer-rxnorm-medications#task#1, InferRxNorm, divergence_key `...|InferRxNorm|status=200->200|keys=$.Entities[0],$.Entities[1],$.ModelVersion`:
  Expected $.Entities[0]: {Id 13, Text 'metformin', Category MEDICATION, Type GENERIC_NAME, BeginOffset 188, EndOffset 197, Score 0.821601390838623, RxNormConcepts [{861007 'metformin hydrochloride 500 mg oral tablet'}, {860975 '24 hr metformin hydrochloride 500 mg extended release oral tablet'}, {6809 'metformin'}, {1807917 ...}, {861819 ...}], Attributes [{DOSAGE Id 14 '500 mg'}, {ROUTE_OR_MODE Id 15 'orally'}, {FREQUENCY Id 16 'twice daily'}]}.
  Actual: {Id 2, Text 'metformin', Category MEDICATION, Type GENERIC_NAME, Score 0.8399999737739563, BeginOffset 188, EndOffset 197, Attributes [{DOSAGE Score 0.9660000205039978 RelationshipScore 0.949999988079071 Id 3}, {ROUTE_OR_MODE Score 0.8999999761581421 RelationshipScore 0.7899999618530273 Id 4}, {FREQUENCY Score 0.9359999895095825 RelationshipScore 0.7099999785423279 Id 5}]} — no RxNormConcepts member; $.Entities[1] and $.ModelVersion likewise diverge.

Cause 3 — comprehendmedical-infer-snomedct-concepts#task#1, InferSNOMEDCT, divergence_key `...|InferSNOMEDCT|status=200->200|keys=` 43 JSON paths including $.Entities[0].Attributes[0].SNOMEDCTConcepts[2..4].Code/.Description, $.Entities[1].SNOMEDCTConcepts[2..4].Code/.Description, $.Entities[2].Attributes[0].SNOMEDCTConcepts, $.Entities[2].Attributes[1].SNOMEDCTConcepts, $.Entities[2].SNOMEDCTConcepts[1..4], $.Entities[3], $.Entities[4].Attributes[0..3].SNOMEDCTConcepts[*], $.Entities[4].SNOMEDCTConcepts[1..4], $.Entities[5], $.SNOMEDCTDetails.VersionDate. Sample value_mismatches:
  $.Entities[0].Attributes[0].SNOMEDCTConcepts[2].Code: expected '258199000', got '422014003'; .Description: expected 'Type 3 (qualifier value)', got 'Disorder due to type 2 diabetes mellitus (disorder)'.
  $.Entities[0].Attributes[0].SNOMEDCTConcepts[3].Code: expected '410657003' ('Type (attribute)'), got '472969004' ('History of diabetes mellitus type 2 (situation)').
  $.Entities[1].SNOMEDCTConcepts[3].Code: expected '827068008' ('Stage 2 hypertension (finding)'), got '31992008' ('Secondary hypertension (disorder)').
  $.Entities[2].Attributes[0].SNOMEDCTConcepts: missing (expected a 5-element list beginning {392570002 'Blood pressure finding (finding)'}).

Context: the recurring constants (0.949999988079071, 0.8999999761581421) and the absence of every *Concepts list are the signature of a hand-written term table rather than of entity detection plus ontology linking.

## Steps to Reproduce
1. Boot the emulator from this checkout and point an AWS SDK/CLI `comprehendmedical` client at its data listener.
2. Cause 1: replay fixture `comprehendmedical-infer-icd10cm-conditions`, step `task#1` — i.e. `aws comprehendmedical infer-icd10cm --text '<the fixture's clinical note containing a chest-pain mention radiating to the left arm>'`. Observe HTTP 200 whose `Entities[]` entry for the chest-pain span has no `ICD10CMConcepts` member, an empty `Traits` list, and attributes carrying `Category`/`RelationshipType` with a constant `RelationshipScore`, where the recorded AWS response returns a five-entry ranked `ICD10CMConcepts` list and the SYMPTOM trait.
3. Cause 2: replay fixture `comprehendmedical-infer-rxnorm-medications`, step `task#1` — `aws comprehendmedical infer-rx-norm --text '<the fixture's note listing a generic medication with dose, route and frequency>'`. Observe HTTP 200 whose `Entities[0]`/`Entities[1]` carry no `RxNormConcepts` member and whose `ModelVersion` differs from the recorded one.
4. Cause 3: replay fixture `comprehendmedical-infer-snomedct-concepts`, step `task#1` — `aws comprehendmedical infer-snomedct --text '<the fixture's note mentioning type 2 diabetes, hypertension and a blood-pressure measurement>'`. Observe HTTP 200 whose entity and attribute `SNOMEDCTConcepts` lists diverge from the second-ranked concept onward, are absent for several attributes, omit two entities, and whose `SNOMEDCTDetails.VersionDate` differs.
5. Diff each response against the fixture's recorded response body; the replay reports the three clusters above with verdict `mismatch` (expected 200, actual 200).
