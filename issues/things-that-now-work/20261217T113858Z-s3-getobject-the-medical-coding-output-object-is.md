Issue-Source: trace-sweep-divergence
Issue-Trace: connecthealth-medical-coding-job-results-and-feedback
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connecthealth-medical-coding-job-results-and-feedback
Issue-Shape-Id: com.amazonaws.connecthealth#ConnectHealth
Issue-Key: s3|GetObject|2xx->2xx|$.medicalCodes
Issue-Finder-Service: com.amazonaws.connecthealth#ConnectHealth
Issue-Trace-Services: com.amazonaws.connecthealth#ConnectHealth
Issue-Commit: 479ac13d18410581b063d6c35739e57eddcfccee

# s3 GetObject: the medical-coding output object is served without the top-level medicalCodes array

> _Note: this issue was identified against the code base at commit `479ac13d18410581b063d6c35739e57eddcfccee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
Cause 1 of 1: the object a completed medical coding job writes to its configured output location is served with a body that has no top-level `medicalCodes` member, so reading the job's results through S3 yields nothing.

AWS: a medical coding job writes its results to the S3 location the start request configured, and the job's own `medicalCodingOutput.uri` is "The Amazon S3 location of the medical codes that the job generated" (Smithy, connecthealth: StartMedicalCodingJob.outputDataConfig -> MedicalCodingOutputDataConfig.s3OutputPath @required; GetMedicalCodingJob.medicalCodingOutput). Neither the S3 model nor the connecthealth model declares a shape for the document body, so the document schema is recorded behavior only: GetObject on that key answers HTTP 200 with a JSON body whose TOP-LEVEL member is `medicalCodes`, a NON-EMPTY array. Each element carries `sequence`, `system`, `name`, a `description` (the code's official descriptor, with any applied modifiers appended as "(Modifiers: <codes>)"), `unit`, a `confidence` number, a `linkedCodes` list (entries naming `name`, `system`, `linkageSequence`, `sequence`) and an `evidence` list whose entries carry `text` plus `startOffset`/`endOffset` that index the job's own input text, so that text[startOffset:endOffset] is exactly the quoted passage; a code with modifiers also carries a `modifiers` list of {code, description}. The values are the job's own — the input text's sentences and the codes derived from them — never a fixed example.

Emulator: GetObject answers HTTP 200 for the key, but the served body has no `medicalCodes` member at all (the replay reports `$.medicalCodes: missing ... got None`). The connecthealth state writes its own PascalCase summary document instead — {"JobId","GeneratedAt","DatasetId","InputCharacterCount","MedicalCodes":{"Icd10Codes":[],"CptCodes":[],"TotalCount":0}} — so even after a key rename the code set is empty and no code carries description/unit/confidence/evidence/linkedCodes/modifiers.

Why: the medical-coding API hands a client nothing but a URI — the whole result of the feature is this object. A client that reads the documented `medicalCodes` member gets a KeyError and cannot see a single generated code; a feedback or review flow that anchors evidence spans into the clinical note has no offsets to anchor on.

Fix: the document the medical-coding run state delivers to the output location (the codes-document builder in connecthealth's medical-coding run state, reached over S3 by GetObject) must emit the recorded schema — a top-level `medicalCodes` array of {sequence, system, name, description, unit, confidence, linkedCodes[], evidence[{text, startOffset, endOffset}], modifiers[] when applicable} derived from the job's own stored input text so each evidence span is literally that text at its offsets. Nothing in the S3 object serving path is at fault: it returns whatever body was stored.

Note: open issue 20261216T224526Z-connecthealth-3-net-new-causes-the-medical-coding.md describes the same document from the behavioral suite (its Cause 1), but it does NOT carry this fixture step's replay key and it describes a narrower element shape (no description/confidence/linkedCodes/modifiers, which this recording requires), so this wire cause is filed here and must be re-replayed against this step.

Traces: connecthealth-medical-coding-job-results-and-feedback#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture connecthealth-medical-coding-job-results-and-feedback, step task#6, service s3, operation GetObject, expected status 200 and 200 observed:
  Expected $.medicalCodes: a non-empty array; its elements carry sequence, system, name, description, unit (1), confidence (e.g. 0.98 / 0.9), linkedCodes (e.g. [{name, system, linkageSequence, sequence}]), evidence entries {text, startOffset, endOffset} whose offsets cut the job's input note into the quoted sentences, and, for a code with modifiers, modifiers [{code, description}].
  Actual   $.medicalCodes: missing (got None) — the served body has no such member.

The stored document is built by the connecthealth medical-coding run state's codes_document (services/service-com-amazonaws-connecthealth-connecthealth/src/state/medical_coding_run.rs, ~lines 272-286), which emits {"JobId","GeneratedAt","DatasetId","InputCharacterCount","MedicalCodes":{"Icd10Codes":[],"CptCodes":[],"TotalCount":0}} — wrong member names and, by construction, no codes.

## Steps to Reproduce
1. Create an S3 bucket in the request Region.
2. CreateDomain (connecthealth), then StartMedicalCodingJob(domainId, text=<a clinical note of several sentences>, outputDataConfig={s3OutputPath: s3://<bucket>/<prefix>/}).
3. Poll GetMedicalCodingJob until jobStatus is SUCCEEDED and read medicalCodingOutput.uri.
4. S3 GetObject that URI and parse the body as JSON, then read the top-level "medicalCodes" member.
Observed: the member is absent (the body uses "MedicalCodes" with empty Icd10Codes/CptCodes and TotalCount 0).
Expected: HTTP 200 with a non-empty top-level "medicalCodes" array whose entries carry sequence/system/name/description/unit/confidence/linkedCodes/evidence (and modifiers where applied), each evidence span satisfying note[startOffset:endOffset] == text.
