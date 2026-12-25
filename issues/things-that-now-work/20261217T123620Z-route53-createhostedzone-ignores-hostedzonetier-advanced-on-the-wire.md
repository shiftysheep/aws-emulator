Issue-Source: trace-sweep-divergence
Issue-Trace: record-change-list-record-name-length-bound
Issue-Step: setup#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: record-change-list-record-name-length-bound record-change-list-submitted-time-pattern-bounds route53-advanced-zone-change-history-batch-and-record-changes route53-change-batch-id-length-bound route53-record-change-list-unissued-page-token-refused
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Config.HostedZoneTier
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features.ChangeHistory.RetentionStartsAt
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features.ChangeHistory.Status
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Config.HostedZoneTier
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.ChangeHistory.RetentionStartsAt
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.ChangeHistory.Status
Issue-Key: route53|ListHostedZoneChangeBatches|2xx->4xx|$
Issue-Key: route53|ListHostedZoneChangeBatches|2xx->4xx|$.ListHostedZoneChangeBatchesResponse
Issue-Key: route53|ListHostedZoneChangeBatches|2xx->4xx|status
Issue-Key: route53|GetHostedZoneChangeBatch|2xx->4xx|$.GetHostedZoneChangeBatchResponse
Issue-Key: route53|GetHostedZoneChangeBatch|2xx->4xx|status
Issue-Key: route53|ListResourceRecordSetChanges|2xx->4xx|$
Issue-Key: route53|ListResourceRecordSetChanges|2xx->4xx|$.ListResourceRecordSetChangesResponse
Issue-Key: route53|ListResourceRecordSetChanges|2xx->4xx|status
Issue-Key: route53|ListResourceRecordSetChanges|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: route53|ListResourceRecordSetChanges|4xx->4xx|status
Issue-Related: 20261217T123620Z-route53-gethostedzonechangebatch-path-parameter-validation-names-the-wrong.md
Issue-Related: 20261217T123620Z-route53-refusal-messages-are-emulator-authored-and-diverge.md
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 605bab79fa2006255a57bf0bf551c42fad8be581

# route53 CreateHostedZone ignores HostedZoneTier=ADVANCED on the wire, so every change-history read is refused 403

> _Note: this issue was identified against the code base at commit `605bab79fa2006255a57bf0bf551c42fad8be581`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHostedZone

## Description
Nine net-new causes in service route53, one root fault and the reads it strands: a CreateHostedZone that names HostedZoneConfig.HostedZoneTier=ADVANCED is created STANDARD, the change-history feature is never materialised, and every tier-gated read on the zone is then refused 403 FeatureNotEnabled. Open issue 20261216T221208Z-route53-10-net-new-causes-createhostedzone-ignores-hostedzonetier.md reports the same root fault from the BEHAVIORAL suite, but it carries no wire replay key for any of these fixture steps, so all nine are net-new here and must be re-replayed against this corpus to confirm a fix. Each cause is numbered with its own fixture/step; all nine must be closed before submitting.

Cause 1 of 9: CreateHostedZone drops the requested tier and seeds no change-history feature state.
AWS: Smithy: CreateHostedZone POST /2013-04-01/hostedzone code 201 with HostedZoneConfig.HostedZoneTier -> HostedZoneTier enum, documented 'ADVANCED is a tier that includes Change History ... Route 53 always returns this value'. A create naming ADVANCED answers 201 with Config.HostedZoneTier=ADVANCED, Features.ChangeHistory.Status=ENABLED and a Features.ChangeHistory.RetentionStartsAt timestamp (the timestamp's value is per-run; its presence is not).
Emulator: 201 with Config.HostedZoneTier='STANDARD', Features.ChangeHistory.Status='DISABLED' and no RetentionStartsAt member at all.
Why: the caller is told the zone is on a tier it is not on, and every feature the tier pays for is unavailable for the life of the zone.
Fix: the CreateHostedZone handler's state construction — store the requested HostedZoneTier on the zone and derive the feature set (ChangeHistory status and retention start) from it.
Traces: record-change-list-record-name-length-bound#setup#1 (cluster also covers record-change-list-submitted-time-pattern-bounds#setup#1 and route53-advanced-zone-change-history-batch-and-record-changes#task#1).

Cause 2 of 9: the same drop on another fixture's create, where only the tier is asserted.
AWS: as cause 1 — Config.HostedZoneTier must echo ADVANCED.
Emulator: 'STANDARD'.
Why: as cause 1.
Fix: as cause 1.
Traces: route53-change-batch-id-length-bound#setup#1.

Cause 3 of 9: GetHostedZone reports the downgraded tier and feature state back.
AWS: GetHostedZone on an ADVANCED zone returns Config.HostedZoneTier=ADVANCED, Features.ChangeHistory.Status=ENABLED and RetentionStartsAt.
Emulator: 'STANDARD' / 'DISABLED' / member absent.
Why: a client that reads the zone back to confirm its tier (the documented way to verify the create) is told the request did not take effect.
Fix: the hosted-zone read path, over the state cause 1 must store.
Traces: route53-advanced-zone-change-history-batch-and-record-changes#task#3.

Cause 4 of 9: ListHostedZoneChangeBatches is refused instead of listing the zone's change batches.
AWS: on an ADVANCED zone the call answers 200 with a ChangeBatchSummaries list holding one summary per submitted change batch (the CreateHostedZone batch with ChangeCount 0 and each ChangeResourceRecordSets batch with its Comment and ChangeCount).
Emulator: 403 FeatureNotEnabled 'Change History is not turned on for hosted zone <id>: move the hosted zone to a tier that includes it'; the graded poll never reaches 200 after 30 attempts.
Why: the whole change-history surface is unreachable on a zone AWS would have created with it enabled.
Fix: downstream of cause 1 (the feature gate reads the zone's stored tier).
Traces: route53-advanced-zone-change-history-batch-and-record-changes#task#6.

Cause 5 of 9: GetHostedZoneChangeBatch is refused instead of returning the batch.
AWS: 200 with ChangeBatchSummary (ChangeId, Operation, SubmittedAt, SubmittedBy, RequestId, Comment, ChangeCount) and the ChangeBatch itself.
Emulator: 403 FeatureNotEnabled.
Why: as cause 4.
Fix: downstream of cause 1.
Traces: route53-advanced-zone-change-history-batch-and-record-changes#task#7 (cluster also covers route53-change-batch-id-length-bound#task#4).

Cause 6 of 9: a change id that is not in the zone's retained history answers 403 instead of 404 NoSuchChange.
AWS: Smithy: GetHostedZoneChangeBatch errors {FeatureNotEnabled 403, InvalidInput 400, NoSuchChange 404, NoSuchHostedZone 404}. On an ADVANCED zone an unknown change id is refused 404 NoSuchChange with "The specified change is not in this hosted zone's retained change history."
Emulator: 403 FeatureNotEnabled with the tier sentence — wrong status, wrong code, wrong message.
Why: a client distinguishing 'no such change' from 'feature off' cannot; the not-found branch of its error handling never runs.
Fix: downstream of cause 1, plus the NoSuchChange refusal construction and message.
Traces: route53-advanced-zone-change-history-batch-and-record-changes#task#8 (cluster also covers route53-change-batch-id-length-bound#task#5).

Cause 7 of 9: ListResourceRecordSetChanges is refused instead of listing the zone's record changes.
AWS: 200 with a ResourceRecordSetChanges list, one entry per record change (ChangeId, Operation, SubmittedAt, SubmittedBy, RequestId, Action and the ResourceRecordSet as the zone lists it).
Emulator: 403 FeatureNotEnabled; the graded poll never reaches 200 after 30 attempts.
Why: as cause 4.
Fix: downstream of cause 1.
Traces: route53-advanced-zone-change-history-batch-and-record-changes#task#9 (cluster also covers that fixture's task#11).

Cause 8 of 9: an invalid RecordName on ListResourceRecordSetChanges is answered by the feature gate instead of input validation.
AWS: Smithy: ListResourceRecordSetChanges RecordName -> DNSName @length 0..1024, errors {FeatureNotEnabled 403, InvalidInput 400, InvalidPaginationToken 400, NoSuchHostedZone 404}. A RecordName that is not a valid DNS name is refused 400 InvalidInput 'RecordName <name> is not a valid DNS name.' — fixed text with the submitted name interpolated.
Emulator: 403 FeatureNotEnabled with the tier sentence — the request is never validated because the gate fires first (and fires wrongly, per cause 1).
Why: a caller sending a malformed name gets no diagnosis of its own input; and once cause 1 is fixed the validation must still be ordered before the read.
Fix: downstream of cause 1, plus ListResourceRecordSetChanges' RecordName DNS-name validation.
Traces: record-change-list-record-name-length-bound#task#3 (cluster also covers route53-record-change-list-unissued-page-token-refused#task#3 and #task#4).

Cause 9 of 9: a well-formed ListResourceRecordSetChanges that AWS answers with an empty list is refused 403.
AWS: 200 with an empty ResourceRecordSetChanges element.
Emulator: 403 FeatureNotEnabled.
Why: as cause 4; the empty-result shape a paging client depends on is never served.
Fix: downstream of cause 1.
Traces: record-change-list-record-name-length-bound#task#4 (cluster also covers record-change-list-submitted-time-pattern-bounds#task#3 and #task#5 and route53-record-change-list-unissued-page-token-refused#task#2).

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (780/894 steps passed, bootstrap_signal=false, 58 divergence clusters).

Cause 1 — record-change-list-record-name-length-bound#setup#1, CreateHostedZone, 201/201: $.CreateHostedZoneResponse.HostedZone.Config.HostedZoneTier expected 'ADVANCED', got 'STANDARD'; Features.ChangeHistory.Status expected 'ENABLED', got 'DISABLED'; Features.ChangeHistory.RetentionStartsAt expected present (<shaped-not-asserted>), got None (affected_count 3).
Cause 2 — route53-change-batch-id-length-bound#setup#1, CreateHostedZone, 201/201: Config.HostedZoneTier expected 'ADVANCED', got 'STANDARD'.
Cause 3 — route53-advanced-zone-change-history-batch-and-record-changes#task#3, GetHostedZone, 200/200: same three members diverge.
Cause 4 — route53-advanced-zone-change-history-batch-and-record-changes#task#6, ListHostedZoneChangeBatches, expected 200 / actual 403: body replaced by {'ErrorResponse': {'Error': {'Type': 'Sender', 'Code': 'FeatureNotEnabled', 'Message': 'Change History is not turned on for hosted zone Z2W5788RBD99A87: move the hosted zone to a tier that includes it'}}}; expected ChangeBatchSummaries with the CreateHostedZone batch (ChangeCount 0) and the ChangeResourceRecordSets batch (Comment 'add the app address', ChangeCount 1). Poll gave up after 30 attempts.
Cause 5 — route53-advanced-zone-change-history-batch-and-record-changes#task#7, GetHostedZoneChangeBatch, expected 200 / actual 403 (affected_count 2).
Cause 6 — route53-advanced-zone-change-history-batch-and-record-changes#task#8, GetHostedZoneChangeBatch, expected 404 / actual 403: Code expected 'NoSuchChange', got 'FeatureNotEnabled'; Message expected "The specified change is not in this hosted zone's retained change history." (affected_count 2).
Cause 7 — route53-advanced-zone-change-history-batch-and-record-changes#task#9, ListResourceRecordSetChanges, expected 200 / actual 403 (affected_count 2).
Cause 8 — record-change-list-record-name-length-bound#task#3, ListResourceRecordSetChanges, expected 400 / actual 403: Code expected 'InvalidInput', got 'FeatureNotEnabled'; Message expected 'RecordName <over-long label name> is not a valid DNS name.' (affected_count 3).
Cause 9 — record-change-list-record-name-length-bound#task#4, ListResourceRecordSetChanges, expected 200 with an empty ResourceRecordSetChanges element / actual 403 (affected_count 4).

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): CreateHostedZone POST /2013-04-01/hostedzone code 201 with HostedZoneConfig{Comment, PrivateZone, HostedZoneTier}; HostedZoneTier doc 'ADVANCED is a tier that includes Change History ... Route 53 always returns this value'; ListResourceRecordSetChanges GET /2013-04-01/hostedzone/{HostedZoneId}/rrsetchanges, RecordName -> DNSName @length 0..1024, errors {FeatureNotEnabled 403, InvalidInput 400, InvalidPaginationToken 400, NoSuchHostedZone 404}; GetHostedZoneChangeBatch errors {FeatureNotEnabled 403, InvalidInput 400, NoSuchChange 404, NoSuchHostedZone 404}.

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1/2: fixtures record-change-list-record-name-length-bound (setup#1) and route53-change-batch-id-length-bound (setup#1) — POST /2013-04-01/hostedzone with HostedZoneConfig.HostedZoneTier=ADVANCED; the 201 must echo HostedZoneTier=ADVANCED with Features.ChangeHistory.Status=ENABLED and a RetentionStartsAt.
4. Cause 3: route53-advanced-zone-change-history-batch-and-record-changes#task#3 — GetHostedZone on that zone and read Config.HostedZoneTier and Features.ChangeHistory.
5. Causes 4,5,7,9: the same fixture's task#6, task#7, task#9 and record-change-list-record-name-length-bound#task#4 — ListHostedZoneChangeBatches, GetHostedZoneChangeBatch and ListResourceRecordSetChanges must answer 200 on an ADVANCED zone.
6. Cause 6: the same fixture's task#8 — GetHostedZoneChangeBatch with a change id not in the retained history; expect 404 NoSuchChange with "The specified change is not in this hosted zone's retained change history."
7. Cause 8: record-change-list-record-name-length-bound#task#3 — ListResourceRecordSetChanges?recordname=<name with a 64-character label>; expect 400 InvalidInput 'RecordName <name> is not a valid DNS name.'
