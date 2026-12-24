Issue-Source: trace-sweep-divergence
Issue-Trace: route53-change-batch-id-length-bound
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53-change-batch-id-length-bound route53-hosted-zone-change-batch-id-length-bounds
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|GetHostedZoneChangeBatch|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: route53|GetHostedZoneChangeBatch|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: route53|GetHostedZoneChangeBatch|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 605bab79fa2006255a57bf0bf551c42fad8be581

# route53 GetHostedZoneChangeBatch path-parameter validation names the wrong member and preempts NoSuchHostedZone

> _Note: this issue was identified against the code base at commit `605bab79fa2006255a57bf0bf551c42fad8be581`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetHostedZoneChangeBatch

## Description
Three net-new causes in service route53, all in GetHostedZoneChangeBatch's handling of its two path labels and its feature gate. Each cause is numbered with its own fixture/step; all three must be closed before submitting.

Cause 1 of 3: the over-long ChangeId refusal names 'resourceId' instead of 'changeId'.
AWS: Smithy: GetHostedZoneChangeBatch GET /2013-04-01/hostedzone/{HostedZoneId}/changebatches/{ChangeId}; both labels target ResourceId @length 0..32; errors {FeatureNotEnabled 403, InvalidInput 400, NoSuchChange 404, NoSuchHostedZone 404}. A ChangeId longer than 32 characters is refused 400 InvalidInput "1 validation error detected: Value '<value>' at 'changeId' failed to satisfy constraint: Member must have length less than or equal to 32" — the member named is the INPUT member that failed, not the shape it targets. Fixed text apart from <value>.
Emulator: the same sentence naming 'resourceId' — the shape name — so every label that targets ResourceId reports the same member.
Why: the member name is the only part of the refusal that tells a caller WHICH of the two path parameters was wrong; with both reported as 'resourceId' a client cannot tell a bad zone id from a bad change id. This is the same defect class as open issue 20261213T030807Z-route53-listtrafficpolicies-length-bound-refusal-names-the-wrong.md, which covers ListTrafficPolicies and carries no replay key for this step.
Fix: the input-validation stage's member naming for httpLabel members (it must use the member name, not the target shape name).
Traces: route53-change-batch-id-length-bound#task#6 (cluster also covers route53-hosted-zone-change-batch-id-length-bounds#task#4).

Cause 2 of 3: a 33-character ChangeId is refused before the hosted zone is resolved, so NoSuchHostedZone never fires.
AWS: with a hosted zone id that does not exist (32 characters, within the facet) and an over-long ChangeId, Route 53 answers 404 NoSuchHostedZone 'No hosted zone found with ID: <zone id>' — the zone lookup is evaluated first and its not-found refusal wins.
Emulator: 400 InvalidInput naming the change id's length instead, so the status class (400 vs 404) and the error code (InvalidInput vs NoSuchHostedZone) are both wrong.
Why: a client branching on 404 NoSuchHostedZone (create-if-missing, or 'this zone was deleted') takes the wrong branch and reports a validation bug in its own request instead of a missing zone.
Fix: the GetHostedZoneChangeBatch handler's validation order — resolve HostedZoneId and raise NoSuchHostedZone before validating the ChangeId facet.
Traces: route53-hosted-zone-change-batch-id-length-bounds#task#3.

Cause 3 of 3: the FeatureNotEnabled message is emulator-authored and interpolates the zone id.
AWS: Smithy: FeatureNotEnabled is a client error with httpError 403 and a single message member. On a zone whose tier does not include Change History the read is refused 403 FeatureNotEnabled with the fixed sentence 'Change History is not enabled for the specified hosted zone.' — nothing is interpolated.
Emulator: 403 FeatureNotEnabled 'Change History is not turned on for hosted zone <zone id>: move the hosted zone to a tier that includes it' — different fixed text plus a per-request value where AWS interpolates none.
Why: this is the message clients match to distinguish 'the feature is off' from other 403s; the different sentence breaks that match and the zone id leaks state into a constant message. Open issue 20261216T221208Z-route53-10-net-new-causes-createhostedzone-ignores-hostedzonetier.md reports this wording from the behavioral suite but carries no wire replay key for this step, so it is net-new and unowned here.
Fix: the shared FeatureNotEnabled refusal construction used by GetHostedZoneChangeBatch, ListHostedZoneChangeBatches and ListResourceRecordSetChanges.
Traces: route53-hosted-zone-change-batch-id-length-bounds#task#5.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (780/894 steps passed, bootstrap_signal=false, 58 divergence clusters).

Cause 1 — route53-change-batch-id-length-bound#task#6, GetHostedZoneChangeBatch, 400/400: expected "1 validation error detected: Value 'C77777777777777777777777777777777' at 'changeId' failed to satisfy constraint: Member must have length less than or equal to 32", got the identical sentence with 'resourceId' in place of 'changeId' (affected_count 2).
Cause 2 — route53-hosted-zone-change-batch-id-length-bounds#task#3, GetHostedZoneChangeBatch, expected 404 / actual 400: Error.Code expected 'NoSuchHostedZone', got 'InvalidInput'; Error.Message expected 'No hosted zone found with ID: ZQ7RN2XK4WT9VB3MD8HF6YC1PJ5LG0SA', got "1 validation error detected: Value 'C4HV9TQ2MX7KD1RB6NW3PF8JZ5YG0LSUA' at 'resourceId' failed to satisfy constraint: Member must have length less than or equal to 32".
Cause 3 — route53-hosted-zone-change-batch-id-length-bounds#task#5, GetHostedZoneChangeBatch, 403/403 (code FeatureNotEnabled correct): expected message 'Change History is not enabled for the specified hosted zone.', got 'Change History is not turned on for hosted zone Z43Y0JAVSPUF78U: move the hosted zone to a tier that includes it'.

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): GetHostedZoneChangeBatch GET /2013-04-01/hostedzone/{HostedZoneId}/changebatches/{ChangeId}, HostedZoneId and ChangeId both -> ResourceId @length 0..32 @httpLabel @required, errors {FeatureNotEnabled 403, InvalidInput 400, NoSuchChange 404, NoSuchHostedZone 404}.

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: fixture route53-change-batch-id-length-bound, step task#6 — GET /2013-04-01/hostedzone/<existing zone>/changebatches/<33-character id>; the refusal must name 'changeId'.
4. Cause 2: fixture route53-hosted-zone-change-batch-id-length-bounds, step task#3 — same call with a 32-character hosted zone id that does not exist AND a 33-character change id; expect 404 NoSuchHostedZone 'No hosted zone found with ID: <zone id>'.
5. Cause 3: fixture route53-hosted-zone-change-batch-id-length-bounds, step task#5 — the same read on a zone whose tier does not include Change History; expect 403 FeatureNotEnabled with exactly 'Change History is not enabled for the specified hosted zone.'
