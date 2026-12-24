Issue-Source: trace-sweep-divergence
Issue-Trace: connecthealth-medical-coding-job-results-and-feedback
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connecthealth-medical-coding-job-results-and-feedback
Issue-Shape-Id: com.amazonaws.connecthealth#ConnectHealth
Issue-Key: s3|GetObject|2xx->2xx|$.medicalCodes[*]
Issue-Finder-Service: com.amazonaws.connecthealth#ConnectHealth
Issue-Trace-Services: com.amazonaws.connecthealth#ConnectHealth
Issue-Commit: c2e7744d32c8f267fcb0a1c24b52523a74b78ef9

# s3 GetObject: medical-coding codes document omits description/confidence/linkedCodes/modifiers and cites term-level evidence

> _Note: this issue was identified against the code base at commit `c2e7744d32c8f267fcb0a1c24b52523a74b78ef9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
Cause 1 of 1: the object a completed medical coding job writes to its configured output location is now served WITH a top-level `medicalCodes` array (an earlier filing covered its total absence), but every entry of that array is the wrong record: it carries only {system, name, unit, evidence} and cites term-level evidence, so a client reading the job's result still cannot see a code's descriptor, its confidence, the codes it is linked to, or the passages of the note it was read from.

AWS: a medical coding job "generates medical codes (ICD-10 and CPT) for clinical text" and writes them to the S3 location the start request configured (Smithy, connecthealth: StartMedicalCodingJob.text @required/@sensitive, StartMedicalCodingJob.outputDataConfig -> MedicalCodingOutputDataConfig @required; GetMedicalCodingJob.medicalCodingOutput -> MedicalCodingOutput, which carries only the object's URI). Neither the connecthealth model nor the S3 model declares a shape for the document body, so the document schema is RECORDED BEHAVIOR ONLY: S3 GetObject on that key answers HTTP 200 with a JSON body whose single top-level member `medicalCodes` is a non-empty array, and EACH entry carries all of:
  - `sequence` and `system` and `name` — the entry's ordinal, the code set it belongs to and the code as that set spells it;
  - `description` — the code set's OFFICIAL DESCRIPTOR for that code, with any applied modifiers appended in the fixed form "(Modifiers: <modifier codes>)";
  - `unit` — how many of the code the note supports;
  - `confidence` — the coding pass's own score for the entry, a number in [0,1];
  - `linkedCodes` — the entries this one is justified by, each naming `name`, `system`, `linkageSequence` and `sequence` (EMPTY list for a diagnosis entry; for a procedure/CPT line item it names the diagnosis entry that supports it);
  - `modifiers`, present only where modifiers apply, each {code, description} with the code set's descriptor for the modifier;
  - `evidence` — the passages of the job's OWN input text the entry was read from, as the note's SENTENCES, each {text, startOffset, endOffset} with note[startOffset:endOffset] == text, and a coded note's entries citing the sentences of that note rather than a single matched term.
The recorded response additionally shows that a note is coded into BOTH ontologies: a diagnosis entry (ICD-10) and a procedure entry (CPT) for the encounter, the latter carrying modifiers and a linkedCodes entry pointing back at the diagnosis. The recorded values (descriptor text, 0.98/0.9, modifier 95, the three sentences of that note) are one run's fill of that template, not the requirement.

Emulator: GetObject answers HTTP 200 and the body does carry `medicalCodes`, but the replay reports `$.medicalCodes[0]` and `$.medicalCodes[1]` as missing against the expected records: each served entry is only {"system":"ICD10","name":<code>,"unit":1,"evidence":[{"text":<matched term>,"startOffset":..,"endOffset":..}]}. Concretely the served entries (a) have no `sequence`, `description`, `confidence`, `linkedCodes` or `modifiers` member at all, (b) cite the matched ENTITY SPAN as evidence (the bare term, e.g. a single word at offsets 27..39) instead of the note's sentences, and (c) contain only ICD-10 diagnosis codes — no CPT procedure entry for the encounter is ever produced, so the second entry is a second diagnosis code instead of the encounter's procedure line item.

Why: the medical-coding API hands a client nothing but a URI, so this document is the entire result of the feature. A client that renders a coded encounter has no descriptor to display and no confidence to threshold on, a claims/billing flow sees no CPT line item and no modifier and no diagnosis linkage so it cannot assemble a claim at all, and a review/feedback flow that anchors evidence into the clinical note highlights one word instead of the sentence the code was read from — all without any error, because the response is a successful 200.

Fix: the codes-document builder and the entity-to-code mapping in connecthealth's medical-coding state — it must emit the recorded entry shape (sequence/system/name/description/unit/confidence/linkedCodes/evidence, plus modifiers where applied), derive `description` from the code set's descriptor for the code (appending "(Modifiers: ...)" when modifiers apply), carry the coding pass's score as `confidence`, cite the job's own stored input text by SENTENCE so each evidence span satisfies note[startOffset:endOffset] == text, and code the encounter into CPT as well as ICD-10 with the procedure entry's `linkedCodes` naming the supporting diagnosis entry. Nothing in the S3 object-serving path is at fault: GetObject returns whatever body was stored.

Note: open issue 20261217T113858Z-s3-getobject-the-medical-coding-output-object-is.md describes the EARLIER state of this same object (no `medicalCodes` member at all, a PascalCase summary document). That member now exists, the replay no longer attributes this failure to that issue (owned_by is empty for this cluster), and the remaining fault is the ENTRY shape, so this cause is filed here and must be re-replayed against this step.

Traces: connecthealth-medical-coding-job-results-and-feedback#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture connecthealth-medical-coding-job-results-and-feedback, step task#6, service s3, operation GetObject, expected status 200 and 200 observed (verdict mismatch, divergence key service=s3|GetObject|status=200->200|keys=$.medicalCodes[0],$.medicalCodes[1]).

  $.medicalCodes[0]: missing.
    Expected an entry carrying sequence, system, name (shape-asserted), description = the code's official descriptor, unit = 1, confidence (recorded 0.98), linkedCodes = [] and evidence = the three sentences of the job's input note, each {text, startOffset, endOffset} covering a whole sentence (recorded spans 0-40, 41-86, 113-170).
    Actual {"system": "ICD10", "name": "I10", "unit": 1, "evidence": [{"text": "hypertension", "startOffset": 27, "endOffset": 39}]} — no sequence/description/confidence/linkedCodes, and the single evidence entry is the matched term, not a sentence.

  $.medicalCodes[1]: missing.
    Expected the encounter's PROCEDURE entry: description = the CPT office-visit descriptor with its modifiers appended in the form "(Modifiers: <codes>)", unit = 1, confidence (recorded 0.9), linkedCodes = [{name, system, linkageSequence, sequence}] naming the diagnosis entry that supports it, modifiers = [{code, description}] with the code set's descriptor for the modifier, and the same sentence-level evidence as entry 0.
    Actual {"system": "ICD10", "name": "R07.9", "unit": 1, "evidence": [{"text": "chest pain", "startOffset": 90, "endOffset": 100}]} — a second ICD-10 diagnosis code with no description/confidence/linkedCodes/modifiers at all.

In the checkout, the stored document is built by services/service-com-amazonaws-connecthealth-connecthealth/src/state/medical_codes.rs: medical_codes_document (~lines 306-327) serializes only system/name/unit/evidence per entry, and codes_from_entities (~lines 247-301) builds each evidence entry from the linking pass's own BeginOffset/EndOffset entity span (the matched term) and only ever sets system = ICD10 (ICD10_CODE_SYSTEM, ~line 54), with no CPT pass. It is written to the configured location by deliver_medical_codes in src/state/medical_coding_run.rs (~lines 332-355).

## Steps to Reproduce
1. Create an S3 bucket in the request Region.
2. CreateDomain (connecthealth), then StartMedicalCodingJob(domainId, text=<a clinical note of several sentences stating a diagnosis and an encounter>, encounterContext=<the encounter>, outputDataConfig={s3OutputPath: s3://<bucket>/<prefix>/}).
3. Poll GetMedicalCodingJob until jobStatus is SUCCEEDED and read medicalCodingOutput.uri.
4. S3 GetObject that URI, parse the body as JSON and inspect each element of the top-level "medicalCodes" array.
Observed: every element carries only system/name/unit/evidence; no sequence, description, confidence, linkedCodes or modifiers member exists, each evidence entry quotes a single matched term rather than a sentence of the note, and only ICD-10 diagnosis codes appear (no CPT procedure entry, no modifier, no diagnosis linkage).
Expected: HTTP 200 whose medicalCodes entries each carry sequence/system/name/description/unit/confidence/linkedCodes/evidence (and modifiers where applied), with evidence spans that are the note's sentences satisfying note[startOffset:endOffset] == text, and with the encounter coded into CPT as well as ICD-10, the procedure entry naming its supporting diagnosis in linkedCodes.
