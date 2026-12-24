Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.test-connection-unknown-name-rejected glue.data-quality-ruleset-evaluation-run-lookup-rejections
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.test-connection-unknown-name-rejected|run#12|AssertionError|assert message == "This operation is only supported for the Unified Connections", (
Issue-Key: glue.data-quality-ruleset-evaluation-run-lookup-rejections|_refusal#21|AssertionError|raise AssertionError(f"expected a ClientError, but the call succeeded and returned {result!r}")
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: afc168c906700287bfcb3de73f24da93b98e3a24

# glue: 2 causes — TestConnection's stored-connection refusal now carries the inline form's sentence, and BatchGetDataQualityRulesetEvaluationRun never refuses a malformed RunId

> _Note: this issue was identified against the code base at commit `afc168c906700287bfcb3de73f24da93b98e3a24`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestConnection

## Description
Two net-new root causes in the Glue emulator, both refusal-shape faults on surfaces whose earlier defects have since been corrected. They live in different handlers and must EACH be closed before this issue is submitted.

Cause 1 of 2 — TestConnection(ConnectionName=<an existing non-unified connection>) is refused with the WRONG MESSAGE: it now renders the sentence AWS reserves for the inline TestConnectionInput form.
AWS: Smithy (com.amazonaws.glue#TestConnection) models input {ConnectionName (NameString, @length 1..255), CatalogId, TestConnectionInput} and declares the client errors AccessDeniedException, ConflictException, EntityNotFoundException, FederationSourceException, GlueEncryptionException, InvalidInputException, OperationTimeoutException, ResourceNumberLimitExceededException (all httpError 400) plus InternalServiceException (500); ValidationException is not in the operation's own error list, so the restriction and its wording are recorded behavior only. The recording words the unified-only restriction with TWO DIFFERENT sentences, one per request form, each entirely fixed text with NO variable part taken from the request or from state (no connection name, no connection type, no trailing period):
  - stored form, TestConnection(ConnectionName=<existing non-unified connection>) -> HTTP 400, Error.Code=ValidationException, Error.Message="This operation is only supported for the Unified Connections" (subject: the generic "This operation").
  - inline form, TestConnection(TestConnectionInput={ConnectionType:'JDBC', ...}) -> HTTP 400, Error.Code=ValidationException, Error.Message="TestConnection is only supported for the Unified Connections" (subject: the OPERATION'S NAME).
The preceding lookup step is already right and passes: TestConnection on a name nobody created is refused EntityNotFoundException with the template `Connection with name <ConnectionName> in account <accountId> is not found` (fixed text with the requested name and the caller's account id substituted).
Emulator: the stored-connection branch answers HTTP 400 / ValidationException (code correct) with `TestConnection is only supported for the Unified Connections` — the inline form's fixed text. The two branches are again served by one string, only now flipped: previously both rendered the stored sentence, now both render the operation-named one. This is the regression the resolved issue 20261121T082039Z-glue-testconnection-words-the-inline-testconnectioninput-unified-only.md explicitly warned about ("the one shared message constant must become two ... so neither branch's recorded wording is lost when the other is corrected"); its fix corrected the inline branch by changing the shared constant instead of splitting it. The open issue 20261222T175235Z-glue-4-causes-testconnection-refuses-non-unified-connections.md carries this check's id but pins the CODE assertion (ValidationException), which now passes, so it does not cover this wording.
Why: the message is the only signal distinguishing the two refusal forms, and clients keying on it — CLI/SDK users, log scrapers, golden-output tests, automation that tells "the stored connection predates Unified Connections" from "this inline input names an untestable type" — read text AWS never emits for a stored connection, and the two forms become indistinguishable by message when in AWS they are not.
Fix: the TestConnection handler's unified-only refusal messages — two distinct constants, the generic "This operation ..." sentence for the stored-ConnectionName branch and the operation-named "TestConnection ..." sentence for the inline TestConnectionInput branch, so correcting one never overwrites the other.
Traces: glue.test-connection-unknown-name-rejected (the companion check glue.test-connection-rejects-incomplete-jdbc-properties must stay passing; both branches have to hold at once).

Cause 2 of 2 — BatchGetDataQualityRulesetEvaluationRun accepts a malformed RunId and answers 200, instead of refusing it.
AWS: Smithy models BatchGetDataQualityRulesetEvaluationRun with RunIds (@required, DataQualityRulesetEvaluationRunIdList, @length 1..100) and binds InvalidInputException (400), OperationTimeoutException (400) and InternalServiceException (500). Recorded behavior splits three ways: a well-shaped but never-issued RunId (`dqrun-<hex>`) is reported in RunsNotFound with HTTP 200; a RunId outside the issued shape (one that does not begin with the `dqrun-` prefix) is a FORMAT rejection — HTTP 400 `InvalidInputException` carrying NO message at all (Error.Message is the empty string); and the single-run operations Get/CancelDataQualityRulesetEvaluationRun refuse the same malformed value with InvalidInputException and the fixed text `Invalid RunId: must start with 'dqrun-'`. Those two single-run paths now behave correctly in the emulator (their assertions pass), so only the batch path is left.
Emulator: BatchGetDataQualityRulesetEvaluationRun(RunIds=['sim2real-<hex>']) returns HTTP 200 with {"Runs": [], "RunsNotFound": ["<the malformed id>"]} — the shape check that the Get and Cancel handlers now perform is missing from the batch handler, so every unrecognisable id is reported as merely absent. (The hex suffix and account id in any single replay are that run's values filling the templates, not part of them.)
Why: a caller validating a batch of user-supplied run ids relies on the batch call to separate "you typed something that can never be a run id" (permanent, 400, fix the input) from "that run has aged out or is not in this account" (RunsNotFound, benign); getting RunsNotFound for a malformed id makes bad input look like an expired run, so validators pass garbage through and eventually-consistent poll loops retry an id that can never resolve.
Fix: a RunId shape check at the front of the BatchGetDataQualityRulesetEvaluationRun handler's input validation, refusing InvalidInputException (with an empty message) before any id is partitioned into Runs/RunsNotFound.
Traces: glue.data-quality-ruleset-evaluation-run-lookup-rejections. Related but not covering: open issue 20261222T175235Z-glue-4-causes-testconnection-refuses-non-unified-connections.md carries this check id, but its replay key is the Get-path assertion that now passes; the batch refusal is a separate handler and stays broken when that issue is closed.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 797/1018 passed. Both failing checks are listed under service heading 'glue' with NO 'OWNED by' owner and NO 'ALREADY FILED' marker.

Cause 1 — [mismatch] glue.test-connection-unknown-name-rejected, check_glue_test_connection_unknown_name_rejected.py line 63:
  Setup: glue.create_connection(ConnectionInput={Name: n, ConnectionType: 'JDBC', ConnectionProperties: {JDBC_CONNECTION_URL, USERNAME, PASSWORD}}).
  Step that passes: glue.test_connection(ConnectionName=<a name nobody created>) -> EntityNotFoundException, 'Connection with name <missing> in account <accountId> is not found'.
  Request: glue.test_connection(ConnectionName=n).
  Expected (AWS): HTTP 400, Error.Code='ValidationException', Error.Message='This operation is only supported for the Unified Connections' (whole string fixed text).
  Actual (emulator): HTTP 400, Error.Code='ValidationException', Error.Message='TestConnection is only supported for the Unified Connections'.
  Replay line: `assert message == "This operation is only supported for the Unified Connections"` -> AssertionError: unexpected ValidationException message: 'TestConnection is only supported for the Unified Connections'.

Cause 2 — [mismatch] glue.data-quality-ruleset-evaluation-run-lookup-rejections, check_glue_data_quality_ruleset_evaluation_run_lookup_rejections.py line 71 (_refusal at line 98):
  Steps that pass: get_data_quality_ruleset_evaluation_run(RunId='sim2real-<hex>') and cancel_data_quality_ruleset_evaluation_run(RunId=<same>) both -> ('InvalidInputException', "Invalid RunId: must start with 'dqrun-'"); and batch_get_data_quality_ruleset_evaluation_run(RunIds=[<a real run>, 'dqrun-<hex>']) correctly partitions into Runs/RunsNotFound.
  Request: glue.batch_get_data_quality_ruleset_evaluation_run(RunIds=['sim2real-<hex>']).
  Expected (AWS): HTTP 400, Error.Code='InvalidInputException', Error.Message='' (no message).
  Actual (emulator): HTTP 200, body {'Runs': [], 'RunsNotFound': ['sim2real-8865c558d9ac44a8ba61478be789e4ec']} — the id shown is this run's value filling the template.
  Replay line: AssertionError: expected a ClientError, but the call succeeded and returned {'Runs': [], 'RunsNotFound': ['sim2real-...']}.

Model evidence (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json): TestConnection errors = [AccessDeniedException, ConflictException, EntityNotFoundException, FederationSourceException, GlueEncryptionException, InternalServiceException, InvalidInputException, OperationTimeoutException, ResourceNumberLimitExceededException] — no ValidationException, so that refusal class and its wording are pinned only by the recordings. BatchGetDataQualityRulesetEvaluationRun input RunIds @required @length 1..100; errors = [InternalServiceException(500), InvalidInputException(400), OperationTimeoutException(400)].

## Steps to Reproduce
Boot the emulator built from this checkout and replay the two checks in trace_ids.

Cause 1: glue.create_connection(ConnectionInput={'Name': n, 'ConnectionType': 'JDBC', 'ConnectionProperties': {'JDBC_CONNECTION_URL': 'jdbc:mysql://example.com:3306/db', 'USERNAME': 'admin', 'PASSWORD': 'super-secret-password'}}), then glue.test_connection(ConnectionName=n) and read Error.Code/Error.Message. Expected 400 ValidationException 'This operation is only supported for the Unified Connections'; observed the same code with 'TestConnection is only supported for the Unified Connections'. As a regression guard, also call glue.test_connection(TestConnectionInput={'ConnectionType': 'JDBC', 'ConnectionProperties': {'JDBC_CONNECTION_URL': 'jdbc:mysql://198.51.100.10:3306/exampledb', 'USERNAME': 'u', 'PASSWORD': 'p'}}) — that inline form must keep 'TestConnection is only supported for the Unified Connections'. The two forms must end up with different sentences.

Cause 2: create a Glue role, bucket, database, table and data-quality ruleset, start_data_quality_ruleset_evaluation_run(...), then call glue.batch_get_data_quality_ruleset_evaluation_run(RunIds=['sim2real-' + uuid4().hex]). Expected 400 InvalidInputException with an empty message; observed 200 with that id in RunsNotFound. Confirm the three-way split still holds afterwards: RunIds=['dqrun-' + uuid4().hex] must still answer 200 with the id in RunsNotFound, and get/cancel_data_quality_ruleset_evaluation_run on the malformed id must still answer InvalidInputException "Invalid RunId: must start with 'dqrun-'".
