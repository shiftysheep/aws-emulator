Issue-Source: trace-sweep-divergence
Issue-Trace: route53-record-routing-policy-change-batch-refusals
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53-record-routing-policy-change-batch-refusals
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|ChangeResourceRecordSets|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 31d897935fe7921931d7539c4bc45a890f3852d7

# route53 ChangeResourceRecordSets refuses a health-check-less primary failover record with the wrong InvalidChangeBatch sentence

> _Note: this issue was identified against the code base at commit `31d897935fe7921931d7539c4bc45a890f3852d7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ChangeResourceRecordSets

## Description
One net-new cause in service route53. The change-batch validator rejects a non-alias PRIMARY failover record with no associated health check — the right decision and the right status and error class — but words the refusal with its own sentence instead of the sentence AWS uses for that error class.

Cause 1 of 1: the InvalidChangeBatch message for a primary failover record without a health check.
AWS: Smithy (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): ChangeResourceRecordSets POST /2013-04-01/hostedzone/{HostedZoneId}/rrset, code 200, errors include InvalidChangeBatch (client, httpError 400, defaulted) whose members are `messages` (list of ErrorMessage) and `message`; the doc states the exception "contains a list of messages ... Each error message indicates one error in the change batch". Recorded behavior: the 400 refusal serves ErrorResponse.Error.Message as the bracketed rendering of that messages list, with one entry reading exactly `A non-alias primary ResourceRecordSet must have an associated health check. No changes made.` — the whole sentence is FIXED text for this error class: it names neither the record, nor its type, nor its SetIdentifier, and has no variable parts drawn from the request or from state. The outer `[` `]` are the list rendering, and additional entries appear only when the batch holds additional errors.
Emulator: the same request is refused 400 with the same error class but the message `[RRSet with DNS name <record name>, type <type>, SetIdentifier <set id> cannot be a primary without EvaluateTargetHealth set to true or an associated health check as a secondary would never be returned.]` — a differently worded sentence that interpolates the record's name, type and SetIdentifier from the request and states an EvaluateTargetHealth condition AWS does not mention for this class.
Why: the message is part of the refusal contract. A client that matches the message to classify a change-batch failure (the only way to attribute a single failure inside a multi-change batch, since the code is the generic InvalidChangeBatch for every batch error) never matches, so it cannot tell "primary without health check" from any other batch rejection; and the substituted sentence sends an operator to EvaluateTargetHealth on a non-alias record where that member does not apply.
Fix: the ChangeResourceRecordSets change-batch validator's failover/health-check rule — emit AWS's fixed sentence for this error class into the InvalidChangeBatch messages list, with no request-derived interpolation.
Traces: route53-record-routing-policy-change-batch-refusals#task#4 (cluster also covers #task#6 and #task#8 of the same fixture).

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: emulator_up=true, bootstrap_signal=false, 133 fixtures replayed, 894 steps total / 842 passed / 45 mismatched / 7 blocked, score 94.2%, 18 divergence clusters.

route53-record-routing-policy-change-batch-refusals#task#4, ChangeResourceRecordSets, expected 400 / actual 400, verdict mismatch, owned_by: [], stub_path: "", divergence_key `service=route53|ChangeResourceRecordSets|status=400->400|keys=$.ErrorResponse.Error.Message`:
  $.ErrorResponse.Error.Message: value_mismatch
    expected: '[A non-alias primary ResourceRecordSet must have an associated health check. No changes made.]'
    actual:   '[RRSet with DNS name fo.sim2real-probe-r53pol-1a1af11d.test., type A, SetIdentifier fo-primary cannot be a primary without EvaluateTargetHealth set to true or an associated health check as a secondary would never be returned.]'
  affected_count 3: route53-record-routing-policy-change-batch-refusals#task#4, #task#6, #task#8.

The DNS name, type and SetIdentifier in the actual message are values this fixture's request supplied; the expected message has no such variable parts — its text is fixed in full for this error class, which is the requirement. The HTTP status (400) and the error class (InvalidChangeBatch) already match.

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): ChangeResourceRecordSets http {POST /2013-04-01/hostedzone/{HostedZoneId}/rrset, code 200}; errors InvalidChangeBatch (client, httpError 400, defaulted), InvalidInput (400), NoSuchHealthCheck (404), NoSuchHostedZone (404), PriorRequestNotComplete (400); InvalidChangeBatch {messages -> ErrorMessages (list), message -> ErrorMessage}.

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Fixture route53-record-routing-policy-change-batch-refusals, step task#4 — submit a change batch that UPSERTs a non-alias PRIMARY failover record with no HealthCheckId.
4. The 400 InvalidChangeBatch body must serve ErrorResponse.Error.Message as '[A non-alias primary ResourceRecordSet must have an associated health check. No changes made.]' — the full sentence fixed, with no record name, type or SetIdentifier interpolated and no EvaluateTargetHealth clause.
5. Re-replay the fixture and confirm task#4, task#6 and task#8 all report no message divergence.
