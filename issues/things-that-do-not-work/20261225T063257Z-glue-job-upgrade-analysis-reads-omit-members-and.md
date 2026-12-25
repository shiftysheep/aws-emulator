Issue-Source: trace-sweep-divergence
Issue-Trace: glue-job-upgrade-analysis-observe-stop
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-job-upgrade-analysis-observe-stop glue-job-upgrade-analysis-stop job-upgrade-consent-enum-refusals glue-get-job-upgrade-analysis-id-pattern
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|GetJobUpgradeAnalysis|2xx->2xx|$.createdOn
Issue-Key: glue|GetJobUpgradeAnalysis|2xx->2xx|$.currentVersion
Issue-Key: glue|GetJobUpgradeAnalysis|2xx->2xx|$.encryptionSettings
Issue-Key: glue|GetJobUpgradeAnalysis|2xx->2xx|$.lastModifiedOn
Issue-Key: glue|GetJobUpgradeAnalysis|2xx->2xx|$.logConfiguration
Issue-Key: glue|GetJobUpgradeAnalysis|2xx->2xx|$.resultPath
Issue-Key: glue|GetJobUpgradeAnalysis|2xx->2xx|$.runConfiguration
Issue-Key: glue|GetJobUpgradeAnalysis|2xx->2xx|$.validationConfigurations
Issue-Key: glue|StartJobUpgradeAnalysis|4xx->4xx|$.Message
Issue-Key: glue|StopJobUpgradeAnalysis|4xx->4xx|$.Message
Issue-Key: glue|GetJobUpgradeAnalysis|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: d8850de5734fb4a2af55cdac5f4dc1dd5d71932b

# Glue job upgrade analysis reads omit members and refusals use emulator wording

> _Note: this issue was identified against the code base at commit `d8850de5734fb4a2af55cdac5f4dc1dd5d71932b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetJobUpgradeAnalysis

## Description
The Glue job-upgrade-analysis surface diverges in two ways: GetJobUpgradeAnalysis's success body is missing most of the analysis record, and three refusal paths answer with emulator-authored text instead of AWS's. Five causes, one service.

Cause 1 of 5 — GetJobUpgradeAnalysis omits the analysis record's configuration and timestamp members (observing analysis).
AWS: recorded behavior only — the on-disk Smithy model's GetJobUpgradeAnalysisResponse names jobName, analysisId, status, sourceVersion, targetVersion, analysisType, autoUpgradeEvaluationSummary, errorMessage and autoUpgradeEligibilitySummary, and says nothing about the members below; the recording shows the live service additionally returning `createdOn`, `lastModifiedOn`, `currentVersion`, `resultPath`, `encryptionSettings`, `logConfiguration`, `runConfiguration` and `validationConfigurations` at the top level of the 200 body. createdOn/lastModifiedOn are the analysis's own timestamps, currentVersion is the job's Glue version at analysis time, and encryptionSettings/logConfiguration/runConfiguration/validationConfigurations echo the analysis configuration (validationConfigurations carrying DataQualityCheckType, defaulting to NONE).
Emulator: answers 200 but every one of those members is absent.
Why: a client polling an upgrade analysis cannot read when it was created or last modified, which Glue version it is upgrading from, where the result is written, or which validation configuration it is running under — so an upgrade workflow that gates on validationConfigurations/currentVersion has nothing to read and either stalls or treats the analysis as unconfigured.
Fix: the GetJobUpgradeAnalysis handler's response projection (it must emit the stored analysis record's timestamps, version and configuration blocks, not just the identity and status members).
Traces: glue-job-upgrade-analysis-observe-stop#task#10 (also #task#13).

Cause 2 of 5 — the same omission on a stopped analysis.
AWS: recorded behavior only — same members, with createdOn/lastModifiedOn carrying concrete epoch timestamps.
Emulator: all of createdOn, lastModifiedOn, currentVersion, encryptionSettings, logConfiguration, runConfiguration and validationConfigurations absent from the 200 body.
Why: as cause 1; listed separately because it is a distinct replay cluster covering the stop trajectory, so fixing only the observe path leaves it failing.
Fix: same projection.
Traces: glue-job-upgrade-analysis-stop#task#8 (also #task#10, #task#13).

Cause 3 of 5 — StartJobUpgradeAnalysis consent refusal is worded by the emulator.
AWS: Smithy: StartJobUpgradeAnalysis declares InvalidInputException (client, httpError 400); the message text is recorded behavior only. The recorded 400 body carries `$.Message` = `Cannot record upgrade consent for analysis <analysisId>: it is not awaiting consent (current status: <status>).` Fixed text: `Cannot record upgrade consent for analysis `, `: it is not awaiting consent (current status: `, `).`; variable parts: the analysis id from the request and the analysis's current status from emulator state.
Emulator: answers 400 with `The analysis must be in WAITING_FOR_CONSENT status.` — a message that names neither the analysis nor its actual status.
Why: the client cannot tell which analysis was refused nor what state it is actually in, so a consent loop cannot decide whether to wait or restart.
Fix: StartJobUpgradeAnalysis's consent-state validation, which must render the analysis id and the current status into the message.
Traces: glue-job-upgrade-analysis-observe-stop#task#11 (cluster also covers #task#15, glue-job-upgrade-analysis-stop#task#14, job-upgrade-consent-enum-refusals#task#1).

Cause 4 of 5 — StopJobUpgradeAnalysis not-found refusal is worded by the emulator.
AWS: Smithy: StopJobUpgradeAnalysis declares EntityNotFoundException (client, httpError 400). Recorded 400 `$.Message` = `AnalysisId for job name is not found` — entirely fixed text, with no request values interpolated.
Emulator: answers 400 with `Job <job name> has no upgrade analysis with id <analysis id>`, interpolating request values AWS does not.
Why: clients and test suites that match the documented refusal text do not recognise the emulator's message, and the emulator leaks request identifiers AWS deliberately omits.
Fix: StopJobUpgradeAnalysis's analysis lookup/refusal path.
Traces: glue-job-upgrade-analysis-stop#task#15 (also #task#16).

Cause 5 of 5 — GetJobUpgradeAnalysis not-found refusal reports the wrong subject.
AWS: Smithy: GetJobUpgradeAnalysis declares EntityNotFoundException (client, httpError 400). Recorded 400 `$.Message` = `Analysis Id for Job name is not found.` — fixed text naming the analysis id as the missing subject.
Emulator: answers 400 with `Job not found.`, blaming the job rather than the analysis even though the job exists.
Why: a client retries or re-creates the job instead of the analysis, because the refusal names the wrong missing entity.
Fix: GetJobUpgradeAnalysis's lookup path — the analysis-id miss must not fall through to the job-not-found message.
Traces: glue-get-job-upgrade-analysis-id-pattern#task#1 (cluster also covers glue-job-upgrade-analysis-observe-stop#task#16, glue-job-upgrade-analysis-stop#task#19).

The open issue 20261209T190429Z-glue-job-run-bookmark-source-control-and-upgrade.md covers GetJob/GetJobRun upgrade metadata on this surface; the replay reports none of the five clusters above as owned by it.

## Evidence
Replay of simparity-wire-aws-v1, verdict=mismatch, all five clusters unowned.

Cause 1 (glue-job-upgrade-analysis-observe-stop#task#10, 200->200): $.createdOn missing, $.lastModifiedOn missing, $.currentVersion missing (expected '4.0'), $.resultPath missing, $.encryptionSettings missing (expected {}), $.logConfiguration missing (expected {}), $.runConfiguration missing (expected {}), $.validationConfigurations missing (expected {'DataQualityCheckType': 'NONE'}); emulator returned None for each.
Cause 2 (glue-job-upgrade-analysis-stop#task#8, 200->200): same members missing, createdOn/lastModifiedOn expected as epoch timestamps.
Cause 3 (glue-job-upgrade-analysis-observe-stop#task#11, 400->400): $.Message expected 'Cannot record upgrade consent for analysis ja-65b68e1f-e796-4701-8a42-454d406bbd21: it is not awaiting consent (current status: OBSERVING).', got 'The analysis must be in WAITING_FOR_CONSENT status.'
Cause 4 (glue-job-upgrade-analysis-stop#task#15, 400->400): $.Message expected 'AnalysisId for job name is not found', got 'Job sim2real-probe-glue-upg-9eb65503 has no upgrade analysis with id ja-00000000-0000-4000-8000-000000000000'.
Cause 5 (glue-get-job-upgrade-analysis-id-pattern#task#1, 400->400): $.Message expected 'Analysis Id for Job name is not found.', got 'Job not found.'

(The analysis ids, job names and timestamps above are this run's values; the requirements are the member set and the fixed message text with request/state values substituted.)

## Steps to Reproduce
1. Replay fixture glue-job-upgrade-analysis-observe-stop; at step task#10 call GetJobUpgradeAnalysis for the observing analysis and diff the 200 body against the recording — the configuration and timestamp members are absent.
2. At step task#11 attempt to record upgrade consent while the analysis is OBSERVING and compare the 400 $.Message.
3. Replay glue-job-upgrade-analysis-stop step task#8 (same missing members on a stopped analysis) and step task#15 (StopJobUpgradeAnalysis with an unknown analysis id).
4. Replay glue-get-job-upgrade-analysis-id-pattern step task#1 (GetJobUpgradeAnalysis with an analysis id that does not exist on an existing job).
