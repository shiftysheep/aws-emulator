Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatchomni.reported-run-scores-cases-by-its-rule-and-ends-with-a-verdict
Issue-Shape-Id: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Key: cloudwatchomni.reported-run-scores-cases-by-its-rule-and-ends-with-a-verdict|run#27|AssertionError|assert counts == {"casesTotal": 4, "casesReported": 3, "passed": 2, "failed": 1, "notRun": 1}, (
Issue-Finder-Service: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Trace-Services: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Commit: 98e6d71a793fb3468215c22fbe338aff79172867

# cloudwatchomni GetExperimentRun reports summary.notRun = 0 for declared dataset cases the producer never reported

> _Note: this issue was identified against the code base at commit `98e6d71a793fb3468215c22fbe338aff79172867`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetExperimentRun

## Description
ONE cause, in the cloudwatchomni emulator, grounded in a replayed behavioral check.

Cause 1 of 1: the ExperimentCaseSummary the emulator derives for a reported run never counts a declared-but-unreported dataset case as NOT_RUN, so summary.notRun is 0 even when the run's dataset declares more cases than the producer has reported.

AWS: Smithy (com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend): GetExperimentRun output run is ExperimentRunDetails, whose `summary` member targets ExperimentCaseSummary. ExperimentCaseSummary.notRun is documented as "The number of cases with status NOT_RUN, including cases that were never reported."; the shape itself is documented "Case counts and rates for a run. Rates use casesTotal as the denominator once the run is COMPLETED, and casesDone while it is RUNNING or STOPPING or when it is DID_NOT_FINISH." The run's declared size comes from the run block's ExperimentRunDataset.caseCount (Integer, range 1..100000), which the emulator does honour for casesTotal. So for a RUNNING reported run whose dataset declares N cases and whose producer has reported R distinct cases (R < N), AWS reports casesTotal = N, casesReported = R and notRun = N - R, i.e. one per declared case that has not been reported.

Emulator: for a reported run created by PutExperimentRunResults with dataset.caseCount 4 and three distinct cases reported across two batches, GetExperimentRun returns summary {casesTotal: 4, casesReported: 3, passed: 2, failed: 1, notRun: 0} — every other counter in that set matches AWS, only notRun is 0 where it must be 1 (the general rule: notRun must equal the number of declared cases never reported, here casesTotal - casesReported). The check fails at the summary assertion and never reaches the later passRate / metrics / verdict / results-log assertions, so this issue states only the notRun divergence.

Why: notRun is how a client learns how much of a declared dataset has actually been reported. A constant 0 makes an incomplete run indistinguishable from a fully reported one, so a release gate or a dashboard reading the run concludes the whole dataset ran; the producer also loses the only signal that cases it declared are still outstanding.

Fix: the run-summary derivation shared by the PutExperimentRunResults / GetExperimentRun handlers (and the run state it persists): derive notRun from the dataset's declared caseCount minus the distinct reported cases, counting an unreported declared case as CaseStatus NOT_RUN, rather than counting only cases explicitly reported with a NOT_RUN status.

NOTE ON RELATED OPEN ISSUES: 20261225T014426Z-cloudwatchomni-experiment-run-case-accounting-misclassifies-scored-cases.md records the same notRun-is-0 symptom on StopExperimentRun (its cause 2) from the wire corpus; it does not carry this check's replay key and its scope is the stopped-run path, so this GetExperimentRun/open-run occurrence is filed here. 20261219T151456Z and 20261220T095203Z record the run family being unrouted; the operations are now routed and this is not that defect.

Traces: cloudwatchomni.reported-run-scores-cases-by-its-rule-and-ends-with-a-verdict.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout (51/61 passed).

[mismatch] cloudwatchomni.reported-run-scores-cases-by-its-rule-and-ends-with-a-verdict
  AssertionError: three cases reported of four declared were summarised as {'casesTotal': 4, 'casesReported': 3, 'passed': 2, 'failed': 1, 'notRun': 0}
  Expected (AWS): {'casesTotal': 4, 'casesReported': 3, 'passed': 2, 'failed': 1, 'notRun': 1}

Request shape that produced it: PutExperimentRunResults creates the reported run with run.dataset {source: OTHER, name: <dataset name>, caseCount: 4} and run.rule caseCriteria minScore 0.4 / gates passRate min 0.6; two batches report three distinct cases (scores 0.75, 0.25, 0.5). GetExperimentRun on the still-RUNNING run then returns run.summary with notRun 0.

Only the notRun member diverges in that comparison; casesTotal, casesReported, passed and failed all match AWS, which shows the declared caseCount is stored (casesTotal 4) but is never differenced against the reported cases to populate notRun.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite simparity-behavioral-aws-v1.
2. Run check cloudwatchomni.reported-run-scores-cases-by-its-rule-and-ends-with-a-verdict, or by hand: CreateExperiment (experimentType DATASET, dataset config with an execution role and a results log group), then PutExperimentRunResults for a new runId with run.dataset.caseCount = 4 and two reported cases, then a second PutExperimentRunResults with a third case.
3. Call GetExperimentRun for that experimentId/runId while the run is still RUNNING and read run.summary.
4. Observe notRun = 0; AWS reports notRun = 1 (casesTotal 4 - casesReported 3), the declared case the producer never reported.
