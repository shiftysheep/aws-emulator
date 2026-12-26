Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mgn__s3.import-inventory-creates-associated-wave-and-application mgn__s3.exported-inventory-reimport-updates-application-in-place mgn__s3.start-export-non-csv-key-rejected mgn__s3.start-import-reused-token-other-source-rejected
Issue-Key: mgn__s3|StartImport|UninitializedAccountException
Issue-Key: mgn|CreateWave|UninitializedAccountException
Issue-Key: mgn|StartExport|UninitializedAccountException
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService com.amazonaws.s3#AmazonS3
Issue-Commit: ffc006cb70d9890ca2b728b4fd1e43b307699abb

# mgn__s3: the account-initialization gate refuses every MGN operation, so the whole S3 inventory import/export surface is unreachable

> _Note: this issue was identified against the code base at commit `ffc006cb70d9890ca2b728b4fd1e43b307699abb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartImport

## Description
One root cause, grounded in four failing checks that the replay reported neither ALREADY FILED nor OWNED by an open issue. Why this is not already covered: open issue 20261225T235616Z-mgn-account-gate-refuses-remote-source-action-and.md describes the same gate on StartExport/StartImport but is a WIRE issue whose replay keys are fixture steps (mgn-inventory-export-to-own-bucket#task#2, mgn-inventory-import-of-own-application-succeeds#task#4) and carries none of the behavioral check ids below; 20261225T235616Z-mgn-account-gate-refuses-every-create-createapplication-createwave.md likewise covers CreateWave only by wire key, and 20261222T081535Z-mgn-reopens-mgn-account-initialization-gate-refuses-the-served--r2.md covers a different operation set. A fix closing any of them would leave these four behavioral checks unreplayed.

Cause 1 of 1: every MGN handler consults the account-initialization flag before doing anything and answers HTTP 400 UninitializedAccountException "Account not initialized", and nothing on the replayed path ever records the served account as onboarded, so the gate is unpassable.
AWS: Smithy (services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json) models UninitializedAccountException (errorKind client, httpError 400) on StartImport, StartExport, CreateWave, ListImports, ListImportErrors and the rest of this surface — but only for an account the service was never initialized in. For an initialized account: StartImport POST /StartImport answers 202 with importTask (generated importID ^import-[0-9a-zA-Z]{17}$, arn, the request's s3BucketSource echoed, creationDateTime, status, progressPercentage, summary, tags), with errors ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), ValidationException(400); StartExport POST /StartExport answers 202 with exportTask, requiring s3Bucket (pattern ^[a-zA-Z0-9.\-_]{1,255}$) and s3Key (pattern ^[^\x00]{1,1020}\.csv$); CreateWave POST /CreateWave answers 201 with waveID (^wave-[0-9a-zA-Z]{17}$), arn, name, description, isArchived, waveAggregatedStatus, creationDateTime, lastModifiedDateTime, tags; ListImports and ListImportErrors answer 200 with items (and nextToken when paging). InitializeService itself is modeled POST /InitializeService with success code 204 and only AccessDeniedException(403)/ValidationException(400) — it is not an error path a client is expected to rediscover per call. All four checks are tagged "requires:mgn-initialized", i.e. they are replayed against an account the service treats as onboarded.
Emulator: the FIRST MGN call of each check is refused with HTTP 400, __type com.amazon.mgn#UninitializedAccountException and message "Account not initialized" (that whole sentence is fixed text, with no variable part), and the modeled success body is absent entirely — importTask, exportTask, waveID/arn and items are all missing.
Why: the entire Application Migration Service inventory surface is unusable. An inventory CSV in S3 can never be imported, no wave or application is ever created from it, no export task writes a CSV back to a bucket, and the refusal classes these checks exist to grade — StartExport refusing a non-.csv key with BadRequestException "Invalid request body", and StartImport refusing a replayed clientToken that names a different source object with ConflictException — are unreachable because the first call never succeeds.
Failing checks: mgn__s3.import-inventory-creates-associated-wave-and-application (StartImport), mgn__s3.exported-inventory-reimport-updates-application-in-place (CreateWave), mgn__s3.start-export-non-csv-key-rejected (StartExport), mgn__s3.start-import-reused-token-other-source-rejected (StartImport).
Fix: the shared account-initialization gate the MGN handlers consult — services/service-com-amazonaws-mgn-applicationmigrationservice/src/state.rs and the per-operation handlers under src/ops/ (start_import.rs, start_export.rs, create_wave.rs) — the served account must be treated as initialized so each handler runs its own logic and its own modeled refusals.

Traces: the four check ids in trace_ids.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 3442/3774 checks passed (91.2%). mgn__s3 failed all four of its checks, none OWNED and none ALREADY FILED.

All four fail on their first MGN call with the identical response — HTTP 400, body {"message": "Account not initialized", "__type": "com.amazon.mgn#UninitializedAccountException"}:
  mgn__s3.import-inventory-creates-associated-wave-and-application: botocore.errorfactory.UninitializedAccountException: An error occurred (UninitializedAccountException) when calling the StartImport operation: Account not initialized.
    Expected (Smithy): HTTP 202 with importTask {importID matching ^import-[0-9a-zA-Z]{17}$, arn, s3BucketSource echoed as {s3Bucket, s3Key}, creationDateTime, status, progressPercentage, summary, tags}; then ListImports reports the task SUCCEEDED with summary counts (waves created 1, applications created 1, servers 0), ListImportErrors reports items == [], and ListWaves/ListApplications each report exactly one entry under the names the CSV gave them with the application placed in that wave.
  mgn__s3.exported-inventory-reimport-updates-application-in-place: same 400 "Account not initialized" when calling CreateWave, where Smithy models HTTP 201 with waveID/arn/name/description/isArchived/waveAggregatedStatus/creationDateTime/lastModifiedDateTime/tags.
  mgn__s3.start-export-non-csv-key-rejected: same 400 when calling StartExport, where Smithy models HTTP 202 with exportTask; the check's graded assertion — StartExport(s3Bucket=<owned bucket>, s3Key="reports/inventory.txt") refused with Code "BadRequestException" and Message "Invalid request body" while the same key ending ".csv" exports — is never reached.
  mgn__s3.start-import-reused-token-other-source-rejected: same 400 when calling StartImport; the graded assertion — a replayed clientToken naming a different s3Key refused with ConflictException, no stray import started, and the token replayed unchanged returning the ORIGINAL importID — is never reached.

The bucket names, wave/application names, client tokens and generated ids in these runs are per-run values; the requirement is the status, the error code and the message text, which are identical across all four.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the four mgn__s3 check ids in trace_ids.
2. Without calling InitializeService first (the replayed account is already onboarded), create an S3 bucket and put an inventory CSV whose header is "mgn:wave:name,mgn:app:name,mgn:app:description".
3. mgn StartImport(s3BucketSource={s3Bucket: "<that bucket>", s3Key: "inventory/servers.csv"}, tags={...}) — expect HTTP 202 with importTask carrying a generated importID and the echoed s3BucketSource; the emulator answers HTTP 400 UninitializedAccountException "Account not initialized".
4. mgn CreateWave(name="<wave>") — expect HTTP 201 with waveID/arn/name; the emulator answers the same 400.
5. mgn StartExport(s3Bucket="<that bucket>", s3Key="reports/inventory.csv") — expect HTTP 202 with exportTask; the emulator answers the same 400. Then StartExport with s3Key "reports/inventory.txt" must be refused Code "BadRequestException", Message "Invalid request body", and must write nothing.
6. mgn StartImport twice with the SAME clientToken but different s3Key values — the second must be refused ConflictException and start no import, while replaying the token with its original s3Key must return the first importID.
7. Confirm via ListImports/ListImportErrors/ListWaves/ListApplications that the imported wave and application exist with the application associated to the wave.
