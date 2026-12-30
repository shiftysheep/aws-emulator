Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatchomni-stop-experiment-run-rejects-malformed-ids-and-overlong-detail
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatchomni-stop-experiment-run-rejects-malformed-ids-and-overlong-detail
Issue-Shape-Id: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Key: cloudwatchomni|GetExperimentRun|2xx->2xx|$.run.summary.notRun
Issue-Related: 20261225T014426Z-cloudwatchomni-experiment-run-verdict-checks-collapse-to-one.md
Issue-Finder-Service: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Trace-Services: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Commit: fd41ee292427ad83f1fcfac7310f658a72dcc039

# cloudwatchomni experiment run reports caseRecordsWritten and summary.notRun as 0 on GetExperimentRun

> _Note: this issue was identified against the code base at commit `fd41ee292427ad83f1fcfac7310f658a72dcc039`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetExperimentRun

## Description
ONE cause in the cloudwatchomni emulator, grounded in replayed wire fixture steps.

Cause 1 of 1: GetExperimentRun returns an ExperimentRunDetails whose caseRecordsWritten is 0 and whose summary.notRun is 0 for a reported run that has had case records written and whose dataset declares more cases than were reported.
AWS: Smithy (com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend): GetExperimentRun output member `run` targets ExperimentRunDetails. ExperimentRunDetails.caseRecordsWritten (Integer) is documented "The number of case records written, across every attempt and revision" — it is a cumulative count of the case records the run has accepted, so after N case records have been written it is N, never 0. ExperimentRunDetails.summary targets ExperimentCaseSummary, whose `notRun` member is documented "The number of cases with status NOT_RUN, including cases that were never reported" — so a declared dataset case the producer never reported counts toward notRun, i.e. notRun includes casesTotal minus the distinct cases reported. The recorded response for this run (status 200) carries caseRecordsWritten equal to the number of case records written for the run and notRun equal to the number of declared-but-unreported cases; both are >= 1 here while the emulator reports 0.
Emulator: answers HTTP 200 (status matches) but with $.run.caseRecordsWritten = 0 and $.run.summary.notRun = 0 for a run whose records were written and whose dataset declares an unreported case. Both counters appear to be hard 0 rather than derived: the emulator never increments caseRecordsWritten when it accepts a result batch, and never differences the dataset's declared caseCount against the distinct reported cases to populate notRun.
Why: caseRecordsWritten is the only acknowledgement a producer has that its result batches were durably recorded; a constant 0 makes a run that accepted records indistinguishable from one that accepted none, so retry logic re-sends batches or reports data loss. notRun = 0 makes a partially reported dataset look fully run, so a release gate or dashboard reading the run concludes every declared case executed and passes a run that never finished its dataset.
Fix: the run-state accounting shared by the PutExperimentRunResults / StopExperimentRun / GetExperimentRun handlers — increment the run's caseRecordsWritten by the number of case records each accepted batch writes (across attempts and revisions, so it never decreases), and derive summary.notRun from the dataset's declared caseCount minus the distinct reported cases, counting an unreported declared case as NOT_RUN instead of counting only cases explicitly reported with that status.
Traces: cloudwatchomni-stop-experiment-run-rejects-malformed-ids-and-overlong-detail#task#10 and #task#12 (GetExperimentRun).

NOTE ON RELATED OPEN ISSUES: 20261225T014426Z-cloudwatchomni-experiment-run-case-accounting-misclassifies-scored-cases.md owns the StopExperimentRun step of this same fixture (task#11) and 20261225T020811Z-cloudwatchomni-getexperimentrun-reports-summary-notrun-0-for-declared.md records the notRun symptom from a behavioral check; neither carries the replay key of these GetExperimentRun steps, so this occurrence — and in particular the caseRecordsWritten half of it on the read path — is filed here and must be re-replayed against this fixture step to confirm the fix.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (428 steps, 379 passed, 49 mismatched).

[mismatch] cloudwatchomni-stop-experiment-run-rejects-malformed-ids-and-overlong-detail#task#10 (GetExperimentRun), status 200 == 200:
  $.run.caseRecordsWritten: expected 1, got 0
  $.run.summary.notRun: expected 1, got 0
  Same cluster: cloudwatchomni-stop-experiment-run-rejects-malformed-ids-and-overlong-detail#task#12

Every other member of the returned run matches (ids, status, target, evaluators, timestamps and the remaining summary counters), which shows the run is stored and read back correctly and only these two derived counters are never computed: the emulator knows the dataset's declared size and the reported cases, yet reports notRun 0, and it accepted the case record batch, yet reports caseRecordsWritten 0.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Replay fixture cloudwatchomni-stop-experiment-run-rejects-malformed-ids-and-overlong-detail and stop at step task#10 (GetExperimentRun); step task#12 repeats the read.
3. By hand: create an experiment, create a reported run with PutExperimentRunResults declaring a dataset whose caseCount exceeds the number of cases reported, and report at least one case record.
4. Call GetExperimentRun for that experimentId/runId and read run.caseRecordsWritten and run.summary.notRun.
5. Observe both are 0; AWS reports caseRecordsWritten equal to the number of case records written (1 here) and notRun equal to the declared cases never reported (1 here).
