Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3files.put-synchronization-configuration-multiple-expiration-rules-rejected
Issue-Shape-Id: com.amazonaws.s3files#S3Files
Issue-Key: s3files|GetSynchronizationConfiguration|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.s3files#S3Files
Issue-Trace-Services: com.amazonaws.s3files#S3Files
Issue-Commit: 6683786221b41fe9cb4e6845890c898ee01b31d6

# s3files: GetSynchronizationConfiguration refuses with 404 on a file system that never had a configuration put, instead of serving the file system's default synchronization configuration

> _Note: this issue was identified against the code base at commit `6683786221b41fe9cb4e6845890c898ee01b31d6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSynchronizationConfiguration

## Description
ONE net-new root cause in the s3files emulator, grounded in the one failing behavioral check of this service that the suite did not mark as already filed or owned.

Scope note: the open issue 20261022T204614Z-s3files-six-control-plane-fidelity-defects-missing-nested.md lists this same check id under its Issue-Trace-Ids, but its replay key for it is the message assertion `assert message == expected_message` (its Cause 6, the '2 items' collection rendering). That assertion now PASSES — the check runs past it and errors later, on a different call — and the suite did not mark this failure as OWNED by that issue. The cause below is a different defect in a different operation (GetSynchronizationConfiguration's absent-configuration branch, not the constraint-message formatter), so closing that issue does not close this one. The other open s3files issues (20261229T125150Z-s3files-3-net-new-causes-createaccesspoint-clienttoken-reuse.md, 20261229T172241Z-s3files-wrong-refusal-class-clienttoken-and-existence-precedence.md) concern clientToken reuse, pagination-token wording and refusal precedence, and likewise do not cover it. The fixed issue 20261229T172241Z-s3files-validation-errors-omit-required-errorcode-and-misrender.md covers only pre-handler ValidationException shaping/wording, so this is NOT a reopen of it.

--- Cause 1 of 1: a file system with no stored synchronization configuration answers GetSynchronizationConfiguration with 404 ResourceNotFoundException instead of its default configuration ---

AWS: recorded behavior only — the Smithy model does not state whether the configuration sub-resource can be absent. What it does state (services/service-com-amazonaws-s3files-s3files/smithy-model/com-amazonaws-s3files-s3files.json): GetSynchronizationConfiguration is GET /file-systems/{fileSystemId}/synchronization-configuration, success 200, @readonly; GetSynchronizationConfigurationResponse carries importDataRules (ImportDataRuleList, @required, @length 1..10), expirationDataRules (ExpirationDataRuleList, @required, @length 1..1) and latestVersionNumber (Integer); its modeled errors are ResourceNotFoundException (404), ValidationException (400), ThrottlingException (429), InternalServerException (500). The recording shows that a file system that has reached status 'available' and has NEVER had PutSynchronizationConfiguration called against it still answers GetSynchronizationConfiguration with 200 and a configuration body — the check's own documented expectation is "A file system that has never had a configuration put still answers GetSynchronizationConfiguration with its default", and the check reads that response immediately after a REJECTED put to confirm nothing was persisted. Because both rule lists are @required with @length min 1, that default body is non-empty. Hypothesis: on AWS the synchronization configuration is not a separately created sub-resource — CreateFileSystem establishes it with the service's default rules, so it exists for the whole life of the file system and ResourceNotFoundException on this operation only ever means the FILE SYSTEM does not exist (the fixed sentence the service already uses for that condition), never "no configuration yet".

Emulator: GetSynchronizationConfiguration on an available file system with no stored configuration is refused with HTTP 404, error code ResourceNotFoundException and the message "Synchronization configuration does not exist." This is deliberate, not an oversight: services/service-com-amazonaws-s3files-s3files/src/ops/get_synchronization_configuration.rs lines 180-189 comment that "the configuration sub-resource does not exist until a put creates it, which is the modelled 404 rather than an empty success" and return `ResourceNotFoundException(not_found(SYNCHRONIZATION_CONFIGURATION_NOT_FOUND_MESSAGE))` when `stored.synchronization` is None (the module doc at line 8 states the same rule). Correspondingly, the file system's state is created with no synchronization configuration, so the only way to make this read succeed is to put one first. In this check the file system had just REFUSED a two-rule put (correctly, 400 ValidationException with AWS's constraint message), so nothing had ever been persisted, and the following read raised ResourceNotFoundException and aborted the check before its positive control could run.

Why: a client that relies on AWS's behavior cannot read a brand-new file system's effective sync rules at all, and — worse — cannot distinguish "this file system does not exist" from "this file system has no configuration yet", since both answer 404 ResourceNotFoundException and differ only in a message AWS never emits for the second condition. The extremely common read-modify-write flow (GET the configuration, take latestVersionNumber for optimistic concurrency, PUT the updated rules) is impossible on a file system until some other writer has seeded it, and any code that treats a 404 here as "file system gone" will tear down a healthy file system. It also hides the effect-absence check this suite performs: after a refused put, the caller cannot verify that nothing was persisted.

Fix: this belongs in the operation's handler and the service's file-system state — `handle` in services/service-com-amazonaws-s3files-s3files/src/ops/get_synchronization_configuration.rs must not translate an absent stored configuration into ResourceNotFoundException; the file system's synchronization configuration must be present from creation (seeded with the service's default import and expiration rules and an initial version number by the CreateFileSystem path in crate::state), so that ResourceNotFoundException on this operation is reserved for an unknown fileSystemId. The absent-configuration branch and SYNCHRONIZATION_CONFIGURATION_NOT_FOUND_MESSAGE then become unreachable.

Traces: s3files.put-synchronization-configuration-multiple-expiration-rules-rejected

## Evidence
Suite simparity-behavioral-aws-v1, this checkout: 31/40 passed; s3files 26/31 (84%), 5 failed. Four of the five s3files failures are marked OWNED by open issues and are excluded; this is the only net-new one.

s3files.put-synchronization-configuration-multiple-expiration-rules-rejected [error]
  The check creates a versioned bucket, an s3files role and a file system polled to status 'available'. Its rejection assertions PASS: put_synchronization_configuration with two expirationDataRules is refused with code ValidationException and exactly the expected message "1 validation error detected: Value '[ExpirationDataRule(daysAfterLastAccess=30), ExpirationDataRule(daysAfterLastAccess=60)]' at 'expirationDataRules' failed to satisfy constraint: Member must have length less than or equal to 1".
  It then fails on the next call, the effect-absence read:
    botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the GetSynchronizationConfiguration operation: Synchronization configuration does not exist.
  raised from `before = s3files.get_synchronization_configuration(fileSystemId=fs_id)`.
  Expected: HTTP 200 with the file system's default configuration (importDataRules and expirationDataRules are both @required @length min 1, so the body is non-empty; the check only requires that expirationDataRules is not the rejected [{'daysAfterLastAccess': 30}, {'daysAfterLastAccess': 60}]).
  Actual: HTTP 404, errorCode ResourceNotFoundException, message "Synchronization configuration does not exist." — fixed text authored by the emulator; nothing in it comes from the request or state, and AWS has no such condition for this operation.
  Because the call raised, the check never reached its positive control (a single-rule put followed by a read asserting expirationDataRules == [{'daysAfterLastAccess': 30}]), so the write path itself is untested by this run.

Code: services/service-com-amazonaws-s3files-s3files/src/ops/get_synchronization_configuration.rs lines 180-189 — `let configuration = stored.synchronization.as_ref().ok_or_else(|| ... ResourceNotFoundException(crate::state::not_found(crate::state::SYNCHRONIZATION_CONFIGURATION_NOT_FOUND_MESSAGE)))?;` with the comment "a file system carrying no configuration has nothing to report: the configuration sub-resource does not exist until a put creates it, which is the modelled 404 rather than an empty success". Line 174-178 is the correct, separate not-found branch for an unknown fileSystemId (FILE_SYSTEM_NOT_FOUND_MESSAGE).

Model consulted: smithy_query query=operation operation=GetSynchronizationConfiguration,PutSynchronizationConfiguration on services/service-com-amazonaws-s3files-s3files/smithy-model/com-amazonaws-s3files-s3files.json.

## Steps to Reproduce
Boot the emulator from this checkout and drive the s3files endpoint:

1. s3.create_bucket(<unique name>) in the configured region, put_bucket_versioning(Status='Enabled').
2. iam.create_role(<unique name>) trusting elasticfilesystem.amazonaws.com, with an inline policy granting s3 access to that bucket.
3. s3files.create_file_system(bucket='arn:aws:s3:::<bucket>', roleArn=<role arn>) and poll get_file_system(fileSystemId=...) until status == 'available'.
4. WITHOUT ever calling put_synchronization_configuration, call s3files.get_synchronization_configuration(fileSystemId=<fs id>) -> observe HTTP 404 ResourceNotFoundException with message "Synchronization configuration does not exist."; expect HTTP 200 with the file system's default importDataRules and expirationDataRules (both non-empty) and a latestVersionNumber usable in the next put.
5. Confirm the error class is indistinguishable from an unknown file system: s3files.get_synchronization_configuration(fileSystemId='fs-00000000000000000') also answers 404 ResourceNotFoundException, differing only in message.

Equivalent one-shot repro: replay the check s3files.put-synchronization-configuration-multiple-expiration-rules-rejected — its two-rule put is refused correctly, then its effect-absence read of GetSynchronizationConfiguration raises.
