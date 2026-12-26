Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appflow.cancel-flow-executions-run-of-another-flow-rejected appflow.create-flow-client-token-reuse-with-changed-description-rejected appflow.delete-redshift-connector-profile-in-use-by-flow-rejected-until-forced appflow.redshift-serverless-connector-profile-reads-back-and-keeps-name-unique
Issue-Key: appflow.cancel-flow-executions-run-of-another-flow-rejected|run#14|AssertionError|assert spared["executionStatus"] == "Successful", (
Issue-Key: appflow.create-flow-client-token-reuse-with-changed-description-rejected|run#19|AssertionError|assert got == ("ConflictException", _HASH_MISMATCH), (
Issue-Key: appflow.delete-redshift-connector-profile-in-use-by-flow-rejected-until-forced|run#21|AssertionError|assert (refused[0], refused[1], masked) == want, (
Issue-Key: appflow.redshift-serverless-connector-profile-reads-back-and-keeps-name-unique|run#24|AssertionError|assert refused == want, f"a second create under the same name gave {refused!r}"
Issue-Finder-Service: com.amazonaws.appflow#SandstoneConfigurationServiceLambda
Issue-Trace-Services: com.amazonaws.appflow#SandstoneConfigurationServiceLambda com.amazonaws.redshiftdata#RedshiftData
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# appflow: 4 causes — flow runs of a large source end 'Error' on an emulator-only ceiling, CreateFlow idempotency-conflict code/message wrong, and two connector-profile conflict messages are emulator prose

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartFlow

## Description
Four distinct AppFlow defects, all surfaced by behavioural checks of the appflow service. The open issue 20261029T192701Z-appflow-error-message-text-diverges-from-aws-wording.md names AppFlow message wording in general; it does not carry these replay keys, so causes 2-4 are filed here and that issue is named for context.

Cause 1 of 4: a flow run whose Amazon S3 source holds a large record set ends 'Error' instead of 'Successful'.
AWS: StartFlow on an on-demand S3-to-S3 flow transfers every record of the source objects; DescribeFlowExecutionRecords then reports executionStatus 'Successful' and executionResult.recordsProcessed equal to the number of source rows (600000 in this check), and the destination holds those rows. The model publishes no per-run record or byte limit (Smithy: CancelFlowExecutions/StartFlow declare no quota error for run size; ServiceQuotaExceededException is modelled for CreateFlow's flow count only); recorded behaviour only for the transfer itself. The check's cancel assertions (invalidExecutions == [other flow's run]) passed, so only the run's own outcome diverges.
Emulator: the run of the flow that was NOT cancelled ends executionStatus 'Error'. services/service-com-amazonaws-appflow-sandstoneconfigurationservicelambda/src/state/flow_run.rs caps one run at MAX_RECORDS_PER_RUN = 100_000 records and MAX_SOURCE_BYTES_PER_RUN = 8 MiB and ends a run that meets a ceiling in the modelled failure state with errorInfo 'The source location holds more records than one run of this emulator transfers.' / '...more data than one run of this emulator transfers.' Those sentences exist in no AWS response.
Why: a client that moves a realistic data set sees every such run fail, recordsProcessed never matches the source, and no rows land at the destination — a data-plane result that is wrong rather than merely incomplete.
Fix: the run pipeline in src/state/flow_run.rs (its per-run ceilings and the Error outcome they produce) and the outcome attached in src/ops/start_flow.rs.
Traces: appflow.cancel-flow-executions-run-of-another-flow-rejected.

Cause 2 of 4: CreateFlow replayed under an already-used clientToken with a CHANGED body is refused with the wrong error class and an emulator-authored message.
AWS: CreateFlow's clientToken is an @idempotencyToken (Smithy: CreateFlow.clientToken, ClientToken len 1..256, pattern ^[ -~]+$) and CreateFlow models ConflictException (HTTP 409). A replay whose body differs from the recorded idempotent request is refused with code ConflictException and message 'Conflict executing request: The request body hash values of the idempotency record and the request do not match or the idempotency record has expired.' — that sentence is fixed text in full; no part of it is taken from the request.
Emulator: code ValidationException (HTTP 400) with message 'clientToken was already used to create the flow <flowName> with a different definition' (fixed text 'clientToken was already used to create the flow ... with a different definition', variable part the flow name from the request).
Why: a retrying client catches the wrong exception type — ValidationException is not retried or handled as a conflict — and sees a 400 where AWS returns 409, so SDK idempotency handling diverges.
Fix: the CreateFlow handler's idempotency branch (services/service-com-amazonaws-appflow-sandstoneconfigurationservicelambda/src/ops/create_flow.rs) and the refusal sentence in src/state/refusals.rs.
Traces: appflow.create-flow-client-token-reuse-with-changed-description-rejected.

Cause 3 of 4: DeleteConnectorProfile's in-use refusal message is emulator prose.
AWS: DeleteConnectorProfile models ConflictException (HTTP 409). Deleting a profile a flow uses, without forceDelete, is refused 409 ConflictException with message 'Conflict executing request: Connector profile: <profileName> is associated with one or more flows. If you still want to delete it, then make delete request with forceDelete flag as true. Some of the associated flows are: [<flowName>]' — everything outside the two placeholders is fixed text; <profileName> is the connectorProfileName from the request and <flowName> the associated flow names from the emulator's state.
Emulator: the code (ConflictException) and status (409) are right, the message is 'Conflict executing request: Connector Profile <profileName> is in use by the flow <flowName>, please set forceDelete to true or delete the flow first.'
Why: clients and operators match on this sentence to tell an in-use profile from any other conflict; the emulator's wording also mis-spells the resource ('Connector Profile' vs 'Connector profile:') and omits the bracketed list of associated flows that tells a caller what to delete first.
Fix: the DeleteConnectorProfile handler's refusal text (src/ops/delete_connector_profile.rs / src/state/refusals.rs).
Traces: appflow.delete-redshift-connector-profile-in-use-by-flow-rejected-until-forced.

Cause 4 of 4: CreateConnectorProfile's duplicate-name refusal message names the profile, AWS's does not.
AWS: CreateConnectorProfile models ConflictException (HTTP 409). A second create under an existing connectorProfileName is refused 409 ConflictException with the fixed sentence 'Conflict executing request: Connector profile already exists.' — it carries no value from the request at all.
Emulator: 409 ConflictException with 'Conflict executing request: Connector Profile with name <profileName> already exists.' (extra 'with name <profileName>', and 'Connector Profile' capitalised).
Why: a client that compares the message, or that logs it as AWS words it, sees text AWS never returns; the stored profile itself read back correctly, so only the refusal sentence diverges.
Fix: the CreateConnectorProfile duplicate-name branch (src/ops/create_connector_profile.rs / src/state/refusals.rs).
Traces: appflow.redshift-serverless-connector-profile-reads-back-and-keeps-name-unique.

## Evidence
Cause 1 — expected spared['executionStatus'] == 'Successful' and recordsProcessed == 600000; got AssertionError: "the other flow's run ended 'Error' after the refused cancel" (check appflow.cancel-flow-executions-run-of-another-flow-rejected). Emulator ceilings: MAX_RECORDS_PER_RUN = 100_000, MAX_SOURCE_BYTES_PER_RUN = 8 MiB (src/state/flow_run.rs:209-214).

Cause 2 — expected ('ConflictException', 'Conflict executing request: The request body hash values of the idempotency record and the request do not match or the idempotency record has expired.'); got ('ValidationException', 'clientToken was already used to create the flow sim2real-aftok-flow-7e47145ac40b with a different definition'). HTTP 400 instead of 409.

Cause 3 — expected ('ConflictException', 409, 'Conflict executing request: Connector profile: <profile> is associated with one or more flows. If you still want to delete it, then make delete request with forceDelete flag as true. Some of the associated flows are: [<flow>]'); got ('ConflictException', 409, 'Conflict executing request: Connector Profile <profile> is in use by the flow <flow>, please set forceDelete to true or delete the flow first.').

Cause 4 — expected ('ConflictException', 409, 'Conflict executing request: Connector profile already exists.'); got ('ConflictException', 409, 'Conflict executing request: Connector Profile with name <profile> already exists.').

## Steps to Reproduce
1. Cause 1: create two on-demand S3-to-S3 CSV flows over a source object holding 600000 rows, StartFlow both, CancelFlowExecutions on one flow naming both run ids, then poll DescribeFlowExecutionRecords for the other flow's run — it ends 'Error', not 'Successful' with recordsProcessed 600000.
2. Cause 2: CreateFlow with clientToken T; repeat the identical request (answers as the first, correct); repeat it with a changed description — observe ValidationException/400 instead of ConflictException/409 with the hash-mismatch sentence.
3. Cause 3: create a Redshift connector profile, create a flow that writes through it, then DeleteConnectorProfile without forceDelete — compare the message.
4. Cause 4: CreateConnectorProfile with a name, then CreateConnectorProfile again with the same name and a different bucketPrefix — compare the message.
