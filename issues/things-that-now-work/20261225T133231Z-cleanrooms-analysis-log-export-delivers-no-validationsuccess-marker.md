Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cleanrooms.start-analysis-log-export-without-export-ability-rejected
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms.start-analysis-log-export-without-export-ability-rejected|run#39|AssertionError|assert delivered.get("with/logs/validationSuccess") == 0 and any(
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Commit: 1b1385ab30ac805a24305723b7e63eee90188a1d

# cleanrooms analysis log export delivers no validationSuccess marker and writes the log object at a non-AWS S3 key layout (2 causes)

> _Note: this issue was identified against the code base at commit `1b1385ab30ac805a24305723b7e63eee90188a1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartAnalysisLogExport

## Description
The Clean Rooms analysis-log export that SUCCEEDS delivers the wrong set of S3 objects under the caller's configured keyPrefix. Two distinct causes, both in the export's write path (`settle_analysis_log_exports` / `analysis_log_export_object_key` in services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/src/state/analysis_log_exports.rs). Both are grounded in the single failing check cleanrooms.start-analysis-log-export-without-export-ability-rejected, whose control half (the twin membership that DOES hold CAN_EXPORT_QUERY_ANALYSIS_LOG) exports successfully and then inspects the delivered keys. Neither is covered by the open issue 20261224T131858Z-cleanrooms-getanalysislogexport-resourcenotfoundexception-message-text-diverges-from-aws.md, which is about a GetAnalysisLogExport not-found message only.

Cause 1 of 2: the zero-byte `validationSuccess` destination-probe object is never written.
AWS: recorded behavior only — the Smithy model (StartAnalysisLogExport, AnalysisLogExportResultConfiguration -> AnalysisLogExportOutputConfiguration -> AnalysisLogExportS3OutputConfiguration{bucket required, keyPrefix @length 0..512 @pattern ^[\w!.=*/-]*$}) describes only the destination, not the object layout. The recording shows that, because Clean Rooms "writes the exported logs using your own identity" and must first prove it can write there, a SUCCESS export leaves a zero-length object named `validationSuccess` directly at the configured key prefix: key `<keyPrefix>validationSuccess`, Size 0. The fixed part is the object name `validationSuccess` and the size 0; the variable part is the keyPrefix taken verbatim from the request's resultConfiguration.outputConfiguration.s3.keyPrefix (in the failing run that prefix happened to be `with/logs/`, which is a per-run value, not part of the requirement).
Emulator: ListObjectsV2 on the destination prefix after the export reports SUCCESS returns only one key, the log object; there is no `<keyPrefix>validationSuccess` entry at all (`delivered.get("<prefix>validationSuccess")` is None, not 0).
Why: a client that checks for the destination-permission marker before consuming an export — the documented signal that Clean Rooms could write to the bucket — concludes the export never validated its destination, even though the API reports status SUCCESS. Tooling that lists the prefix and expects the marker-plus-logs pair sees an incomplete delivery.
Fix: the export write path (the state slice that materializes a due export's objects), which must emit the zero-byte marker at the configured prefix in addition to the log payload.
Traces: cleanrooms.start-analysis-log-export-without-export-ability-rejected.

Cause 2 of 2: the exported log object's key uses `<collaborationId>/<analysisId>/<exportId>/analysis-log.json` instead of AWS's `analysis=<analysisId>/<exportId>/...` layout.
AWS: recorded behavior only — the model says nothing about the object path. The recording shows every exported log object sits under a folder whose first segment after the key prefix is the literal token `analysis=` followed by the analysis (protected query) id, then the analysis log export id: the delivered key contains the substring `analysis=<analysisId>/<exportId>/`. Fixed text: the literal `analysis=` prefix and the `/` separators; variable parts: the analysisId from the request (StartAnalysisLogExport.analysisId) and the analysisLogExportId the emulator minted and returned in AnalysisLogExport$analysisLogExportId.
Emulator: the key is built as `<keyPrefix>/<collaborationId>/<analysisId>/<exportId>/analysis-log.json` — three bare UUID segments led by the COLLABORATION id and with no `analysis=` token (the replay delivered `with/logs/15103ad6-.../ba20aa38-.../a776d3ca-.../analysis-log.json`), so no delivered key contains `analysis=<analysisId>/<exportId>/`.
Why: a client that resolves the exported logs by constructing the documented path from the analysisId and the export id it got back from StartAnalysisLogExport — or that filters a listing on the `analysis=` partition token — finds no objects, so the logs are undiscoverable even though they were written. The collaboration id leading the path also leaks a resource id the caller never supplied in the request.
Fix: the key-construction helper in the export's state slice (analysis_log_export_object_key) and the claim/write path that calls it.
Traces: cleanrooms.start-analysis-log-export-without-export-ability-rejected.

## Evidence
Failing check: [mismatch] cleanrooms.start-analysis-log-export-without-export-ability-rejected

AssertionError: control export wrote ['with/logs/15103ad6-c3e5-4455-b15a-15d971c64b72/ba20aa38-2585-4d2a-98ed-c0e6b8aef6a1/a776d3ca-0be1-4a05-8d05-180d44050e00/analysis-log.json']

The check's assertion on the membership that HOLDS CAN_EXPORT_QUERY_ANALYSIS_LOG, after the export reached status SUCCESS and ListAnalysisLogExports reported it:
    delivered = _keys(s3, results, "<prefix>")
    assert delivered.get("<prefix>validationSuccess") == 0 and any(
        f"analysis={analysisId}/{exportId}/" in k for k in delivered)

Expected (recorded AWS) keys under the configured keyPrefix:
  - <keyPrefix>validationSuccess                      (Size 0)
  - <keyPrefix>analysis=<analysisId>/<exportId>/...   (the log payload)

Actual (emulator) keys under the configured keyPrefix:
  - <keyPrefix><collaborationId>/<analysisId>/<exportId>/analysis-log.json
  (no validationSuccess object; no `analysis=` path token; an extra collaboration-id segment)

Note: the refusal half of the check passes — the membership lacking the ability is correctly refused AccessDeniedException with the expected message, nothing is listed for it and nothing is written under its prefix. Only the successful control export's delivered object set diverges.

Smithy consulted: StartAnalysisLogExport (POST /memberships/{membershipIdentifier}/analysislogexports, 200, errors AccessDeniedException 403 / ValidationException 400 / ResourceNotFoundException 404 / ServiceQuotaExceededException 402 / ThrottlingException 429 / InternalServerException 500); AnalysisLogExportS3OutputConfiguration{bucket required, keyPrefix @length 0..512 @pattern ^[\w!.=*/-]*$} — the model constrains the destination only and states no object layout, so the layout above is recorded behavior only.

## Steps to Reproduce
1. Create a collaboration with creatorMemberAbilities including CAN_EXPORT_QUERY_ANALYSIS_LOG (analyticsEngine SPARK) and a membership in it with a default result configuration.
2. Create a configured table over a Glue table, give it a CUSTOM analysis rule allowing ANY_QUERY, and associate it with the membership.
3. StartProtectedQuery (type SQL, a worker computeConfiguration) and wait for status SUCCESS.
4. StartAnalysisLogExport(membershipIdentifier=<membership>, analysisId=<query id>, analysisType=PROTECTED_QUERY, resultConfiguration={outputConfiguration:{s3:{bucket:<results bucket>, keyPrefix:"<prefix>/"}}}).
5. Poll GetAnalysisLogExport until status == SUCCESS.
6. s3 ListObjectsV2(Bucket=<results bucket>, Prefix="<prefix>/").
   Expected: a zero-byte object at "<prefix>/validationSuccess" plus at least one key containing "analysis=<query id>/<export id>/".
   Actual: a single key "<prefix>/<collaboration id>/<query id>/<export id>/analysis-log.json" and no validationSuccess marker.
