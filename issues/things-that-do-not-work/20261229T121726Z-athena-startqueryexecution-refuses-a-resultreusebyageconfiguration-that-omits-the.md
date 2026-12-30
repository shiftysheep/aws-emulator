Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena.result-reuse-enabled-omitted-defaults-to-no-reuse
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena|StartQueryExecution|InvalidRequestException
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: 2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5

# athena: StartQueryExecution refuses a ResultReuseByAgeConfiguration that omits the @default'ed Enabled member as a null-constraint violation instead of defaulting it to false

> _Note: this issue was identified against the code base at commit `2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQueryExecution

## Description
REOPENS 20261207T103848Z-athena-startqueryexecution-settles-a-select-over-a-row.md: its fix left the call refused. That issue claimed StartQueryExecution's result-reuse path works end to end (a SELECT over a delimited-text external table in an engine-v3 workgroup carrying ResultReuseConfiguration settling SUCCEEDED with ReusedPreviousResult bookkeeping); the seeded run of this check now gets that far, but the next submission on the same path — the one that omits the @default'ed Enabled member — is refused outright, so the reuse contract behind it is still unreachable. This is not described as a new defect.

ONE cause, grounded in one athena check the replay report left unmarked.

Cause 1 of 1: a ResultReuseConfiguration.ResultReuseByAgeConfiguration sent WITHOUT Enabled is refused with a null-constraint validation error instead of being accepted with Enabled defaulted to false.
Failing check ids for this cause: athena.result-reuse-enabled-omitted-defaults-to-no-reuse
  AWS:      Smithy (services/service-com-amazonaws-athena-amazonathena/smithy-model/com-amazonaws-athena-amazonathena.json): ResultReuseByAgeConfiguration.Enabled targets Boolean and carries BOTH @required and @default false, documented as "True if previous query results can be reused when the query is run; otherwise, false. The default is false." A required member that carries a default is absent-able on the wire: the service fills it with the default rather than reporting it null (MaxAgeInMinutes likewise defaults, @range 0..10080). StartQueryExecution's only modeled client refusals are InvalidRequestException (400) and TooManyRequestsException (400). Recorded behavior: with Enabled left out of ResultReuseByAgeConfiguration (MaxAgeInMinutes 60 present), the request is ACCEPTED (HTTP 200, a QueryExecutionId minted), the execution settles SUCCEEDED, GetQueryExecution reports ResultReuseConfiguration.ResultReuseByAgeConfiguration.Enabled false, Statistics.ResultReuseInformation.ReusedPreviousResult false (the query is recomputed although a reusable result from the seed run exists), and GetQueryResults returns the recomputed rows; the identical query sent afterwards with Enabled true reports ReusedPreviousResult true.
  Emulator: the submission is refused before it runs — botocore.errorfactory.InvalidRequestException: An error occurred (InvalidRequestException) when calling the StartQueryExecution operation: 1 validation error detected: Value null at 'resultReuseConfiguration.resultReuseByAgeConfiguration.enabled' failed to satisfy constraint: Member must not be null. So the centralized deserialize/validate walk treats the @required member as must-not-be-null and ignores its @default, refusing a request AWS accepts. Nothing downstream of it is observable: no execution is minted, Enabled is never recorded as false, and the recompute-vs-reuse decision for the defaulted case is never taken.
  Why:      any client that omits the member — a wire client, a non-botocore SDK, or botocore with parameter_validation off (exactly how this check sends it, because the model marks Enabled required) — is refused a legal request with a 400 it cannot repair by sending anything AWS requires. A client relying on "the default is false" gets a hard failure instead of a recomputed result, and a service that answers 400 for an absent defaulted member diverges for every @required+@default member in this model, not only this one.
  Fix:      the centralized request walk's validation of StartQueryExecutionInput in the athena service crate (the generated input schema/validate step behind services/service-com-amazonaws-athena-amazonathena/src/ops/start_query_execution.rs and src/ops/types.rs): a @required member that also carries @default must be FILLED with its default when absent on the wire, never reported as a null-constraint violation. Behind that, StartQueryExecution's reuse decision must record ResultReuseByAgeConfiguration.Enabled false for such a submission and recompute (Statistics.ResultReuseInformation.ReusedPreviousResult false), while an identical submission with Enabled true inside the MaxAgeInMinutes window still reports ReusedPreviousResult true.
  Traces:   athena.result-reuse-enabled-omitted-defaults-to-no-reuse

## Evidence
Check: athena.result-reuse-enabled-omitted-defaults-to-no-reuse (verdict: error)
Request (sent with botocore Config(parameter_validation=False), since the model marks Enabled required): StartQueryExecution(QueryString="SELECT sum(amount) AS total FROM <db>.readings", WorkGroup=<engine-v3 workgroup with ResultConfiguration.OutputLocation>, ResultReuseConfiguration={"ResultReuseByAgeConfiguration": {"MaxAgeInMinutes": 60}}).
Expected (AWS): HTTP 200 with a QueryExecutionId; the execution settles SUCCEEDED; GetQueryExecution reports ResultReuseConfiguration.ResultReuseByAgeConfiguration.Enabled == false and Statistics.ResultReuseInformation.ReusedPreviousResult == false; GetQueryResults returns the recomputed rows ([["total"],["60"]] for the check's data).
Actual (emulator): HTTP 400 InvalidRequestException — "1 validation error detected: Value null at 'resultReuseConfiguration.resultReuseByAgeConfiguration.enabled' failed to satisfy constraint: Member must not be null" (raised in botocore client.py _make_api_call, i.e. the emulator's response, not a client-side check). The preceding seed submission with Enabled true succeeded and reported ReusedPreviousResult false, so the path up to this submission works.

## Steps to Reproduce
1. s3:CreateBucket <bucket>; s3:PutObject <bucket>/rows/part-0.csv with body "10,alpha\n20,beta\n30,gamma\n".
2. athena:CreateWorkGroup(Name=<wg>, Configuration={ResultConfiguration:{OutputLocation:"s3://<bucket>/results/"}, EngineVersion:{SelectedEngineVersion:"Athena engine version 3"}}).
3. athena:StartQueryExecution "CREATE DATABASE <db>", then "CREATE EXTERNAL TABLE <db>.readings (amount int, label string) ROW FORMAT DELIMITED FIELDS TERMINATED BY ',' LOCATION 's3://<bucket>/rows/'" in that workgroup; both settle SUCCEEDED.
4. athena:StartQueryExecution(QueryString="SELECT sum(amount) AS total FROM <db>.readings", WorkGroup=<wg>, ResultReuseConfiguration={ResultReuseByAgeConfiguration:{Enabled:true, MaxAgeInMinutes:60}}) — settles SUCCEEDED with ReusedPreviousResult false (seed).
5. With client-side parameter validation disabled, athena:StartQueryExecution(same QueryString, WorkGroup=<wg>, ResultReuseConfiguration={ResultReuseByAgeConfiguration:{MaxAgeInMinutes:60}}) — observe HTTP 400 InvalidRequestException "Value null at 'resultReuseConfiguration.resultReuseByAgeConfiguration.enabled' ... Member must not be null"; AWS accepts it and mints an execution.
6. On the accepted execution, read GetQueryExecution.ResultReuseConfiguration.ResultReuseByAgeConfiguration.Enabled (must be false) and Statistics.ResultReuseInformation.ReusedPreviousResult (must be false, i.e. recomputed), and GetQueryResults (the recomputed rows).
7. Re-submit the identical query with Enabled true inside the window — ReusedPreviousResult must be true.
