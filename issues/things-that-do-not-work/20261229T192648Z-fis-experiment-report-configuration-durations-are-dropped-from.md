Issue-Source: trace-sweep-divergence
Issue-Trace: fis-create-experiment-template-report-dashboard-identifier-length-bound
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: fis-create-experiment-template-report-dashboard-identifier-length-bound fis-create-experiment-template-report-pre-experiment-duration-pattern
Issue-Shape-Id: com.amazonaws.fis#FaultInjectionSimulator
Issue-Key: fis|CreateExperimentTemplate|2xx->2xx|$.experimentTemplate.experimentReportConfiguration.postExperimentDuration
Issue-Key: fis|CreateExperimentTemplate|2xx->2xx|$.experimentTemplate.experimentReportConfiguration.preExperimentDuration
Issue-Key: fis|GetExperimentTemplate|2xx->2xx|$.experimentTemplate.experimentReportConfiguration.postExperimentDuration
Issue-Key: fis|GetExperimentTemplate|2xx->2xx|$.experimentTemplate.experimentReportConfiguration.preExperimentDuration
Issue-Finder-Service: com.amazonaws.fis#FaultInjectionSimulator
Issue-Trace-Services: com.amazonaws.fis#FaultInjectionSimulator
Issue-Commit: f6e8c24038d83ed7be619495bd09c2cd2e40e5d2

# fis experiment report configuration durations are dropped from template state and responses

> _Note: this issue was identified against the code base at commit `f6e8c24038d83ed7be619495bd09c2cd2e40e5d2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateExperimentTemplate

## Description
Four causes, all one shared fault seen on both the write and the read path: the experimentReportConfiguration durations supplied on CreateExperimentTemplate are neither echoed in the create response nor retained in the stored template, so GetExperimentTemplate loses them too. Both the create-side and the get-side causes must be closed; a fix that only patches the create serializer leaves the Get responses still missing the members. A fixer must close ALL FOUR before submitting.

Cause 1 of 4 — CreateExperimentTemplate response omits both preExperimentDuration and postExperimentDuration.
AWS: Smithy com.amazonaws.fis — CreateExperimentTemplate input member experimentReportConfiguration -> CreateExperimentTemplateReportConfigurationInput, which carries `preExperimentDuration` and `postExperimentDuration` (both ReportConfigurationDuration, @length(0,32), @pattern ^[\S]+$, documented as "The duration before/after the experiment start/end time for the data sources to include in the report"). The operation's output is ExperimentTemplate, whose experimentReportConfiguration -> ExperimentTemplateReportConfiguration carries those same two members. AWS returns 200 and echoes each duration the request supplied, verbatim, as an ISO-8601 duration string; the value is whatever the caller sent.
Emulator: answers 200, but $.experimentTemplate.experimentReportConfiguration.preExperimentDuration and .postExperimentDuration are absent from the body.
Why: a client reading back the template it just created cannot confirm the report window it configured; code that round-trips the create response into a later UpdateExperimentTemplate silently drops both durations, changing the report configuration it meant to preserve.
Fix: the CreateExperimentTemplate handler/state for the fis service crate — carry both duration members from CreateExperimentTemplateReportConfigurationInput into the stored ExperimentTemplate, and serialize them in the ExperimentTemplate response projection.
Traces: fis-create-experiment-template-report-dashboard-identifier-length-bound#task#4.

Cause 2 of 4 — GetExperimentTemplate omits both durations for the same template.
AWS: Smithy: GetExperimentTemplate output experimentTemplate -> ExperimentTemplate, including experimentReportConfiguration.preExperimentDuration and .postExperimentDuration. AWS returns 200 with the durations that were stored at create time.
Emulator: answers 200 with both members missing — confirming the values are lost in state, not merely in the create serializer.
Why: Get is the authoritative read of a template; a caller that lists or diffs templates sees a report configuration with no window at all, and cannot distinguish "no durations configured" from "durations dropped by the service".
Fix: the same template state record and the shared ExperimentTemplate serializer used by GetExperimentTemplate.
Traces: fis-create-experiment-template-report-dashboard-identifier-length-bound#task#5.

Cause 3 of 4 — CreateExperimentTemplate omits postExperimentDuration when only that member is supplied alongside a pre-experiment duration under test.
AWS: as Cause 1 — postExperimentDuration is echoed independently of preExperimentDuration; each member stands on its own.
Emulator: answers 200 with $.experimentTemplate.experimentReportConfiguration.postExperimentDuration missing while the rest of the report configuration is present, so the omission is per-member and not a wholesale drop of experimentReportConfiguration.
Why: the report window is asymmetric after the round trip — the caller's post-experiment collection window disappears while the pre-experiment one appears to have been accepted.
Fix: same as Cause 1; the handler must map every member of the report configuration, not a subset.
Traces: fis-create-experiment-template-report-pre-experiment-duration-pattern#task#4.

Cause 4 of 4 — GetExperimentTemplate omits postExperimentDuration for that template.
AWS: as Cause 2 — the stored postExperimentDuration is returned on read.
Emulator: answers 200 with the member absent.
Why: as Cause 2, for the post-experiment half of the window.
Fix: same state record and ExperimentTemplate serializer.
Traces: fis-create-experiment-template-report-pre-experiment-duration-pattern#task#5.

## Evidence
Cause 1 — CreateExperimentTemplate, expected 200 / actual 200:
  $.experimentTemplate.experimentReportConfiguration.preExperimentDuration: missing (expected 'PT20M', got None)
  $.experimentTemplate.experimentReportConfiguration.postExperimentDuration: missing (expected 'PT20M', got None)
  (fixture fis-create-experiment-template-report-dashboard-identifier-length-bound, step task#4)

Cause 2 — GetExperimentTemplate, expected 200 / actual 200: same two members missing (same fixture, step task#5) — the values are absent from state, not just from the create response.

Cause 3 — CreateExperimentTemplate, expected 200 / actual 200:
  $.experimentTemplate.experimentReportConfiguration.postExperimentDuration: missing (expected 'PT20M', got None)
  (fixture fis-create-experiment-template-report-pre-experiment-duration-pattern, step task#4)

Cause 4 — GetExperimentTemplate, expected 200 / actual 200: same member missing (same fixture, step task#5).

The quoted 'PT20M' is the value those recordings happened to send; the requirement is that whatever duration string the request supplies is stored and echoed, not that value.

Model evidence: Smithy com.amazonaws.fis — CreateExperimentTemplateReportConfigurationInput{outputs, dataSources, preExperimentDuration, postExperimentDuration} and ExperimentTemplateReportConfiguration{outputs, dataSources, preExperimentDuration, postExperimentDuration}; ReportConfigurationDuration = string @length(0,32) @pattern ^[\S]+$.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the fis wire fixtures.
2. POST /experimentTemplates with an experimentReportConfiguration carrying preExperimentDuration and postExperimentDuration (fixture fis-create-experiment-template-report-dashboard-identifier-length-bound, step task#4) and inspect $.experimentTemplate.experimentReportConfiguration — both members are absent.
3. GET /experimentTemplates/{id} for the template just created (same fixture, step task#5) — both members are still absent, showing the durations were never stored.
4. Repeat with fixture fis-create-experiment-template-report-pre-experiment-duration-pattern steps task#4 (create) and task#5 (get) — postExperimentDuration is missing from both responses.
