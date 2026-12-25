Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mgn__s3.exported-inventory-reimport-updates-application-in-place mgn__s3.import-inventory-creates-associated-wave-and-application mgn__s3.start-export-non-csv-key-rejected mgn__s3.start-import-reused-token-other-source-rejected
Issue-Key: mgn|CreateWave|UninitializedAccountException
Issue-Key: mgn__s3|StartImport|UninitializedAccountException
Issue-Key: mgn|StartExport|UninitializedAccountException
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService com.amazonaws.s3#AmazonS3
Issue-Commit: c5173d527472636fc7504a307ca78e10e7309c09

# mgn: every Application Migration Service operation is refused with UninitializedAccountException, so no wave, import or export can ever be created

> _Note: this issue was identified against the code base at commit `c5173d527472636fc7504a307ca78e10e7309c09`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartImport

## Description
Cause 1 of 1: the emulator's MGN store treats every account as uninitialized forever, and each operation evaluates that gate ahead of everything else, so the whole service is unreachable.

AWS: `UninitializedAccountException` (Smithy: modeled on CreateWave, StartImport and StartExport, errorKind client, httpError 400) is the answer only for an account on which Application Migration Service has not been initialized. In the recorded behaviour the account in use is initialized, so CreateWave answers 201 with a `waveID` matching ^wave-[0-9a-zA-Z]{17}$, StartImport answers 202 with an `importTask`, and StartExport answers 202 with an `exportTask`; none of them refuses. Recorded behaviour only for how the account comes to be initialized — the replayed checks never call InitializeService, and on AWS they still succeed.

Emulator: every one of those calls is refused with HTTP 400 `UninitializedAccountException` and the message "Account not initialized". services/service-com-amazonaws-mgn-applicationmigrationservice/src/ops/start_import.rs:202 returns `UninitializedAccountException` whenever `store.is_initialized(&account)` is false, and nothing in the request path ever sets that flag, so the gate can never be passed by an API caller using the operations these checks exercise.

Why: a client cannot create a wave, start an inventory import, or start an inventory export at all — the entire migration-planning surface answers 400 and no state is ever created, so every downstream assertion (import/export task shape, created wave and application records, S3 round-trip of the inventory sheet) is unreachable.

Fix: the service's state (crate::state's account-initialization flag) and the account gate each operation consults — an account that has never been explicitly initialized must be treated as initialized (or initialized on first use), matching the recorded account.

Traces: mgn__s3.exported-inventory-reimport-updates-application-in-place (CreateWave), mgn__s3.import-inventory-creates-associated-wave-and-application (StartImport), mgn__s3.start-import-reused-token-other-source-rejected (StartImport), mgn__s3.start-export-non-csv-key-rejected (StartExport).

## Evidence
Expected: CreateWave → 201 with a waveID; StartImport → 202 with importTask; StartExport → 202 with exportTask.
Actual (all four checks): botocore.errorfactory.UninitializedAccountException: An error occurred (UninitializedAccountException) when calling the CreateWave operation: Account not initialized / ... when calling the StartImport operation: Account not initialized / ... when calling the StartExport operation: Account not initialized.
Handler evidence: services/service-com-amazonaws-mgn-applicationmigrationservice/src/ops/start_import.rs lines 199-214 (the `if !store.is_initialized(&account)` gate) and lines 284-289 (the same gate re-taken under the write borrow).

## Steps to Reproduce
1. Against the emulator, call mgn CreateWave(name="anything") — it answers 400 UninitializedAccountException "Account not initialized".
2. Call mgn StartImport(s3BucketSource={s3Bucket,s3Key}) with an inventory CSV already uploaded — same refusal.
3. Call mgn StartExport(s3Bucket=<bucket>, s3Key="inventory.csv") — same refusal.
4. No InitializeService call is made by the recorded flows; on AWS all three succeed.
