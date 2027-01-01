Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mgn__s3.exported-inventory-reimport-updates-application-in-place mgn__s3.import-inventory-creates-associated-wave-and-application mgn__s3.start-export-non-csv-key-rejected mgn__s3.start-import-reused-token-other-source-rejected
Issue-Key: mgn|CreateWave|UninitializedAccountException
Issue-Key: mgn__s3|StartImport|UninitializedAccountException
Issue-Key: mgn|StartExport|UninitializedAccountException
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService com.amazonaws.s3#AmazonS3
Issue-Commit: e78c7102fc0a191aea945864bc61cd06fdb7cd85

# REOPENS: mgn account-initialization gate refuses the served account again — CreateWave, StartImport and StartExport all answer 400 UninitializedAccountException, so the whole S3 inventory import/export surface is unreachable

> _Note: this issue was identified against the code base at commit `e78c7102fc0a191aea945864bc61cd06fdb7cd85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartImport

## Description
REOPENS 20261226T024045Z-mgn-s3-the-account-initialization-gate-refuses-every.md: its fix left the call refused.

ONE net-new root cause, grounded in the four failing checks under '### mgn__s3', none of which the replay report marked ALREADY FILED or OWNED.

=== Cause 1 of 1: every MGN control-plane call made by an mgn__s3 check is refused 400 UninitializedAccountException on the account the emulator serves, so no wave, application, import or export can be created and none of the S3 inventory flow is ever exercised. Failing check ids: mgn__s3.exported-inventory-reimport-updates-application-in-place, mgn__s3.import-inventory-creates-associated-wave-and-application, mgn__s3.start-export-non-csv-key-rejected, mgn__s3.start-import-reused-token-other-source-rejected ===

AWS: Smithy (services/service-com-amazonaws-mgn-applicationmigrationservice) — CreateWave POST /CreateWave success 201 {name @required @length 1..256 @pattern ^[^\s\x00]( *[^\s\x00])*$, description, tags, accountID}, errors ConflictException(409), ServiceQuotaExceededException(402), UninitializedAccountException(client, httpError 400); StartImport POST /StartImport success 202 {clientToken @idempotencyToken, s3BucketSource @required, tags}, errors ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), UninitializedAccountException(400), ValidationException(400); StartExport POST /StartExport success 202 {s3Bucket @required @pattern ^[a-zA-Z0-9.\-_]{1,255}$, s3Key @required @pattern ^[^\x00]{1,1020}\.csv$, s3BucketOwner, tags}, errors ServiceQuotaExceededException(402), UninitializedAccountException(400), ValidationException(400); InitializeService POST /InitializeService success 204. The model does not state the condition that selects UninitializedAccountException, so the selection is documented/recorded behavior: AWS raises it only while the account has never been onboarded to Application Migration Service, and once InitializeService has succeeded (or on an account already onboarded) these operations are accepted and answer their modeled 2xx. All four checks are tagged 'requires:mgn-initialized', i.e. they are replayed against an initialized account, and none of them calls InitializeService itself; the recordings show the calls accepted (an export task reaching SUCCEEDED, an import creating a wave and application, and the negative arms reaching their own modelled refusals — BadRequestException 'Invalid request body' for a non-.csv s3Key, and the reused-clientToken conflict). The error code UninitializedAccountException and its 400 status are a requirement only for an un-onboarded account; the bucket names, object keys, wave/application ids and client tokens in the recordings are per-run values and are not part of any requirement.

Emulator: the first MGN call of each check is refused with HTTP 400, Code 'UninitializedAccountException', Message 'Account not initialized' — botocore raises 'An error occurred (UninitializedAccountException) when calling the CreateWave operation: Account not initialized', likewise for StartImport and StartExport. No MGN state is ever created, so every assertion downstream (import task status, wave/application association, exported CSV content, the non-.csv refusal, the reused-token conflict) is unreachable.

Why: a client that has onboarded the account (or that is handed an already-onboarded account, which is what every migration tool assumes) is told the account is not initialized. The MGN surface is then entirely unusable: CreateWave/CreateApplication, StartImport and StartExport all fail at the first call, and a caller that branches on UninitializedAccountException by calling InitializeService and retrying loops forever because the retry is refused with the same code. Every S3-side effect of the inventory import/export flow (the exported inventory CSV, the re-imported rows) is silently absent.

Fix: the MGN account-initialization gate — the initialized flag in the mgn service state that InitializeService sets and that the CreateWave / StartImport / StartExport handlers consult before doing any work. The gate has flapped repeatedly between 'always refuses' and 'never refuses' (see the fixed issues 20261222T163620Z-mgn-the-account-initialization-gate-is-unreachable-on.md, 20261225T235616Z-mgn-account-gate-refuses-every-create-createapplication-createwave.md, 20261226T024045Z-mgn-s3-the-account-initialization-gate-refuses-every.md and 20261227T021038Z-mgn-reopens-mgn-account-initialization-gate-still-never-refuses.md); it must be a single piece of state that defaults to the state the served account is in for the suite (initialized) and that only ever refuses an account that genuinely has no InitializeService on record, instead of being re-tuned per failing direction.

Traces: mgn__s3.exported-inventory-reimport-updates-application-in-place, mgn__s3.import-inventory-creates-associated-wave-and-application, mgn__s3.start-export-non-csv-key-rejected, mgn__s3.start-import-reused-token-other-source-rejected.

## Evidence
Suite report: Total 3569/4035 passed (88.5%); Mismatched 393 | Errored 73. Per-service line '  mgn__s3  ... 4 failed'; all four failures are listed under '### mgn__s3' and none is marked ALREADY FILED or OWNED.

#### [error] mgn__s3.exported-inventory-reimport-updates-application-in-place
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
  botocore.errorfactory.UninitializedAccountException: An error occurred (UninitializedAccountException) when calling the CreateWave operation: Account not initialized

#### [error] mgn__s3.import-inventory-creates-associated-wave-and-application
  botocore.errorfactory.UninitializedAccountException: An error occurred (UninitializedAccountException) when calling the StartImport operation: Account not initialized

#### [error] mgn__s3.start-export-non-csv-key-rejected
  botocore.errorfactory.UninitializedAccountException: An error occurred (UninitializedAccountException) when calling the StartExport operation: Account not initialized

#### [error] mgn__s3.start-import-reused-token-other-source-rejected
  botocore.errorfactory.UninitializedAccountException: An error occurred (UninitializedAccountException) when calling the StartImport operation: Account not initialized

Expected (AWS), on the initialized account these checks declare with the tag 'requires:mgn-initialized':
  - mgn.start_export(s3Bucket=<bucket>, s3Key='reports/inventory.csv') is accepted with HTTP 202 and returns an exportTask that reaches status SUCCEEDED, and the same call with s3Key='reports/inventory.txt' is refused with Code 'BadRequestException' and Message 'Invalid request body' (fixed text; the key is a per-run value).
  - mgn.create_wave(name=<name>) is accepted with HTTP 201 and returns a waveID matching ^wave-[0-9a-zA-Z]{17}$.
  - mgn.start_import(s3BucketSource={...}) is accepted with HTTP 202 and returns an importTask.
Actual (emulator): each of these first calls is refused HTTP 400 Code 'UninitializedAccountException' Message 'Account not initialized'.

The S3 side of each check succeeded before the MGN call (bucket created and tagged), so the refusal is MGN's own gate and not an S3 failure.

## Steps to Reproduce
Boot the emulator and point botocore mgn and s3 clients at it, on the account the suite serves.
1. mgn.initialize_service() — observe HTTP 204 (the emulator accepts it).
2. s3.create_bucket(Bucket=<bucket>) (with CreateBucketConfiguration={'LocationConstraint': <region>} outside us-east-1).
3. mgn.start_export(s3Bucket=<bucket>, s3Key='reports/inventory.csv') — expect HTTP 202 with an exportTask; observe 400 UninitializedAccountException 'Account not initialized'.
4. mgn.create_wave(name='sim2real-wave') — expect HTTP 201 with a waveID; observe the same 400 UninitializedAccountException.
5. mgn.start_import(s3BucketSource={'s3Bucket': <bucket>, 's3Key': 'inventory.csv'}) — expect HTTP 202 with an importTask; observe the same 400.
6. Re-replay mgn__s3.exported-inventory-reimport-updates-application-in-place, mgn__s3.import-inventory-creates-associated-wave-and-application, mgn__s3.start-export-non-csv-key-rejected and mgn__s3.start-import-reused-token-other-source-rejected.
