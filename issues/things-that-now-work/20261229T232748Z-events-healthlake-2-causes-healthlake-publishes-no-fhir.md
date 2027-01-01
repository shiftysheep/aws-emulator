Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__healthlake.fhir-datastore-lifecycle-events-reach-a-rule-filtered-on-its-name events__healthlake.active-fhir-datastore-emits-no-creation-failed-event events__healthlake.export-job-events-name-job-and-output-location events__healthlake.import-job-refused-validation-level-emits-no-job-event
Issue-Key: events__healthlake.fhir-datastore-lifecycle-events-reach-a-rule-filtered-on-its-name|_collect_until#23|AssertionError|raise AssertionError(f"{what}: received detail-types {sorted(by_type)!r}, still missing "
Issue-Key: events__healthlake.active-fhir-datastore-emits-no-creation-failed-event|_first_arrival#14|AssertionError|raise AssertionError(f"control queue saw {sorted(seen)!r}, never all of {sorted(want)!r}")
Issue-Key: events__healthlake.export-job-events-name-job-and-output-location|run#58|AssertionError|assert wanted <= kinds, f"export job events at the rule's queue: {sorted(kinds)!r}"
Issue-Key: events__healthlake.import-job-refused-validation-level-emits-no-job-event|run#61|AssertionError|assert "Import Job Completed" in kinds, (
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.healthlake#HealthLake
Issue-Commit: 4d7b05a9a2fcf301bb9c1f581f4011ac600c6c82

# events__healthlake: 2 causes — HealthLake publishes no FHIR datastore lifecycle events and no import/export job events to EventBridge

> _Note: this issue was identified against the code base at commit `4d7b05a9a2fcf301bb9c1f581f4011ac600c6c82`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFHIRDatastore

## Description
HealthLake never publishes any event to the EventBridge default bus, so every default-bus rule scoped to its source receives nothing. Two net-new root causes, each grounded in failing checks of this suite; no open issue covers HealthLake eventing.

Cause 1 of 2: no FHIR datastore lifecycle event is ever published.
AWS: recorded behavior only — creating a FHIR datastore publishes, on the EventBridge default bus, events from source `aws.healthlake` with detail-types `Data Store Creating` and then `Data Store Active` as the datastore provisions (and the corresponding deletion detail-types as it is removed), each carrying the datastore's identifiers in its detail, so a default-bus rule filtered on the datastore's name delivers them to its target. A datastore that reaches ACTIVE publishes no creation-failed event.
Emulator: the datastore provisions, but the rule's queue receives nothing at all — the collected detail-types are `[]` for the whole budget, in both the lifecycle check and the no-creation-failed differential (the latter can therefore reach no verdict, since it has no positive event to bound its wait).
Why: a client wired to react to datastore readiness through EventBridge never fires, and a negative assertion ('no failure event') is indistinguishable from 'no events at all'.
Fix: the CreateFHIRDatastore/DeleteFHIRDatastore handlers and the datastore state machine — publish the datastore state-change events to the default bus on each transition.
Traces: events__healthlake.fhir-datastore-lifecycle-events-reach-a-rule-filtered-on-its-name, events__healthlake.active-fhir-datastore-emits-no-creation-failed-event

Cause 2 of 2: no import/export job event is ever published.
AWS: recorded behavior only — a FHIR export job and a FHIR import job each publish default-bus events from source `aws.healthlake` whose detail-types include `Export Job Completed` and `Import Job Completed`, naming the job and (for exports) its output location in the detail, so a default-bus rule targeting a queue receives them.
Emulator: the jobs run, but the rule's queue holds no job events at all (`export job events at the rule's queue: []`, `control job's Completed event missing at the rule's queue; got []`).
Why: a client that waits on EventBridge for job completion, instead of polling DescribeFHIR*Job, never wakes up; and the import-job rejection differential cannot be judged because its control job produces no event either.
Fix: the StartFHIRExportJob/StartFHIRImportJob handlers and the job state machine — publish the job state-change events to the default bus on each terminal transition.
Traces: events__healthlake.export-job-events-name-job-and-output-location, events__healthlake.import-job-refused-validation-level-emits-no-job-event

## Evidence
Cause 1 — expected detail-types {'Data Store Creating', 'Data Store Active'} at the rule's queue; actual `create events: received detail-types [], still missing ['Data Store Active', 'Data Store Creating']` and `control queue saw [], never all of ['Data Store Active', 'Data Store Creating']`.
Cause 2 — expected the export job's event kinds at the rule's queue and `Import Job Completed` for the control job; actual `export job events at the rule's queue: []` and `control job's Completed event missing at the rule's queue; got []`.

## Steps to Reproduce
1. Create an EventBridge rule on the default bus with a pattern on source `aws.healthlake` (filtered on the datastore name for Cause 1) and an SQS target with a policy allowing events.amazonaws.com.
2. Cause 1: CreateFHIRDatastore and poll the queue until ACTIVE — expect `Data Store Creating` then `Data Store Active` detail-types; observe nothing arrives.
3. Cause 2: with the datastore ACTIVE, StartFHIRExportJob and StartFHIRImportJob and poll the queue — expect `Export Job Completed` / `Import Job Completed`; observe nothing arrives.
