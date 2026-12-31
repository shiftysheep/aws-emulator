Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.resume-durable-execution-name-past-64-chars-rejected lambda.provisioned-concurrency-invocation-reports-no-init-duration
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.resume-durable-execution-name-past-64-chars-rejected|_poll#26|AssertionError|raise AssertionError(f"gave up waiting for {what}; last read {value!r}")
Issue-Key: lambda.provisioned-concurrency-invocation-reports-no-init-duration|_invoke_tail#6|Timeout|resp = lam.invoke(FunctionName=target, LogType="Tail", Payload=b"{}")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: cd0bdcdc277df4b7972484a51f14facdac0ddfcf

# lambda: 2 causes remain — a resumed durable execution never leaves RUNNING in the booted emulator, and an Invoke of a qualifier with a READY provisioned-concurrency allocation never answers

> _Re-filed from `20261229T071723Z-lambda-8-net-new-causes-checkpointdurableexecution-applies-four.md`, whose other six causes are fixed. These two are NOT fixed and are recorded here so neither is recorded as working. Both replay keys above are the ones those two checks fail on, copied unchanged, so a replay still binds them to an open report._

## Operation
ResumeDurableExecution, PutProvisionedConcurrencyConfig / Invoke

## Description

Cause 1 of 2 — a PAUSED durable execution resumed by its own ARN never leaves RUNNING (check: lambda.resume-durable-execution-name-past-64-chars-rejected).
AWS: `ResumeDurableExecution` (POST /2025-12-01/durable-executions/{DurableExecutionArn}/resume, 202) "resumes a paused durable execution […] the status changes to `RUNNING` when Lambda processes the request", after which the execution runs on and reaches a terminal status; `GetDurableExecution` then serves `Status` SUCCEEDED with the handler's own value as its `Result`, and the history carries exactly one `ExecutionPaused` and one `ExecutionResumed`.
Emulator: against the BOOTED emulator the resumed execution keeps answering HTTP 200 with `Status` 'RUNNING' until the check gives up ("gave up waiting for the resumed execution to finish").
What has been ruled out, over real HTTP requests through the router in this checkout (both suites are added by the change that fixed the other six causes of the parent report, and both pass):
* `services/service-com-amazonaws-lambda-awsgirapiservice/tests/all/durable_wait_outlives_the_function_timeout.rs` — a durable handler whose only operation is a wait of 1, 2, 6 or 25 seconds under a one-second function `Timeout` reaches SUCCEEDED with its own value and records the wait, and one whose wait reaches past its own `ExecutionTimeout` ends as TIMED_OUT. A durable run is bounded by the execution's timeout and not by the function's (`state/execution.rs`, `execution_timeout_left`), so a long wait is not what ends such a run.
* `services/service-com-amazonaws-lambda-awsgirapiservice/tests/all/scratch_pause_long_wait.rs` — the recorded fixture's own shape: a 25-second durable wait, a three-second function `Timeout`, `DurableConfig {ExecutionTimeout: 900, RetentionPeriodInDays: 1}`, an `Invoke` with `InvocationType=Event`, `PauseDurableExecution`, a poll to PAUSED, `ResumeDurableExecution` on the execution's own ARN and a poll for the terminal status — which reaches SUCCEEDED carrying the handler's value.
So the divergence is not reproducible in process: whatever leaves the execution RUNNING happens only in the booted emulator. The one way this emulator leaves a durable execution RUNNING with nobody to continue it is `DurableOutcome::OutOfTime` (`state/durable_run.rs`): a run the platform ended at a bound of TIME leaves the execution running, and nothing re-invokes the handler — "for the invocation a DURABLE EXECUTION is the run of there is no second run of the handler at all once one has been made" (`state/async_invocation.rs`) — so the execution is only ended by its own `ExecutionTimeout`, 900 seconds later. AWS re-invokes the handler, which REPLAYS from the checkpointed operations.
Fix (hypothesis to confirm with the booted emulator's own trace, which is the evidence this report lacks): either the run of such an execution is being stopped at a bound of this host in the booted emulator, in which case the durable execution needs a fresh run — the replay the programming model is built for, handed the operations the execution has already taken (`state::durable_run::initial_execution_state` currently reports only the `ExecutionStarted` operation) — or the asynchronous delivery of the invocation is not completing there at all.
Also reported, with the same symptom and three further checks, by `20261227T170729Z-lambda-7-net-new-causes-listdurableexecutionsbyfunction-mutual-exclusion.md` (its Cause 2).

Cause 2 of 2 — an Invoke of a version whose provisioned concurrency reports READY never answers (check: lambda.provisioned-concurrency-invocation-reports-no-init-duration).
AWS: `PutProvisionedConcurrencyConfig` "initializes a requested number of execution environments so that they are prepared to respond immediately to your function's invocations", so once the allocation reads READY an invocation of that qualifier is served at once by a standing, initialised environment: its `LogType=Tail` tail carries one REPORT line with NO `Init Duration` field and a separate `INIT_REPORT` line that does carry it, while a first-ever `$LATEST` invocation's REPORT does carry `Init Duration`.
Emulator: the check is killed by the harness after 60 s, with `lam.invoke(FunctionName='<fn>:<version>', LogType='Tail')` raising the client's own read timeout.
Why, in the code: the allocation initialises NOTHING. `state/execution/warm_pool.rs::provision` — the one seam that stands an environment up ahead of an invocation — is called only from `CreateFunction`, `UpdateFunctionCode` and `UpdateFunctionConfiguration`, never from `PutProvisionedConcurrencyConfig`, and what it stands up is a BLANK interpreter that reads no function's configuration. The allocation reaches READY (`state.rs`, `PROVISIONED_CONCURRENCY_ALLOCATION_DELAY`) with no environment of the function behind it, so the first invocation of the provisioned qualifier pays both the environment build (allowed up to `ENVIRONMENT_BUILD_SPAN`, 60 s) and the INIT phase that imports the function's deliberately slow module scope (allowed up to `INIT_PHASE_HOST_SPAN`, 180 s) on its own path — longer than the caller's own wait, which is exactly the recorded timeout. The allocation reporting READY while nothing was initialised is also a success no engine produced.
Fix: make the ALLOCATION pay the initialization — stand an execution environment up for the function version with its configuration applied and its handler module imported, keyed by the provisioned-concurrency environment key `state/execution_slot.rs` admits an invocation into, so an invocation of a READY qualifier finds it standing in the pool and waits for its own run alone. That needs a `warm_pool::Served` composed outside the invoke path (today only `state::execution::run_invocation` composes one, from an `Invocation`), which is the capability this emulator is missing.
Also named by `20261119T010000Z-lambda-4-causes-of-the-parent-report-remain-provisioned-concurrency-never-answers-the-node-exit-envelope-the-heap-off-heap-split-and-the-absent-ruby-runtime.md` (its Cause 1).

## Evidence
Cause 1: AssertionError: gave up waiting for the resumed execution to finish; last read {... 'Status': 'RUNNING', 'DurableConfig': {'RetentionPeriodInDays': 1, 'ExecutionTimeout': 900} ...} — GetDurableExecution answered HTTP 200 with Status 'RUNNING' throughout. Expected Status 'SUCCEEDED' with the handler's return value, and one `ExecutionPaused` beside one `ExecutionResumed`. The two refusal legs ahead of it pass: a well-formed 64-character execution name answers ResourceNotFoundException "Durable Execution does not exist", and a 65-character one InvalidParameterValueException "Invalid durable execution arn: '<the ARN from the request>'".
Cause 2: 'Error: Check timed out after 60.0s', the blocked call being lam.invoke(FunctionName='<fn>:<version>', LogType='Tail', Payload=b'{}') after GetProvisionedConcurrencyConfig reported Status READY.

## Steps to Reproduce
Cause 1:
1. CreateFunction(Runtime='python3.13', DurableConfig={'ExecutionTimeout':900,'RetentionPeriodInDays':1}) with a handler whose only operation is a 25-second durable wait and which returns its input.
2. Invoke(InvocationType='Event', DurableExecutionName=<name>), wait for Status RUNNING, PauseDurableExecution, wait for Status PAUSED.
3. ResumeDurableExecution(DurableExecutionArn=<the execution's own ARN>) and poll GetDurableExecution: against the booted emulator it reads RUNNING indefinitely instead of reaching SUCCEEDED.

Cause 2:
1. CreateFunction(Runtime='python3.12', MemorySize=512) with a deliberately slow module scope; Invoke(LogType='Tail') once on $LATEST (its REPORT carries Init Duration).
2. PublishVersion, PutProvisionedConcurrencyConfig(Qualifier=<version>, ProvisionedConcurrentExecutions=1), poll GetProvisionedConcurrencyConfig until Status READY.
3. Invoke(FunctionName='<fn>:<version>', LogType='Tail') — the call does not answer inside the caller's wait; expected one REPORT line without 'Init Duration' plus an INIT_REPORT line carrying it.
