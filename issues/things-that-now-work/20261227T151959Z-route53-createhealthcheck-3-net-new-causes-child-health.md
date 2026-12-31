Issue-Source: trace-sweep-divergence
Issue-Trace: route53-create-health-check-alarm-and-calculated-child-references-rejected
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53-create-health-check-alarm-and-calculated-child-references-rejected
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|CreateHealthCheck|4xx->2xx|$.ErrorResponse
Issue-Key: route53|CreateHealthCheck|4xx->2xx|status
Issue-Key: route53|CreateHealthCheck|2xx->4xx|$.CreateHealthCheckResponse
Issue-Key: route53|CreateHealthCheck|2xx->4xx|$headers.location
Issue-Key: route53|CreateHealthCheck|2xx->4xx|status
Issue-Key: route53|CreateHealthCheck|2xx->2xx|$.CreateHealthCheckResponse.HealthCheck.CloudWatchAlarmConfiguration.Threshold
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: acde3ee3f3a2984b24b44af0dcb6062f319a8618

# route53 CreateHealthCheck: 3 net-new causes — child health check IDs are never validated, a refused create consumes its CallerReference, and Threshold loses its double form

> _Note: this issue was identified against the code base at commit `acde3ee3f3a2984b24b44af0dcb6062f319a8618`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHealthCheck

## Description
Three distinct defects in the route53 CreateHealthCheck path, all observed in one replayed fixture. A fixer must close ALL THREE before submitting.

Cause 1 of 3: a CALCULATED health check naming child health check IDs that do not exist is created instead of refused.
  AWS: Smithy — CreateHealthCheck POST /2013-04-01/healthcheck, success code 201, errors InvalidInput (400), HealthCheckAlreadyExists (409), TooManyHealthChecks (400). HealthCheckConfig.ChildHealthChecks is a ChildHealthCheckList (length 0..256) documented as '(CALCULATED Health Checks Only) ... one ChildHealthCheck element for each health check that you want to associate with a CALCULATED health check'. The model does not state the referential rule, so for the refusal itself: recorded behavior only — AWS answers HTTP 400 with ErrorResponse.Error.Type 'Sender', Code 'InvalidInput' and Message 'Invalid parameter : Child health check IDs do not exist or are deleted: <ids>'. In that message 'Invalid parameter : Child health check IDs do not exist or are deleted: ' is fixed text and the trailing part is the list of the request's unresolvable ChildHealthCheck ids (in the recording, one id); the recorded id is a value from the request, not part of the template.
  Emulator: answers HTTP 201 and creates the health check. The whole ErrorResponse body is absent (replay: 'status: expected 400, got 201' and '$.ErrorResponse: missing').
  Why: a client that depends on Route 53 rejecting a dangling child reference gets a CALCULATED health check wired to ids that resolve to nothing, so failover computed from that health check is silently meaningless, and the client never sees the InvalidInput it handles.
  Fix: CreateHealthCheck's validation — resolve every HealthCheckConfig.ChildHealthChecks entry against health-check state before the handler commits, and raise InvalidInput with the message above when any id is unknown or deleted.
  Traces: route53-create-health-check-alarm-and-calculated-child-references-rejected#task#6.

Cause 2 of 3: a legitimate CALCULATED create is refused 409 HealthCheckAlreadyExists where AWS creates it 201.
  AWS: Smithy — HealthCheckAlreadyExists (409) is documented as returned only when the request reuses an existing health check's CallerReference with one or more differing values, or reuses the CallerReference of a health check that was created and later deleted. A CreateHealthCheck call that AWS REFUSED never created a health check, so its CallerReference was never consumed and a later create with that CallerReference succeeds: recorded behavior only — AWS answers 201 with CreateHealthCheckResponse.HealthCheck carrying the request's CallerReference, HealthCheckConfig.Type CALCULATED, HealthThreshold, the ChildHealthChecks given, HealthCheckVersion 1, plus a Location header.
  Emulator: answers HTTP 409; CreateHealthCheckResponse and the Location header are both missing (replay: 'status: expected 201, got 409').
  Why: a client that retries a rejected create with a corrected configuration under the same caller reference — the normal idempotency idiom — can never create the health check at all; the operation is permanently blocked by a record AWS never wrote.
  Fix: CreateHealthCheck's handler/state — a create that fails validation must leave no trace in health-check state, so the CallerReference index registers only committed health checks. Hypothesis: this is downstream of Cause 1 (the emulator registered the health check and its caller reference at the step it should have refused); it must still be re-replayed and confirmed, not assumed closed.
  Traces: route53-create-health-check-alarm-and-calculated-child-references-rejected#task#7.

Cause 3 of 3: CloudWatchAlarmConfiguration.Threshold is serialized as an integer, dropping its double form.
  AWS: Smithy — CloudWatchAlarmConfiguration.Threshold targets Threshold, type double, required. Route 53's XML rendering of a double keeps a fractional part, so a threshold of one is serialized '1.0'.
  Emulator: renders $.CreateHealthCheckResponse.HealthCheck.CloudWatchAlarmConfiguration.Threshold as '1' (replay: value_mismatch, expected '1.0', got '1').
  Why: a client whose XML/double binding is strict, or which compares the echoed configuration against what it sent, sees a different lexical value for a modeled double; byte-comparing or schema-validating consumers of the alarm configuration diverge from AWS.
  Fix: the CreateHealthCheck response serializer — emit members modeled as double in double lexical form rather than formatting them as integers when they happen to be whole.
  Traces: route53-create-health-check-alarm-and-calculated-child-references-rejected#task#4.

No open issue covers any of these three: the open route53 issues touching health checks concern CloudFormation health-check updates (20261222T012117Z-cloudformation-route53-a-stack-update-that-changes-a.md) and DeleteHealthCheckSource (20261227T035058Z-route53-deletehealthchecksource-on-a-source-still-being-created.md).

## Evidence
Fixture route53-create-health-check-alarm-and-calculated-child-references-rejected, replayed against the emulator (score 97.1%, 25 mismatched steps):

- task#6 (Cause 1) expected 400 with body {'Error': {'Type': 'Sender', 'Code': 'InvalidInput', 'Message': 'Invalid parameter : Child health check IDs do not exist or are deleted: <child-id>'}, 'RequestId': <shaped>}; actual 201 with no ErrorResponse element at all.
- task#7 (Cause 2) expected 201 with CreateHealthCheckResponse.HealthCheck {Id: <shaped>, CallerReference: <request's caller reference>, HealthCheckConfig: {Type: CALCULATED, Inverted: false, Disabled: false, HealthThreshold: 1, ChildHealthChecks: {ChildHealthCheck: <existing child id>}}, HealthCheckVersion: 1} and a Location header; actual 409 with neither the response element nor the Location header.
- task#4 (Cause 3) expected $.CreateHealthCheckResponse.HealthCheck.CloudWatchAlarmConfiguration.Threshold = '1.0'; actual '1' (status 201 matched on both sides).

Model evidence: Smithy CreateHealthCheck errors = InvalidInput(400) | HealthCheckAlreadyExists(409) | TooManyHealthChecks(400); CloudWatchAlarmConfiguration.Threshold target Threshold type=double required; HealthCheckConfig.ChildHealthChecks target ChildHealthCheckList length 0..256; HealthCheckAlreadyExists documentation enumerates the only two conditions that produce 409.

## Resolution evidence (added when this was fixed)

Replayed step by step while instrumenting the handler, the recorded fixture turned out to be narrower than the report's summary of it:

- task#5 creates a CALCULATED health check whose child is the health check created at task#4, and is served 201.
- task#6 is the step this issue is bound to. The child health check id its request names is the id of the health check task#5 created — a health check the account HOLDS, and one that is itself CALCULATED — and AWS answers it 400 InvalidInput 'Invalid parameter : Child health check IDs do not exist or are deleted: <that id>'. So the referential rule the recording shows is not only "the account holds an id": a child reference resolves over the health checks whose health Route 53 OBSERVES (an endpoint, an alarm, a routing control), and a CALCULATED health check is not one of them.
- task#7 then creates the health check under the same CallerReference task#6 used, naming a child the account can add up, and is served 201 with a Location header — which is cause 2, downstream of cause 1 as the report hypothesised.

With the three causes closed, every one of the fixture's 12 steps replays clean.

## Steps to Reproduce
1. Replay fixture route53-create-health-check-alarm-and-calculated-child-references-rejected against the emulator.
2. Cause 1: at task#6, POST /2013-04-01/healthcheck with HealthCheckConfig.Type=CALCULATED and a ChildHealthChecks entry naming a health-check id that was never created (or was deleted). Expect 400 InvalidInput 'Invalid parameter : Child health check IDs do not exist or are deleted: <that id>'; the emulator answers 201 and creates it.
3. Cause 2: at task#7, POST /2013-04-01/healthcheck again with the same CallerReference used by the step above and a ChildHealthChecks entry naming a health check that DOES exist. Expect 201 with the new health check and a Location header; the emulator answers 409.
4. Cause 3: at task#4, create a CLOUDWATCH_METRIC health check whose alarm has a whole-numbered threshold and read CreateHealthCheckResponse.HealthCheck.CloudWatchAlarmConfiguration.Threshold. Expect '1.0'; the emulator serves '1'.
