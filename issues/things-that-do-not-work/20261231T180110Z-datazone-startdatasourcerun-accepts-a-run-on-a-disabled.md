Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone.start-data-source-run-on-disabled-data-source-rejected
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone.start-data-source-run-on-disabled-data-source-rejected|_refusal#14|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 4fbc3341999b2cecf670dfe57046143be6651135

# datazone StartDataSourceRun accepts a run on a DISABLED data source (200 REQUESTED) instead of refusing with 409 ConflictException

> _Note: this issue was identified against the code base at commit `4fbc3341999b2cecf670dfe57046143be6651135`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDataSourceRun

## Description
Cause 1 of 1: StartDataSourceRun does not consider the data source's `enableSetting`, so a run can be started on a data source whose enableSetting is DISABLED. Failing check ids: datazone.start-data-source-run-on-disabled-data-source-rejected.

AWS: DataZone refuses StartDataSourceRun when the addressed data source is not enabled. Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json): StartDataSourceRun models ConflictException with @httpError 409 ("There is a conflict while performing this action."), and the operation's only stateful inputs are domainIdentifier/dataSourceIdentifier. The model does not spell out the enable-setting rule, so the refusal wording is recorded behavior only: HTTP 409, error code `ConflictException`, message `Cannot start new dataSourceRun because the dataSource's enableSetting is not set to ENABLED.` — that message is entirely FIXED text (it names no request value, no id and no timestamp), so it is reproduced verbatim for this error class. The refusal also records nothing: ListDataSourceRuns for that data source still answers an empty `items` list after the refused start. Once UpdateDataSource sets enableSetting=ENABLED the same call is accepted, and after it is set back to DISABLED the same 409 refusal returns and the source's run list is unchanged.

Emulator: the call succeeds. The replay shows HTTP 200 with a freshly minted run — `status: 'REQUESTED'`, `type: 'PRIORITIZED'`, a dataSourceConfigurationSnapshot and created/updated timestamps — for a data source created with enableSetting DISABLED. The run is persisted (it is inserted into the domain's data_source_runs map), so the source's run list is polluted by a start AWS never accepted. No ConflictException is ever produced by this handler: it only refuses on domain authorization (AccessDenied), domain/data-source lookup misses (ResourceNotFound) and the emulator's own per-domain run cap (ServiceQuotaExceeded).

Why: a client that gates ingestion on the enable setting — disabling a data source to stop it from running, then asserting that a start is refused — sees the start succeed and a run appear. Code that catches ConflictException to detect "the source is disabled" never takes that branch, and the disabled source accrues runs and imported inventory assets that real DataZone would never create, so later asserts on run counts, activities and delete-ability diverge from AWS.

Fix: in the StartDataSourceRun handler's state check — after the data source is resolved from the store and before a run is minted and inserted — refuse with the modeled ConflictException (409) when the stored data source's enableSetting is not ENABLED, and return before anything is written so the refusal leaves the domain's run list untouched. The same guard belongs on any other path that mints a run for a disabled source.

Traces: datazone.start-data-source-run-on-disabled-data-source-rejected (checks the DISABLED refusal, that the refusal records no run, the accepted run after UpdateDataSource enableSetting=ENABLED, and the refusal again after re-disabling).

## Evidence
Check: datazone.start-data-source-run-on-disabled-data-source-rejected [mismatch]

Expected (AWS, as the check asserts):
  StartDataSourceRun on a data source with enableSetting=DISABLED raises
  code    = "ConflictException" (HTTP 409)
  message = "Cannot start new dataSourceRun because the dataSource's enableSetting is not set to ENABLED."
  and ListDataSourceRuns for that data source still returns [].

Actual (emulator):
  AssertionError: expected a refusal, the call succeeded:
  {'ResponseMetadata': {'HTTPStatusCode': 200, ...},
   'domainId': 'dzd_<id>', 'dataSourceId': '<id>', 'id': '<id>', 'projectId': '<id>',
   'status': 'REQUESTED', 'type': 'PRIORITIZED',
   'dataSourceConfigurationSnapshot': '{"glueRunConfiguration":{...}}',
   'createdAt': <ts>, 'updatedAt': <ts>}
  (the ids/timestamps above are per-run values, not part of the requirement)

Code: services/service-com-amazonaws-datazone-datazone/src/ops/start_data_source_run.rs lines 221-291 resolve the data source and immediately mint/insert a run; the stored data source's enableSetting is never read, and ConflictException (declared at line 119 of the same file) is never constructed anywhere in the handler.

## Steps to Reproduce
1. CreateDomain, CreateProject and CreateEnvironment in the emulator, then CreateDataSource of type GLUE for that project/environment with enableSetting=DISABLED; wait for GetDataSource to report status READY.
2. Call StartDataSourceRun(domainIdentifier=<domain>, dataSourceIdentifier=<source>).
   Expected: HTTP 409 ConflictException "Cannot start new dataSourceRun because the dataSource's enableSetting is not set to ENABLED."
   Actual: HTTP 200 with a new run in status REQUESTED.
3. Call ListDataSourceRuns(domainIdentifier=<domain>, dataSourceIdentifier=<source>).
   Expected: items == []. Actual: the run created in step 2 is listed.
4. UpdateDataSource(enableSetting=ENABLED), wait for READY/ENABLED, StartDataSourceRun again — this one AWS accepts — then UpdateDataSource(enableSetting=DISABLED) and repeat step 2: the refusal must return and the run list must still hold only the one accepted run.
