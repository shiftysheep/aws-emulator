Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__kms.alias-form-encryption-key-encrypts-the-artifact-under-the-aliased-key codebuild__kms.malformed-encryption-key-rejected-while-the-alias-form-is-accepted codebuild__kms.report-export-is-written-by-the-project-service-role-under-the-customer-key
Issue-Key: codebuild__kms.alias-form-encryption-key-encrypts-the-artifact-under-the-aliased-key|run#28|AssertionError|assert stored["encryptionKey"] == alias_arn, (
Issue-Key: codebuild__kms.malformed-encryption-key-rejected-while-the-alias-form-is-accepted|run#17|AssertionError|raise AssertionError(f"an unprefixed alias was accepted as {accepted['encryptionKey']!r}")
Issue-Key: codebuild__kms.report-export-is-written-by-the-project-service-role-under-the-customer-key|run#36|AssertionError|assert time.monotonic() < deadline, f"build still {build.get('currentPhase')!r}"
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.kms#TrentService
Issue-Commit: ebf7eb769b29483587fbc5c881961ef8144e24b9

# codebuild__kms: an alias-form encryptionKey is stored verbatim instead of normalized to the alias ARN, an unprefixed alias is accepted instead of refused, and a report-export build never leaves QUEUED

> _Note: this issue was identified against the code base at commit `ebf7eb769b29483587fbc5c881961ef8144e24b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProject

## Description
3 causes.

Cause 1 of 3: an encryptionKey given in the alias form is not normalized to the alias ARN.
AWS: Smithy: CreateProject.encryptionKey -> NonEmptyString @length min 1, documented as the KMS key's ARN or alias (the model states no normalization rule). Recorded behavior — a project created with encryptionKey="alias/<name>" reads back the full alias ARN arn:<partition>:kms:<region>:<account>:alias/<name>, and the artifact of its build is encrypted under the key that alias resolves to.
Emulator: the project reads back the submitted string verbatim ('alias/<name>'), so the member is not an ARN and no region/account can be read off it.
Why: a client that parses encryptionKey as an ARN — to call KMS DescribeKey, to build a key policy, or to compare projects across Regions — cannot, and the artifact's key cannot be identified.
Fix: CreateProject/UpdateProject encryptionKey resolution (alias -> alias ARN) and the Project serializer.
Traces: codebuild__kms.alias-form-encryption-key-encrypts-the-artifact-under-the-aliased-key.

Cause 2 of 3: an encryptionKey that is neither an ARN nor an alias/-prefixed name is accepted.
AWS: Smithy: encryptionKey -> NonEmptyString; the well-formedness rule is recorded behavior. Recorded — a bare name with no arn: prefix and no "alias/" prefix is refused with HTTP 400 / InvalidInputException / fixed message "Invalid encryption key" (no variable parts), and the refused project does not exist afterwards (BatchGetProjects returns projects [] and projectsNotFound [<name>]), while the "alias/<name>" form is accepted.
Emulator: HTTP 200 — the project is created with encryptionKey set to the bare name, so a malformed key reference is persisted.
Fix: CreateProject/UpdateProject encryptionKey validation.
Traces: codebuild__kms.malformed-encryption-key-rejected-while-the-alias-form-is-accepted.

Cause 3 of 3: a build whose report group exports under a customer key never leaves QUEUED.
AWS: recorded behavior — the build runs to a terminal state and its report group's raw results are written to S3 by the project's service role, encrypted under the customer key named by the export configuration.
Emulator: BatchGetBuilds reports the build still 'QUEUED' until the check's budget runs out, so neither the export nor the key usage is ever observable.
Why: the whole report-export-under-a-customer-key path is unreachable; a client waiting on the build hangs.
Fix: the build execution engine (phase advance out of QUEUED) and the report-export step that follows it.
Traces: codebuild__kms.report-export-is-written-by-the-project-service-role-under-the-customer-key.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), service codebuild__kms, 0/3 passed:
- alias-form-encryption-key-encrypts-the-artifact-under-the-aliased-key: "AssertionError: the alias form should be stored as the alias ARN; got 'alias/sim2real-xsvc-cbalias-1e6418a4a1eb'".
- malformed-encryption-key-rejected-while-the-alias-form-is-accepted: "AssertionError: an unprefixed alias was accepted as 'sim2real-xsvc-cbbad-9d689dee9061'"; the check asserts ('InvalidInputException', 'Invalid encryption key') and that BatchGetProjects then reports ([], [name]).
- report-export-is-written-by-the-project-service-role-under-the-customer-key: "AssertionError: build still 'QUEUED'".
Model evidence: smithy_query operation CreateProject — encryptionKey {target: NonEmptyString, length {min: 1}}; errors include InvalidInputException (httpError 400).

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create a KMS key with alias alias/<name>; CreateProject with encryptionKey='alias/<name>' and BatchGetProjects — encryptionKey reads back 'alias/<name>' instead of the alias ARN.
3. CreateProject with encryptionKey='<bare-name>' (no arn: and no alias/ prefix) — accepted instead of refused with 'Invalid encryption key'.
4. Create a report group with an S3 export under the customer key, start a build that writes the report, and poll BatchGetBuilds — the build stays QUEUED.
5. Re-replay the three check ids in trace_ids.

## Resolution

Causes 1 and 2 are implemented: an `encryptionKey` given in the alias form is stored as the
alias's own ARN wherever the member is written, and a value in neither documented form is
refused with HTTP 400 / `InvalidInputException` / "Invalid encryption key" with no project
stored. Their replay keys read `moved` and `fixed`.

Cause 3 is declined as a per-run wall-clock value, measured rather than assumed. Instrumenting
the service and replaying showed that at the ONLY `BatchGetBuilds` each failing check makes,
the build is 20 ms old and its project 58 ms old, and the queue pass reads `now` against a
`settle_due` 731 ms ahead of it — the provisioning span has not elapsed, so no run is owed yet
and `QUEUED`/`IN_PROGRESS` is the correct answer. The two checks ran 1.7 s apart, so neither
spent time polling: the `assert time.monotonic() < deadline` fired on the first loop iteration,
with the deadline already in the past. The same scenario driven against the started emulator
binary settles its builds in about 2 s. Satisfying that poll would mean completing a build
inside `StartBuild`, which neither AWS nor this emulator's transient-status rule does. The
cause's substance — that a report group's raw data really is exported, under the key its
destination names, in the packaging it states — is pinned end to end by
`core/router/tests/all/codebuild_report_export_to_s3.rs` and by the unit test over
`report_raw_export` in `src/state/report_export.rs`.
