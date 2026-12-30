Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cleanrooms.aggregation-threshold-added-to-job-table-blocks-next-job-rejected cleanrooms.start-protected-job-on-table-with-disallowed-output-columns-rejected cleanrooms.job-only-custom-rule-with-comparison-controls-rejected cleanrooms.configured-table-association-role-arn-over-512-chars-rejected
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms.aggregation-threshold-added-to-job-table-blocks-next-job-rejected|_denied#60|AssertionError|raise AssertionError(f"expected a refusal, but the request was accepted: {reply!r}")
Issue-Key: cleanrooms.start-protected-job-on-table-with-disallowed-output-columns-rejected|_refusal#55|AssertionError|raise AssertionError(f"the call was expected to be refused but was accepted: {answer!r}")
Issue-Key: cleanrooms.job-only-custom-rule-with-comparison-controls-rejected|_error_of#25|AssertionError|raise AssertionError(f"the request was accepted, expected a refusal: {out!r}")
Issue-Key: cleanrooms.configured-table-association-role-arn-over-512-chars-rejected|run#30|AssertionError|assert (code, message) == (
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Commit: f21a9be4d2bb447d2e3d32d0d8d54d14e106ad85

# cleanrooms: StartProtectedJob ignores SQL-only analysis-rule controls, CUSTOM rules accept comparisonControls on job-only allowedAnalyses, and the roleArn length refusal is worded wrong (4 causes)

> _Note: this issue was identified against the code base at commit `f21a9be4d2bb447d2e3d32d0d8d54d14e106ad85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartProtectedJob

## Description
Four distinct defects in the Clean Rooms emulator, all surfaced by the behavioral suite. Causes 1-2 are privacy-control bypasses on StartProtectedJob, cause 3 is a missing cross-member rule on the CUSTOM analysis-rule policy, cause 4 is a ValidationException message-wording divergence. All four must be closed before submitting.

=== Cause 1 of 4: StartProtectedJob accepts a PySpark job over a referenced table whose CUSTOM rule carries aggregationThresholds ===
AWS: Smithy model, AnalysisRuleCustom$aggregationThresholds: "The aggregation thresholds that each query output group must satisfy... You can't use aggregation thresholds with differential privacy, or when allowedAnalyses allows only jobs." aggregationThresholds is a SQL/query-side control; a PYSPARK protected job cannot honour it. StartProtectedJob (POST /memberships/{membershipIdentifier}/protectedJobs) models ValidationException (httpError 400). Per the recording, AWS refuses the job start with HTTP 400 / error code ValidationException and the message "The job can't be processed because the PySpark analysis templates don't support aggregationThresholds settings. Remove aggregationThresholds from the referenced tables and try again." Fixed text of that template: "The job can't be processed because the PySpark analysis templates don't support " + <control> + " settings. Remove " + <control> + " from the referenced tables and try again."; the only variable part is the control name (here the literal member name aggregationThresholds, taken from the offending analysis-rule member), and nothing else in the message varies.
Emulator: the call is accepted with HTTP 200 and returns a protectedJob in status SUBMITTED (the replay shows an id/membershipId/jobParameters body). No validation of the referenced tables' analysis-rule policy happens at job start, and the wrongly-accepted job then shows up in ListProtectedJobs, which the check also asserts must hold only the job started before the threshold was added.
Why: a collaboration member who adds an aggregation threshold to a configured table believes every subsequent job is bound by it. Against the emulator the job runs unbounded, so a client testing that a threshold blocks PySpark analyses sees it silently succeed and ships code that leaks below-threshold groups; the client also never exercises its ValidationException handling path.
Fix: StartProtectedJob's validation in the operation handler — before persisting the job, resolve each referenced configured table of the analysis template's schema, read its stored analysis rule, and refuse with ValidationException when the CUSTOM policy carries aggregationThresholds for a PYSPARK job; the refused job must not be recorded in state (ListProtectedJobs must stay unchanged).
Traces: cleanrooms.aggregation-threshold-added-to-job-table-blocks-next-job-rejected

=== Cause 2 of 4: StartProtectedJob accepts a PySpark job over a referenced table whose CUSTOM rule carries disallowedOutputColumns ===
AWS: Smithy model, AnalysisRuleCustom$disallowedOutputColumns: "A list of columns that aren't allowed to be shown in the query output." — a query-output control that a PYSPARK protected job cannot enforce. Recorded behavior: StartProtectedJob is refused with HTTP 400 / ValidationException and the message "The job can't be processed because referenced tables don't allow disallowedOutputColumns settings. Remove disallowedOutputColumns from the tables and try again." Fixed text: "The job can't be processed because referenced tables don't allow " + <control> + " settings. Remove " + <control> + " from the tables and try again."; the variable part is the control member name (disallowedOutputColumns here), taken from the offending analysis rule. Note this is a DIFFERENT sentence from cause 1's — do not collapse the two messages into one template.
Emulator: accepted with HTTP 200, returning a protectedJob in SUBMITTED, and the job is recorded in ListProtectedJobs (the check asserts a refused job leaves ListProtectedJobs empty). After the rule is relaxed to a plain ANY_QUERY/ANY_JOB custom policy, the same call is expected to succeed, so the defect is specifically the missing refusal while the control is present.
Why: a table owner who hides a column from query output gets no protection for jobs on the emulator; a client cannot distinguish "control enforced" from "control ignored", and its 400-handling branch is never reached.
Fix: same validation point as cause 1 in StartProtectedJob's handler — reject a job whose referenced tables' CUSTOM analysis rule carries disallowedOutputColumns, with the message above, and persist nothing.
Traces: cleanrooms.start-protected-job-on-table-with-disallowed-output-columns-rejected

=== Cause 3 of 4: Create/UpdateConfiguredTableAnalysisRule accept comparisonControls on a job-only (ANY_JOB) custom rule ===
AWS: Smithy model, AnalysisRuleCustom$comparisonControls: "The controls that restrict how a query can compare the columns in the configured table. You can't use comparison controls with differential privacy, or when allowedAnalyses allows only jobs." Both CreateConfiguredTableAnalysisRule (POST /configuredTables/{configuredTableIdentifier}/analysisRule) and UpdateConfiguredTableAnalysisRule (PATCH .../analysisRule/{analysisRuleType}) model ValidationException (httpError 400). Recorded behavior: both calls are refused with HTTP 400 / ValidationException and the message "Comparison controls cannot be configured when only the job wildcard is used in allowedAnalyses." — that sentence is entirely fixed text, with no values from the request. The refused create must leave no rule at all (a following GetConfiguredTableAnalysisRule answers ResourceNotFoundException with "No such analysis rule with configuredTableId: <configuredTableId> and type <analysisRuleType>", where the id and type come from the request), and the refused update must leave the previously stored job-only rule untouched (no comparisonControls on it).
Emulator: the create is accepted with HTTP 200 and returns the rule with policy.v1.custom carrying allowedAnalyses ['ANY_JOB'] together with comparisonControls {allowedLiteralComparisonColumns, allowedColumnComparisonColumns}; so the invalid combination is persisted and read back.
Why: a client that relies on the service to reject an impossible policy stores a rule that real AWS would never hold, then diverges at the next step (the rule exists where AWS has none, and carries controls AWS stripped/refused); the same request against real AWS fails, so a configuration flow validated on the emulator breaks in production.
Fix: validation in the CUSTOM analysis-rule policy check shared by CreateConfiguredTableAnalysisRule and UpdateConfiguredTableAnalysisRule handlers (services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/src/ops/create_configured_table_analysis_rule.rs and .../update_configured_table_analysis_rule.rs, alongside the existing policy-type and allowedColumns checks) — refuse when comparisonControls is present and allowedAnalyses contains only the job wildcard, and commit nothing on refusal.
Traces: cleanrooms.job-only-custom-rule-with-comparison-controls-rejected

=== Cause 4 of 4: CreateConfiguredTableAssociation's over-length roleArn refusal uses the wrong ValidationException message ===
AWS: Smithy model, CreateConfiguredTableAssociation$roleArn is required with @length min 32 / max 512 and pattern ^arn:aws:iam::[\w]+:role/[\w+=./@-]+$; the operation models ValidationException (httpError 400). Recorded behavior: a 513-character roleArn is refused with HTTP 400 / ValidationException and the message "The following request parameter is invalid: Value '<roleArn>' at 'roleArn' failed to satisfy constraint: Member must have length less than or equal to 512." Fixed text: the "The following request parameter is invalid: Value '" prefix, "' at '" , "' failed to satisfy constraint: Member must have length less than or equal to ", and the trailing period. Variable parts: the rejected value (echoed from the request), the member name ('roleArn'), and the limit (512, from the member's @length max). The recorded ARN string itself is one run's filler and is not part of the requirement.
Emulator: the code is right (ValidationException) but the message is the generic framework form "1 validation error detected: Value '<roleArn>' at 'roleArn' failed to satisfy constraint: Member must have length less than or equal to 512" — i.e. it substitutes the prefix "1 validation error detected: " for "The following request parameter is invalid: " and omits the terminating period. (The "... [513 bytes]" in the replay output is the harness truncating the echoed value, not part of the emulator's message.)
Why: the message is a requirement, not decoration. A client that matches on the documented sentence (log assertions, error-surfacing UIs, retry/classification rules keyed on the message text) sees a different string than AWS produces for the same request, and a parity test of this parameter bound fails against the emulator while passing against AWS.
Fix: the constraint-violation message rendering for this service's request validation (the CreateConfiguredTableAssociation input validation path); Clean Rooms words length-constraint failures with the "The following request parameter is invalid: ..." prefix and a full stop, rather than the generic "N validation errors detected" form.
Traces: cleanrooms.configured-table-association-role-arn-over-512-chars-rejected

Not covered by any existing open issue: the open cleanrooms issues are 20261102T105318Z-cleanrooms-deleteconfiguredtable-stub.md (DeleteConfiguredTable stub), 20261229T013354Z-cleanrooms-batchgetschema-schema-status-details-omit-the-additional-analysis.md (BatchGetSchema), 20261207T003253Z-cleanrooms-cleanroomsml-cloudformation-the-emulator-s-ambient-aws-account-id-is.md (ambient account id) and 20261227T121157Z-cleanroomsml-cloudformation-s3-both-training-dataset-stacks-roll.md (CFN/S3) — none touches these operations.

## Evidence
Cause 1 — cleanrooms.aggregation-threshold-added-to-job-table-blocks-next-job-rejected [mismatch]:
  Expected: ('ValidationException', "The job can't be processed because the PySpark analysis templates don't support aggregationThresholds settings. Remove aggregationThresholds from the referenced tables and try again.")
  Actual: HTTP 200 — AssertionError: expected a refusal, but the request was accepted: {'id': '5f245739-...', 'membershipId': 'a59d3c5f-...', 'status': 'SUBMITTED', 'jobParameters': {'analysisTemplateArn': 'arn:aws:cleanrooms:us-west-2:<acct>:membership/<mid>/analysistemplate/<tid>', 'parameters': {}}, 'computeConfiguration': {'worker': {'type': 'CR.1X', 'number': 4}}, ...}
  (The rule was confirmed stored first: GetConfiguredTableAnalysisRule reports aggregationThresholds [{identityColumns:['shopper'], minimumIdentityCount:2, type:'COUNT_DISTINCT', allowedAggregateExpressionType:'COLUMNS_ONLY'}].)

Cause 2 — cleanrooms.start-protected-job-on-table-with-disallowed-output-columns-rejected [mismatch]:
  Expected: ('ValidationException', "The job can't be processed because referenced tables don't allow disallowedOutputColumns settings. Remove disallowedOutputColumns from the tables and try again.")
  Actual: HTTP 200 — AssertionError: the call was expected to be refused but was accepted: {'id': '02d5f65b-...', 'membershipId': '42eeb22c-...', 'status': 'SUBMITTED', ...}
  (The stored CUSTOM rule was verified to carry disallowedOutputColumns ['visitor'] before the job start.)

Cause 3 — cleanrooms.job-only-custom-rule-with-comparison-controls-rejected [mismatch]:
  Expected: ('ValidationException', 'Comparison controls cannot be configured when only the job wildcard is used in allowedAnalyses.')
  Actual: HTTP 200 — AssertionError: the request was accepted, expected a refusal: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'analysisRule': {'configuredTableId': '0a7b7b97-...', 'policy': {'v1': {'custom': {'allowedAnalyses': ['ANY_JOB'], 'allowedAnalysisProviders': ['<acct>'], 'comparisonControls': {'allowedLiteralComparisonColumns': ['tier'], 'allowedColumnComparisonColumns': ['account_ref']}}}}, 'type': 'CUSTOM', ...}}
  The check then asserts the same refusal for UpdateConfiguredTableAnalysisRule and that the refused update leaves no comparisonControls on the stored rule.

Cause 4 — cleanrooms.configured-table-association-role-arn-over-512-chars-rejected [mismatch]:
  Expected: ('ValidationException', "The following request parameter is invalid: Value '<513-char roleArn>' at 'roleArn' failed to satisfy constraint: Member must have length less than or equal to 512.")
  Actual:   ('ValidationException', "1 validation error detected: Value '<513-char roleArn>' at 'roleArn' failed to satisfy constraint: Member must have length less than or equal to 512")
  Divergence: message prefix ("1 validation error detected: " vs "The following request parameter is invalid: ") and the missing trailing period. Status 400 and error code already match.

## Steps to Reproduce
Cause 1:
1. Create an S3 bucket + Glue database/table ('baskets'), an IAM role Clean Rooms can assume, and a collaboration with creatorMemberAbilities CAN_QUERY/CAN_RUN_JOB/CAN_RECEIVE_RESULTS, analyticsEngine SPARK, plus a membership with a defaultJobResultConfiguration.
2. CreateAnalysisTemplate (format PYSPARK_2_0, schema.referencedTables ['baskets']).
3. CreateConfiguredTable (analysisMethod MULTIPLE, selectedAnalysisMethods [DIRECT_QUERY, DIRECT_JOB]) and CreateConfiguredTableAnalysisRule type CUSTOM with policy v1.custom {allowedAnalyses:['ANY_QUERY','ANY_JOB'], allowedAnalysisProviders:[<account>]}; associate it to the membership.
4. StartProtectedJob (type PYSPARK) once — it succeeds and settles.
5. UpdateConfiguredTableAnalysisRule adding aggregationThresholds [{identityColumns:['shopper'], minimumIdentityCount:2, type:'COUNT_DISTINCT', allowedAggregateExpressionType:'COLUMNS_ONLY'}].
6. StartProtectedJob again -> emulator returns 200 with a SUBMITTED job; expected HTTP 400 ValidationException "The job can't be processed because the PySpark analysis templates don't support aggregationThresholds settings. Remove aggregationThresholds from the referenced tables and try again." and ListProtectedJobs holding only the first job.

Cause 2:
1. Same setup, but create the CUSTOM rule up front as {allowedAnalyses:['ANY_QUERY','ANY_JOB'], allowedAnalysisProviders:[<account>], disallowedOutputColumns:['visitor']} and confirm it stored.
2. StartProtectedJob (type PYSPARK) over the associated table -> emulator returns 200 with a SUBMITTED job; expected HTTP 400 ValidationException "The job can't be processed because referenced tables don't allow disallowedOutputColumns settings. Remove disallowedOutputColumns from the tables and try again.", with ListProtectedJobs empty.
3. Relax the rule to {allowedAnalyses:['ANY_QUERY','ANY_JOB'], allowedAnalysisProviders:[<account>]} and StartProtectedJob again -> this one must be accepted.

Cause 3:
1. CreateConfiguredTable over a Glue table with allowedColumns ['account_ref','tier'], analysisMethod DIRECT_JOB.
2. CreateConfiguredTableAnalysisRule type CUSTOM with policy v1.custom {allowedAnalyses:['ANY_JOB'], allowedAnalysisProviders:[<account>], comparisonControls:{allowedLiteralComparisonColumns:['tier'], allowedColumnComparisonColumns:['account_ref']}} -> emulator returns 200 and stores it; expected HTTP 400 ValidationException "Comparison controls cannot be configured when only the job wildcard is used in allowedAnalyses." followed by GetConfiguredTableAnalysisRule answering ResourceNotFoundException "No such analysis rule with configuredTableId: <id> and type CUSTOM".
3. Create the same rule without comparisonControls (accepted), then UpdateConfiguredTableAnalysisRule adding comparisonControls -> must be refused identically and must leave the stored rule unchanged.

Cause 4:
1. Create a configured table, a collaboration and a membership.
2. CreateConfiguredTableAssociation with a syntactically valid roleArn of 513 characters (pad the role path).
3. Observe the ValidationException message: emulator says "1 validation error detected: Value '...' at 'roleArn' failed to satisfy constraint: Member must have length less than or equal to 512"; AWS says "The following request parameter is invalid: Value '...' at 'roleArn' failed to satisfy constraint: Member must have length less than or equal to 512."
4. A 512-character roleArn for a real role must still be accepted and read back by GetConfiguredTableAssociation.
