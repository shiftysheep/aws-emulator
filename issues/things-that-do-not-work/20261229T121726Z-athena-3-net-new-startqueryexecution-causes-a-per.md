Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena.engine-version-override-on-spark-workgroup-rejected athena.managed-results-workgroup-query-with-result-configuration-rejected athena.start-query-execution-engine-version-auto-rejected
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena.engine-version-override-on-spark-workgroup-rejected|_refusal#32|AssertionError|raise AssertionError(f"expected the request to be refused, but it was accepted: {result!r}")
Issue-Key: athena.managed-results-workgroup-query-with-result-configuration-rejected|_refusal#14|AssertionError|raise AssertionError(f"the request was accepted, returning {out!r}")
Issue-Key: athena.start-query-execution-engine-version-auto-rejected|run#18|AssertionError|assert got == ("InvalidRequestException", "The selected engine version is not valid."), (
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: 2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5

# athena: 3 net-new StartQueryExecution causes — a per-query EngineVersion override is accepted on a Spark workgroup, a ResultConfiguration is accepted in a managed-results workgroup, and the AUTO refusal message is emulator-authored

> _Note: this issue was identified against the code base at commit `2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQueryExecution

## Description
Three net-new root causes in the Athena emulator's StartQueryExecution submit-time validation, all grounded in failing behavioral checks the replay report left unmarked (no ALREADY-FILED and no OWNED-by marker). Athena is bootstrapped and answers; the divergence is in what the submission is judged against before an execution id is minted. Open issue 20261218T065003Z-athena-duckdb-workgroups-do-not-run-duckdb-sql.md owns the DuckDB-workgroup checks and open issue 20261225T023341Z-athena-a-calculation-submitted-into-an-idle-spark-966d05.md owns the Spark-calculation checks; neither carries any of the replay keys below and neither describes these three refusals.

Cause 1 of 3: a per-query EngineVersion override is ACCEPTED in an Apache Spark (PySpark) workgroup instead of being refused, and an execution id is minted.
Failing check ids for this cause: athena.engine-version-override-on-spark-workgroup-rejected
  AWS:      Smithy (services/service-com-amazonaws-athena-amazonathena/smithy-model/com-amazonaws-athena-amazonathena.json): StartQueryExecution (POST /query-executions, 200) takes EngineVersion (NameString, @length 1..128); its only modeled client refusals are InvalidRequestException (400) and TooManyRequestsException (400). A workgroup created with Configuration.EngineVersion.SelectedEngineVersion matching "PySpark engine version <n>" plus an ExecutionRole is a Spark workgroup — GetWorkGroup reports EffectiveEngineVersion "PySpark engine version <n>" for it — and such a workgroup runs sessions/calculations, not SQL executions pinned to an Athena SQL engine. Recorded behavior: StartQueryExecution(QueryString="SELECT 3 AS n", WorkGroup=<spark workgroup>, EngineVersion="Athena engine version 3") is refused with HTTP 400, Error.Code "InvalidRequestException" and Error.Message "EngineVersion is not supported for this workgroup." — that message is entirely fixed text for this error class, with no parts taken from the request or from state. The same override in a SQL workgroup is accepted and the execution reports EngineVersion.EffectiveEngineVersion "Athena engine version <n>" (that positive control passes against the emulator today).
  Emulator: the call returns HTTP 200 with a freshly minted QueryExecutionId and raises nothing. Replay: AssertionError: expected the request to be refused, but it was accepted: {... 'HTTPStatusCode': 200, ... 'QueryExecutionId': '<uuid>'} (check line 164 / _refusal line 29). So the handler never compares the submitted EngineVersion against the engine FAMILY of the workgroup it resolved; the per-query override path (services/service-com-amazonaws-athena-amazonathena/src/ops/start_query_execution.rs, the EngineVersion block at lines 248-258) only rejects AUTO.
  Why:      a client that submits SQL with an explicit engine pin into a Spark workgroup — a common copy/paste or config error — receives a success and an execution id, so it reports the query as submitted and then polls an execution that can never run on the engine it asked for. It also leaks a phantom execution into that workgroup's ListQueryExecutions, which AWS never creates for a submission refused at submit time.
  Fix:      StartQueryExecution's submit-time validation in the athena service crate (services/service-com-amazonaws-athena-amazonathena/src/ops/start_query_execution.rs, beside the existing EngineVersion check) must, once the named workgroup is resolved, refuse a request carrying EngineVersion when that workgroup's configured EngineVersion.SelectedEngineVersion is a PySpark engine, answering 400 InvalidRequestException with AWS's fixed message and minting no execution.
  Traces:   athena.engine-version-override-on-spark-workgroup-rejected

Cause 2 of 3: a ResultConfiguration sent to a workgroup that stores results in Athena managed storage is ACCEPTED instead of refused, and an execution id is minted.
Failing check ids for this cause: athena.managed-results-workgroup-query-with-result-configuration-rejected
  AWS:      Smithy: ManagedQueryResultsConfiguration.Enabled (Boolean, @default false, @required) is documented as "If set to true, allows you to store query results in Athena owned storage ... A workgroup cannot have the ResultConfiguration$OutputLocation parameter when you set this field to true."; StartQueryExecution.ResultConfiguration is the client-side results setting. Recorded behavior: in a workgroup whose GetWorkGroup Configuration reports ManagedQueryResultsConfiguration.Enabled true, StartQueryExecution carrying ResultConfiguration (here only EncryptionConfiguration.EncryptionOption "SSE_S3") is refused with HTTP 400, Error.Code "InvalidRequestException" and Error.Message "ManagedQueryResultsConfiguration and ResultConfiguration cannot be set together." — fixed text for this class, no request- or state-derived parts — and NOTHING is started: ListQueryExecutions for that workgroup afterwards lists only the bare queries. The bare query in the same workgroup is accepted and returns the expected rows (that control passes today).
  Emulator: the call returns HTTP 200 with a minted QueryExecutionId. Replay: AssertionError: the request was accepted, returning {... 'HTTPStatusCode': 200, ... 'QueryExecutionId': '<uuid>'} (check line 82 / _refusal line 27). The handler therefore does not read the resolved workgroup's ManagedQueryResultsConfiguration when deciding whether a client-side ResultConfiguration is admissible.
  Why:      a client that moves a workgroup to Athena managed storage and leaves its per-query ResultConfiguration in place gets silent acceptance instead of the refusal AWS uses to tell it the two settings are mutually exclusive, so it never learns which storage its results actually went to, and an execution AWS would not have created appears in ListQueryExecutions.
  Fix:      StartQueryExecution's submit-time validation in services/service-com-amazonaws-athena-amazonathena/src/ops/start_query_execution.rs: when the resolved workgroup's Configuration.ManagedQueryResultsConfiguration.Enabled is true and the request carries ResultConfiguration at all, answer 400 InvalidRequestException with AWS's fixed message and record no execution.
  Traces:   athena.managed-results-workgroup-query-with-result-configuration-rejected

Cause 3 of 3: EngineVersion "AUTO" is refused with the right status and code but an emulator-authored message.
Failing check ids for this cause: athena.start-query-execution-engine-version-auto-rejected
  AWS:      Smithy: EngineVersion.SelectedEngineVersion is "The engine version requested by the user. Possible values are determined by the output of ListEngineVersions, including AUTO. The default is AUTO." — AUTO is selectable by a WORKGROUP, not by a single submission. Recorded behavior: StartQueryExecution(QueryString=..., WorkGroup=<wg>, EngineVersion="AUTO") is refused with HTTP 400, Error.Code "InvalidRequestException" and Error.Message "The selected engine version is not valid." — the whole message is fixed text for this class; it names neither the submitted value nor the workgroup. A named version from ListEngineVersions ("Athena engine version 3") is accepted and runs (that control passes today).
  Emulator: the refusal is 400 InvalidRequestException with Error.Message "AUTO is not supported." Replay: AssertionError: EngineVersion AUTO on StartQueryExecution returned ('InvalidRequestException', 'AUTO is not supported.') (check line 92). The text comes from the constant crate::state::ENGINE_VERSION_AUTO_NOT_SUPPORTED returned at services/service-com-amazonaws-athena-amazonathena/src/ops/start_query_execution.rs lines 254-258.
  Why:      the status and code are right, but the message a client logs, matches on, or shows a human is not AWS's. A caller that distinguishes the invalid-engine-version class by message text (the code InvalidRequestException covers every input refusal this operation makes) mis-routes the failure, and anything asserting on AWS's wording fails against the emulator.
  Fix:      replace that constant's text with AWS's fixed message for the class in services/service-com-amazonaws-athena-amazonathena/src/state (the ENGINE_VERSION_AUTO_NOT_SUPPORTED definition) and keep the 400/InvalidRequestException classification already in start_query_execution.rs.
  Traces:   athena.start-query-execution-engine-version-auto-rejected

## Evidence
Cause 1 — athena.engine-version-override-on-spark-workgroup-rejected (verdict: mismatch)
Request: CreateWorkGroup(Name=<spark-wg>, Configuration={EngineVersion:{SelectedEngineVersion:"PySpark engine version 3"}, ExecutionRole:<role arn>, ResultConfiguration:{OutputLocation:"s3://<bucket>/spark/"}}) then StartQueryExecution(QueryString="SELECT 3 AS n", WorkGroup=<spark-wg>, EngineVersion="Athena engine version 3").
Expected (AWS): ClientError, HTTP 400, Error.Code "InvalidRequestException", Error.Message "EngineVersion is not supported for this workgroup.", no execution minted.
Actual (emulator): HTTP 200 and a QueryExecutionId; no error raised (the request-id/execution-id in the replay output are per-run values, not part of the requirement).

Cause 2 — athena.managed-results-workgroup-query-with-result-configuration-rejected (verdict: mismatch)
Request: CreateWorkGroup(Name=<wg>, Configuration={EngineVersion:{SelectedEngineVersion:"Athena engine version 3"}, ManagedQueryResultsConfiguration:{Enabled:true}}); GetWorkGroup confirms Enabled true; StartQueryExecution(QueryString="SELECT 7 AS seven", WorkGroup=<wg>, ResultConfiguration={EncryptionConfiguration:{EncryptionOption:"SSE_S3"}}).
Expected (AWS): HTTP 400, Error.Code "InvalidRequestException", Error.Message "ManagedQueryResultsConfiguration and ResultConfiguration cannot be set together."; ListQueryExecutions(WorkGroup=<wg>) lists only the bare control queries.
Actual (emulator): HTTP 200 with a QueryExecutionId.

Cause 3 — athena.start-query-execution-engine-version-auto-rejected (verdict: mismatch)
Request: StartQueryExecution(QueryString="SELECT 'engine-pinned' AS marker", WorkGroup=<wg>, EngineVersion="AUTO").
Expected (AWS): ("InvalidRequestException", "The selected engine version is not valid.")
Actual (emulator): ("InvalidRequestException", "AUTO is not supported.")

## Steps to Reproduce
Cause 1:
1. s3:CreateBucket <bucket>; iam:CreateRole trusting athena.amazonaws.com with s3:GetObject/PutObject/ListBucket on <bucket>.
2. athena:CreateWorkGroup(Name=<sql-wg>, Configuration={ManagedQueryResultsConfiguration:{Enabled:true}}).
3. athena:CreateWorkGroup(Name=<spark-wg>, Configuration={EngineVersion:{SelectedEngineVersion:"PySpark engine version 3"}, ExecutionRole:<role arn>, ResultConfiguration:{OutputLocation:"s3://<bucket>/spark/"}}); athena:GetWorkGroup reports EffectiveEngineVersion "PySpark engine version 3".
4. athena:StartQueryExecution(QueryString="SELECT 3 AS n", WorkGroup=<sql-wg>, EngineVersion="Athena engine version 3") — accepted, settles SUCCEEDED on an Athena SQL engine (control).
5. athena:StartQueryExecution(QueryString="SELECT 3 AS n", WorkGroup=<spark-wg>, EngineVersion="Athena engine version 3") — observe HTTP 200 + QueryExecutionId; AWS answers 400 InvalidRequestException "EngineVersion is not supported for this workgroup." and mints nothing.

Cause 2:
1. athena:CreateWorkGroup(Name=<wg>, Configuration={EngineVersion:{SelectedEngineVersion:"Athena engine version 3"}, ManagedQueryResultsConfiguration:{Enabled:true}}).
2. athena:StartQueryExecution(QueryString="SELECT 7 AS seven", WorkGroup=<wg>) — accepted; poll GetQueryExecution to SUCCEEDED; GetQueryResults returns [["seven"],["7"]] (control).
3. athena:StartQueryExecution(QueryString="SELECT 7 AS seven", WorkGroup=<wg>, ResultConfiguration={EncryptionConfiguration:{EncryptionOption:"SSE_S3"}}) — observe HTTP 200 + QueryExecutionId; AWS answers 400 InvalidRequestException "ManagedQueryResultsConfiguration and ResultConfiguration cannot be set together.".
4. athena:ListQueryExecutions(WorkGroup=<wg>) — only the bare queries should be listed.

Cause 3:
1. athena:CreateWorkGroup(Name=<wg>, Configuration={ManagedQueryResultsConfiguration:{Enabled:true}}).
2. athena:ListEngineVersions — confirm "Athena engine version 3" is offered.
3. athena:StartQueryExecution(QueryString="SELECT 'engine-pinned' AS marker", WorkGroup=<wg>, EngineVersion="Athena engine version 3") — accepted and SUCCEEDED (control).
4. athena:StartQueryExecution(same QueryString, WorkGroup=<wg>, EngineVersion="AUTO") — observe Error.Message "AUTO is not supported."; AWS answers "The selected engine version is not valid." with the same 400/InvalidRequestException.
