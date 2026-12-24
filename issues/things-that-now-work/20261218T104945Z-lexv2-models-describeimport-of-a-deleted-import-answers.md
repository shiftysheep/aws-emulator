Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lexv2-models.deleted-locale-import-forgets-its-record-but-keeps-the-imported-locale
Issue-Shape-Id: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Key: lexv2-models.deleted-locale-import-forgets-its-record-but-keeps-the-imported-locale|run#36|AssertionError|assert gone == (_GONE, "Failed to retrieve resource since it does not exist"), (
Issue-Finder-Service: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Trace-Services: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Commit: 25208730feb4a9edc212952d5e0098fe67f1a24d

# lexv2-models DescribeImport of a DELETED import answers the wrong 404 sentence ("Unable to describe the specified Resource because it couldn't be found" instead of "Failed to retrieve resource since it does not exist")

> _Note: this issue was identified against the code base at commit `25208730feb4a9edc212952d5e0098fe67f1a24d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeImport

## Description
One net-new root cause on the lexmodelsv2 import slice, reached from a healthy, Completed bot-locale import — the import pipeline itself works; only the not-found sentence of a read after DeleteImport diverges.

Cause 1 of 1: after DeleteImport settles, DescribeImport of that importId is refused with the right error shape but the wrong message.
Failing check: lexv2-models.deleted-locale-import-forgets-its-record-but-keeps-the-imported-locale.
AWS: Smithy lexmodelsv2 DescribeImport (GET /imports/{importId}) models ResourceNotFoundException with httpError 404. Once DeleteImport (DELETE /imports/{importId}, 202) has completed, the import is no longer described, and the refusal AWS serves is 404 ResourceNotFoundException with this service's one sentence for a resource it does not hold: "Failed to retrieve resource since it does not exist" — fixed text in its entirety, no variable part, no id interpolated. That is the same sentence the service already uses for DescribeBot of a deleted bot, which this very check also asserts and which the emulator already gets right. (Recorded behaviour for the sentence itself; the model fixes only the error shape and status.)
Emulator: the deleted import is correctly no longer served, and the code/status are right (ResourceNotFoundException, 404), but the message is "Unable to describe the specified Resource because it couldn't be found". The emulator deliberately keeps a SECOND not-found sentence for this read and selects it whenever the importId is one the service once issued (which includes every deleted job, since the job record is retained in status Deleting).
Why: a client that distinguishes "this resource is gone" from other 404s by the service's documented sentence — including retry/cleanup logic and recorded-response fixtures — does not recognise the refusal, and the same service answers two different sentences for the same condition (a gone bot vs. a gone import), which AWS does not do.
Fix: the DescribeImport handler's not-found branch in the lexmodelsv2 ops crate, and the second not-found sentence it selects from, which the import state module defines; the deleted/never-issued split that drives the choice is what has to go, not the 404 itself. See Traces for the exact lines.
Traces: lexv2-models.deleted-locale-import-forgets-its-record-but-keeps-the-imported-locale.

## Evidence
Suite simparity-behavioral-aws-v1, service heading `### lexv2-models` (61/88 passed). Ids, names and suffixes below come from one run and are the variable parts of the request, not requirements.

[mismatch] lexv2-models.deleted-locale-import-forgets-its-record-but-keeps-the-imported-locale:
  AssertionError: DescribeImport of the deleted import answered ('ResourceNotFoundException', "Unable to describe the specified Resource because it couldn't be found")
  The check's expectation: ("ResourceNotFoundException", "Failed to retrieve resource since it does not exist").
The check reached that assertion only after everything before it passed: CreateExport/DescribeExport of a built source locale Completed, the archive uploaded through the issued upload URL, StartImport(botLocaleImportSpecification) reached Completed with importedResourceId == "en_US", ListImports listed the one import, DeleteImport was accepted and DescribeImport stopped serving the job.

Message parts: "Failed to retrieve resource since it does not exist" is entirely fixed text — no id, name or timestamp is interpolated into it.

Code: services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/src/ops/describe_import.rs:188-205 computes `issued = store.issued_import_upload(id).is_some() || store.imports.contains_key(id)` and, when the job is absent or `deleted()`, answers `IMPORT_NOT_FOUND_MESSAGE` for an issued id and `RESOURCE_NOT_FOUND_MESSAGE` otherwise. A deleted import keeps its record in status Deleting (services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/src/state/imports.rs:480-492), so `issued` is always true for it and the divergent sentence is always chosen. The two constants are state/imports.rs:121-122 ("Unable to describe the specified Resource because it couldn't be found") and state.rs:1023 ("Failed to retrieve resource since it does not exist").

Smithy (services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/smithy-model/com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2.json): DescribeImport GET /imports/{importId}, errors ResourceNotFoundException(404)/ValidationException(400)/ThrottlingException(429)/InternalServerException(500); DeleteImport DELETE /imports/{importId} success 202, errors PreconditionFailedException(412)/ValidationException(400)/ServiceQuotaExceededException(402)/ThrottlingException(429)/InternalServerException(500).

Related but not covering this: the open issue 20261209T132124Z-lexv2-models-7-net-new-causes-in-refusal.md (Cause 6) mentions the "Unable to describe the specified Resource because it couldn't be found" sentence for an importId no job was ever recorded under; it carries no cause for the read of a DELETED import and does not list this check.

## Steps to Reproduce
1. CreateBot + CreateBotLocale + CreateIntent on a source bot and BuildBotLocale it; CreateExport(botLocaleExportSpecification, fileFormat=LexJson) and download the archive once DescribeExport reports Completed.
2. Create a target bot. CreateUploadUrl -> importId; PUT the archive to the issued uploadUrl (200).
3. StartImport(importId, mergeStrategy="FailOnConflict", resourceSpecification={botLocaleImportSpecification:{botId:<target>, botVersion:"DRAFT", localeId:"en_US", nluIntentConfidenceThreshold:0.6}}); poll DescribeImport until importStatus == "Completed".
4. DeleteImport(importId=<that id>); poll until DescribeImport stops serving the job.
5. DescribeImport(importId=<that id>) -> expect HTTP 404 ResourceNotFoundException with message exactly "Failed to retrieve resource since it does not exist". Observed: 404 ResourceNotFoundException with "Unable to describe the specified Resource because it couldn't be found".
   (A second DeleteImport of the same id still answers 412 PreconditionFailedException "Import with id <importId> in the request path does not exist.", and the imported locale/intent survive — those parts already match.)
