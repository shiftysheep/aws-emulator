Issue-Source: trace-sweep-divergence
Issue-Trace: iot-create-command-length-edges
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-create-command-length-edges iot-create-command-pattern-edges iot-delete-command-id-length-edge iot-cancel-job-reason-code-length-bound iot-topic-rule-destination-http-lifecycle
Issue-Shape-Id: com.amazonaws.iot#AWSIotService
Issue-Key: iot|GetCommand|2xx->2xx|$.namespace
Issue-Key: iot|DescribeJob|2xx->2xx|$.job.jobProcessDetails.numberOfQueuedThings
Issue-Key: iot|DescribeJob|2xx->2xx|$.job.jobProcessDetails.numberOfCanceledThings
Issue-Key: iot|GetTopicRuleDestination|2xx->2xx|$.topicRuleDestination.statusReason
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService
Issue-Commit: d20d75a97716a8fdab75f33e5fa7bb1db3da4582

# iot read responses diverge: GetCommand omits namespace, job counters prepopulated

> _Note: this issue was identified against the code base at commit `d20d75a97716a8fdab75f33e5fa7bb1db3da4582`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCommand

## Description
FOUR distinct net-new causes in iot SUCCESS responses (all HTTP 200, so no error path is involved): a modeled output member is omitted, two job-progress counters are populated when AWS reports zero, and a status explanation is emulator-authored. ALL FOUR must be closed before this issue is submitted. Service identity: Smithy services/service-com-amazonaws-iot-awsiotservice/smithy-model/com-amazonaws-iot-awsiotservice.json, AWSIotService, protocol restJson1.

=== Cause 1 of 4: GetCommand omits the namespace member ===
AWS: Smithy GetCommand (GET /commands/{commandId}) output member namespace -> CommandNamespace, an enum whose values are [AWS-IoT, AWS-IoT-FleetWise]. A command created without an explicit namespace is created in AWS-IoT, and GetCommand reports that: the member is present with the value AWS-IoT. The value is not a per-run datum — it is the enum member the command belongs to.
Emulator: returns 200 with the namespace member absent from the body entirely.
Why: namespace selects which command plane a command lives in (core IoT vs. FleetWise), so a client reading a command back cannot tell which plane it is in; typed SDKs surface the member as unset/None, and any code branching on it takes the wrong path. An absent member is also not the same as an empty one — AWS always emits it here.
Fix: the GetCommand serializer/handler must emit namespace, defaulting a command created without one to AWS-IoT, and CreateCommand must record the namespace it assigned in state.
Traces: iot-create-command-length-edges#task#2 (representative; cluster also covers iot-create-command-pattern-edges#task#2 and iot-delete-command-id-length-edge#task#6).

=== Cause 2 of 4: DescribeJob reports numberOfQueuedThings=1 where AWS reports 0 for a freshly created job ===
AWS: Smithy DescribeJob output job -> Job, whose jobProcessDetails -> JobProcessDetails has numberOfQueuedThings documented as "The number of things that are awaiting execution of the job". Recorded behavior: immediately after CreateJob with a thing target, AWS reports numberOfQueuedThings 0 — the counter tracks executions the service has actually rolled out, and no execution has been queued yet at this point in the job's life.
Emulator: reports numberOfQueuedThings 1, counting the job's TARGETS at creation time rather than its queued executions.
Why: callers poll jobProcessDetails to decide when a rollout has begun and when it is complete; a counter that is non-zero before anything is queued makes a job look already in flight, and the sum of the per-state counters no longer reconciles with the job's actual executions.
Fix: the job state must derive jobProcessDetails from the job's execution records, not from its target list; the DescribeJob handler must report 0 for states no execution is in.
Traces: iot-cancel-job-reason-code-length-bound#task#4.

=== Cause 3 of 4: DescribeJob reports numberOfCanceledThings=1 after CancelJob where AWS reports 0 ===
AWS: JobProcessDetails.numberOfCanceledThings is documented as "The number of things that cancelled the job". Recorded behavior: after CancelJob on the same job, AWS reports numberOfCanceledThings 0 — cancelling the JOB does not retroactively mark target things as having cancelled their executions.
Emulator: reports numberOfCanceledThings 1, moving the target it had miscounted as queued into the canceled bucket.
Why: a caller that treats numberOfCanceledThings as the number of devices that actually abandoned the job over-reports device-side cancellations for every job cancelled before rollout. Filed separately from Cause 2 because it is a distinct member on a distinct step and must be re-replayed on its own: correcting the queued counter alone does not fix the cancel transition.
Fix: the CancelJob transition in the job state must not reclassify un-rolled-out targets as canceled executions; the counters must stay derived from real execution records.
Traces: iot-cancel-job-reason-code-length-bound#task#6.

=== Cause 4 of 4: GetTopicRuleDestination returns an emulator-authored statusReason ===
AWS: Smithy GetTopicRuleDestination (GET /destinations/{arn+}) output topicRuleDestination -> TopicRuleDestination, whose statusReason member is documented as "Additional details or reason why the topic rule destination is in the current status". Recorded behavior only: for an HTTP destination awaiting confirmation (status IN_PROGRESS) AWS returns a statusReason of its own wording, and the fixture asserts that value's shape; the emulator's value fails that assertion.
Emulator: returns the literal sentence "Awaiting confirmation. The confirmation message has not been sent to the destination endpoint yet." — fixed emulator text, not AWS's, and it additionally asserts that no confirmation message has been sent, which is a claim about the emulator's own unimplemented confirmation delivery rather than a description of the destination's status.
Why: statusReason is the field an operator reads to find out why a destination is not ENABLED; emulator-authored prose sends them looking for a delivery failure that is not the real cause, and any client matching AWS's wording does not recognise it. Open issue 20261029T175031Z-iot-cfn-deployed-aws-iot-topicrule-is-not.md touches the HTTP topic-rule destination lifecycle but does not cover this member and carries no replay key for this cluster, which the replay reports as unowned.
Fix: the GetTopicRuleDestination serializer must report the destination's status explanation as the service words it for an unconfirmed HTTP destination, taken from the destination record in state, instead of a hardcoded sentence about the emulator's own confirmation machinery.
Traces: iot-topic-rule-destination-http-lifecycle#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 252 fixtures, 1558 steps, 1412 passed, 146 mismatched, 44 divergence clusters, score 90.6%. All four clusters are verdict=mismatch, HTTP 200 on both sides, stub_path empty, owned_by empty.

Cause 1 — iot-create-command-length-edges#task#2, GetCommand, expected 200 / actual 200, key $.namespace:
  $.namespace: missing (expected 'AWS-IoT', got None)
  cluster also covers iot-create-command-pattern-edges#task#2 and iot-delete-command-id-length-edge#task#6 (3 steps).

Cause 2 — iot-cancel-job-reason-code-length-bound#task#4, DescribeJob, 200 vs 200:
  $.job.jobProcessDetails.numberOfQueuedThings: value_mismatch (expected 0, got 1)

Cause 3 — iot-cancel-job-reason-code-length-bound#task#6, DescribeJob, 200 vs 200 (same fixture, after the CancelJob at task#5):
  $.job.jobProcessDetails.numberOfCanceledThings: value_mismatch (expected 0, got 1)

Cause 4 — iot-topic-rule-destination-http-lifecycle#task#2, GetTopicRuleDestination, 200 vs 200:
  $.topicRuleDestination.statusReason: value_mismatch (expected '<shaped-not-asserted>', i.e. the recording's own statusReason value, whose shape the fixture asserts; got 'Awaiting confirmation. The confirmation message has not been sent to the destination endpoint yet.')

## Steps to Reproduce
All against the emulator's data listener with any sigv4 credentials; replay the named fixture/step to confirm. Every response below is HTTP 200 — compare the body.

Cause 1: iot.create_command(commandId=<valid id>, ...) with no namespace argument, then iot.get_command(commandId=<that id>) -> the response has no 'namespace' key; AWS returns namespace='AWS-IoT'.
Cause 2: iot.create_thing(thingName=<t>); iot.create_job(jobId=<j>, targets=[<thing arn>], document=<any>); then iot.describe_job(jobId=<j>) -> job.jobProcessDetails.numberOfQueuedThings is 1; AWS reports 0.
Cause 3: continue from Cause 2 with iot.cancel_job(jobId=<j>, reasonCode=<any>), then iot.describe_job(jobId=<j>) -> job.jobProcessDetails.numberOfCanceledThings is 1; AWS reports 0.
Cause 4: iot.create_topic_rule_destination(destinationConfiguration={'httpUrlConfiguration': {'confirmationUrl': <url>}}), then iot.get_topic_rule_destination(arn=<returned arn>) -> topicRuleDestination.statusReason is the hardcoded 'Awaiting confirmation. The confirmation message has not been sent to the destination endpoint yet.'
