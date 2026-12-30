Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__schemas.create-schema-emits-schema-created-and-schema-version-created-events events__schemas.schema-created-event-reaches-the-rule-queue-with-the-registry-and-type events__schemas.version-created-rule-never-receives-schema-created-event
Issue-Key: events__schemas.create-schema-emits-schema-created-and-schema-version-created-events|run#39|AssertionError|assert schema is not None, (
Issue-Key: events__schemas.schema-created-event-reaches-the-rule-queue-with-the-registry-and-type|phase#2|AssertionError|raise AssertionError(f"{tag} {exc}") from exc
Issue-Key: events__schemas.version-created-rule-never-receives-schema-created-event|run#19|AssertionError|assert schema is not None, (
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.schemas#schemas
Issue-Commit: 4d7b05a9a2fcf301bb9c1f581f4011ac600c6c82

# events__schemas: EventBridge Schemas publishes no 'Schema Created' or 'Schema Version Created' event to the default bus

> _Note: this issue was identified against the code base at commit `4d7b05a9a2fcf301bb9c1f581f4011ac600c6c82`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchema

## Description
Cause 1 of 1: CreateSchema emits no schema events at all.
AWS: recorded behavior only — CreateSchema publishes two events on the EventBridge default bus from source `aws.schemas`: one with detail-type `Schema Created` and one with detail-type `Schema Version Created`, each naming the registry, the schema name, its type and (for the version event) the version number in the detail, so default-bus rules filtered on those detail-types deliver them to their targets. A rule scoped to `Schema Version Created` receives only the version event and never the `Schema Created` one.
Emulator: the schema is created, but no event reaches any default-bus rule — all three checks observe an empty queue: `none of 1 CreateSchema calls delivered both ['Schema Created', 'Schema Version Created']; events []`, `no 'Schema Created' event for this run reached the queue after 3 trigger(s); it held 0 message(s)`, and `Schema Created for [], Schema Version Created for []`. Because nothing is published, the negative check (a version-scoped rule must not receive the created event) also reaches no verdict.
Why: a client that reacts to schema registration through EventBridge (code-binding generation, downstream registry sync) never fires, and the per-detail-type routing of the schemas source cannot be exercised at all.
Fix: the CreateSchema handler (and the schema-version write it performs) — publish the `Schema Created` and `Schema Version Created` events to the EventBridge default bus.
Traces: events__schemas.create-schema-emits-schema-created-and-schema-version-created-events, events__schemas.schema-created-event-reaches-the-rule-queue-with-the-registry-and-type, events__schemas.version-created-rule-never-receives-schema-created-event

## Evidence
Expected: both `Schema Created` and `Schema Version Created` events from source `aws.schemas` delivered to default-bus rules, carrying the registry, schema name, type and version.
Actual: `AssertionError: none of 1 CreateSchema calls delivered both ['Schema Created', 'Schema Version Created']; events []`; `[phase 2/3 trigger] no 'Schema Created' event for this run reached the queue after 3 trigger(s); it held 0 message(s) of [], the last with detail []`; `no create of 1 delivered both its Schema Created event to the twin rule and its version 1 Schema Version Created event to the version rule; Schema Created for [], Schema Version Created for []`.

## Steps to Reproduce
1. Create an SQS queue with a policy allowing events.amazonaws.com and a default-bus EventBridge rule with pattern {"source":["aws.schemas"],"detail-type":["Schema Created"]} (and a sibling rule on "Schema Version Created") targeting it.
2. Call schemas CreateSchema with an OpenAPI 3 document in a registry.
3. Poll the queue — expect one `Schema Created` and one `Schema Version Created` event naming the registry, schema and version; observe the queue stays empty.
