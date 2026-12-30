Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__ssm.label-parameter-version-attach-and-move-each-emit-a-label-change-event events__ssm.label-parameter-version-reserved-prefix-label-rejected-and-emits-no-label-event events__ssm.update-ops-item-event-names-who-modified-it-and-when
Issue-Key: events__ssm.label-parameter-version-attach-and-move-each-emit-a-label-change-event|_await#14|AssertionError|raise AssertionError(f"no {what} event arrived; the queue held {got!r}")
Issue-Key: events__ssm.label-parameter-version-reserved-prefix-label-rejected-and-emits-no-label-event|_await#18|AssertionError|raise AssertionError(f"no {what} event arrived; the queue held {got!r}")
Issue-Key: events__ssm.update-ops-item-event-names-who-modified-it-and-when|run#32|AssertionError|assert set(detail) == _UPDATE_FIELDS, f"update detail fields were {sorted(detail)!r}"
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.ssm#AmazonSSM
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# ssm/events: 2 causes — LabelParameterVersion emits no Parameter Store Change event, and the OpsItem update event omits modified-by/modified-time

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
LabelParameterVersion

## Description
Two net-new causes in the SSM -> EventBridge event surface.

Cause 1 of 2: LabelParameterVersion emits no change event.
AWS: attaching a label to a parameter version, and moving that label to another version, each publish an EventBridge event with `source: 'aws.ssm'`, `detail-type: 'Parameter Store Change'`, `resources: ['arn:<partition>:ssm:<region>:<account>:parameter/<name>']` and a detail of exactly `{operation: 'LabelParameterVersion', name: <parameterName>, type: <parameterType>, label: <label>, fromVersion: <previous version or ''>, toVersion: <new version>}`. Recorded behavior only (the event schema is not in the Smithy model). Fixed keys are the six detail member names and the literal `LabelParameterVersion`/`aws.ssm`/`Parameter Store Change`; the values come from the request and from the parameter's state.
Emulator: PutParameter publishes `Create` and `Update` operations for the same parameter and they arrive on the subscribing queue, but no event whose detail.operation is `LabelParameterVersion` is ever delivered within the 150 s collection window — the queue holds only [(name,'Create'), (name,'Update')] (and for the reserved-prefix check only the two `Create` events).
Why: label movement is how Parameter Store consumers are told to re-read a pinned version. A rule matching `detail-type: Parameter Store Change` fires for writes but never for labels, so label-driven rollouts and the negative case (a rejected reserved-prefix label must emit NO label event, which cannot be distinguished from the emulator's permanent silence) are both unobservable.
Fix: the LabelParameterVersion handler must publish the Parameter Store Change event (with the fromVersion/toVersion/label detail) the same way the Create/Update paths do.
Traces: events__ssm.label-parameter-version-attach-and-move-each-emit-a-label-change-event, events__ssm.label-parameter-version-reserved-prefix-label-rejected-and-emits-no-label-event.

Cause 2 of 2: the OpsItem change event for an update carries no modified-by/modified-time.
AWS: an UpdateOpsItem publishes an OpsCenter change event whose detail names who changed the item and when, in addition to the creation fields: the detail keys are exactly {created-by, created-time, modified-by, modified-time, source, status, ops-item-id, title, ops-item-type, description}. Recorded behavior only; the fixed part is the key set, the values come from the item and the calling principal.
Emulator: the update event's detail holds only ['created-by', 'created-time', 'description', 'ops-item-id', 'ops-item-type', 'priority', 'source', 'status', 'title'] — `modified-by` and `modified-time` are absent, and an unexpected `priority` key is present.
Why: a consumer that routes or audits OpsItem edits by who made them has nothing to key on; an update event is indistinguishable from a create event.
Fix: the OpsItem event emitter for the UpdateOpsItem path — populate modified-by/modified-time and emit the documented key set for an update.
Traces: events__ssm.update-ops-item-event-names-who-modified-it-and-when.

## Evidence
Cause 1: `no first label event arrived; the queue held [('<parameter>', 'Create'), ('<parameter>', 'Update')]`; `no twin label event arrived; the queue held [('<parameterA>', 'Create'), ('<parameterB>', 'Create')]`. Expected an event with detail {operation: 'LabelParameterVersion', name: <parameter>, type: 'String', label: 'stable', fromVersion: '', toVersion: '1'} and, after the move, fromVersion '1' -> toVersion <newest>.
Cause 2: `update detail fields were ['created-by', 'created-time', 'description', 'ops-item-id', 'ops-item-type', 'priority', 'source', 'status', 'title']`; expected exactly {created-by, created-time, modified-by, modified-time, source, status, ops-item-id, title, ops-item-type, description}.

## Steps to Reproduce
Cause 1: events:PutRule with EventPattern {'source': ['aws.ssm'], 'detail-type': ['Parameter Store Change'], 'detail': {'name': [<parameter>]}} targeting an SQS queue; ssm:PutParameter the parameter, then ssm:LabelParameterVersion(Name, ParameterVersion=1, Labels=['stable']), then PutParameter again and move the label to the newest version. AWS delivers a LabelParameterVersion event per call; the emulator delivers only Create/Update.
Cause 2: subscribe the same way to the OpsCenter change events, ssm:CreateOpsItem then ssm:UpdateOpsItem, and compare the update event's detail key set.
