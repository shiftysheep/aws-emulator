Issue-Source: trace-sweep-divergence
Issue-Trace: route53-record-set-protection-create-batch-refusals-are-atomic
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53-record-set-protection-create-batch-refusals-are-atomic
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|CreateResourceRecordSetProtections|4xx->4xx|$.ErrorResponse.Error.Errors.ProtectionError.Message
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 8c0a7d5055ba539be81a5bcd8ce48565b3e6e259

# route53 CreateResourceRecordSetProtections out-of-zone entry reports the ChangeResourceRecordSets refusal sentence

> _Note: this issue was identified against the code base at commit `8c0a7d5055ba539be81a5bcd8ce48565b3e6e259`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResourceRecordSetProtections

## Description
One net-new cause in service route53, on the CreateResourceRecordSetProtections batch-refusal path: when a protection entry names a record that is not in the target hosted zone, the per-entry ProtectionError carries the wrong message sentence. The open issue 20261221T125603Z-route53-input-refusals-are-skipped-or-carry-non.md describes neighbouring protection-path faults (its Cause 5 is the DELETE side omitting the Errors list entirely), but it carries no replay key for this fixture/step and does not cover this wording defect, so it is filed here.

Cause 1 of 1: the out-of-zone ProtectionError message is the ChangeResourceRecordSets out-of-zone sentence instead of the protection sentence.
AWS: Smithy (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): CreateResourceRecordSetProtections POST /2013-04-01/hostedzone/{HostedZoneId}/rrsetprotection, Protections -> ResourceRecordSetProtectionConfigBatch (@required, @length min 1); ResourceRecordSetProtectionConfig.RecordName -> DNSName @required ('The name must be the name of the hosted zone or a subdomain of it'); errors {InvalidInput 400, InvalidResourceRecordSetProtectionBatch 400, LimitsExceeded 400, NoSuchHostedZone 404, PriorRequestNotComplete 400, ProtectionAlreadyExists 409}. InvalidResourceRecordSetProtectionBatch carries @required Errors ('The entries that failed, with the reason that each one failed'), a list of ProtectionError {RecordName, RecordType, Code, Message, all @required}; ProtectionError.Code doc lists InvalidInput as covering 'the name isn't in the hosted zone'. For an entry whose RecordName lies outside the zone the batch is refused 400 and the failing entry's ProtectionError.Message is 'RRSet protection is not permitted in zone <zone apex>.' — the fixed text is 'RRSet protection is not permitted in zone ' plus a terminating '.', and the only variable part is the target hosted zone's apex name (fully qualified, trailing dot) taken from the zone the request addresses. The entry's own RecordName is NOT part of this sentence; it is reported in the sibling ProtectionError.RecordName member.
Emulator: same status (400) and same error code, but the failing entry's Message is 'RRSet with DNS name <entry RecordName> is not permitted in zone <zone apex>.' — i.e. the ChangeResourceRecordSets out-of-zone template, which interpolates the entry's record name into the sentence. The recorded run shows expected 'RRSet protection is not permitted in zone sim2real-probe-route53-4dea4fac.example.test.' against actual 'RRSet with DNS name elsewhere.example.test. is not permitted in zone sim2real-probe-route53-4dea4fac.example.test.' (the probe zone apex and the out-of-zone name are per-run values filling the template, not requirements).
Why: the per-entry Message is how a client learns why its batch entry failed, and protection batches and record-set change batches are different refusal classes with different sentences. A client matching AWS's protection wording (or surfacing it to an operator) sees a sentence AWS never emits for this operation and cannot distinguish a protection-scope refusal from a record-set change refusal; message-matching retry/branching logic written against the real service misses.
Fix: the CreateResourceRecordSetProtections handler's per-entry validation / ProtectionError construction — it reuses the ChangeResourceRecordSets out-of-zone message template and must use the protection-specific template instead (fixed text plus the zone apex only, with the entry name left to ProtectionError.RecordName).
Traces: route53-record-set-protection-create-batch-refusals-are-atomic#task#6 (cluster of 1).

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 894 steps, 821 passed, 64 mismatched, 9 blocked, score 91.8%, bootstrap_signal=false, emulator_up=true, 26 divergence clusters — 25 of which the report marks as owned by an open issue; this is the only cluster marked neither stub-blocked nor owned.

Cause 1 — fixture route53-record-set-protection-create-batch-refusals-are-atomic, step task#6, CreateResourceRecordSetProtections, expected 400 / actual 400:
  $.ErrorResponse.Error.Errors.ProtectionError.Message: value_mismatch
    expected 'RRSet protection is not permitted in zone sim2real-probe-route53-4dea4fac.example.test.'
    got      'RRSet with DNS name elsewhere.example.test. is not permitted in zone sim2real-probe-route53-4dea4fac.example.test.'
  divergence_key: service=route53|CreateResourceRecordSetProtections|status=400->400|keys=$.ErrorResponse.Error.Errors.ProtectionError.Message
  affected_count: 1; owned_by: (none); stub_path: (none)

Fixed vs variable text: 'RRSet protection is not permitted in zone ' and the trailing '.' are AWS's fixed text; the zone apex ('sim2real-probe-route53-4dea4fac.example.test.' in the recording) is taken from the hosted zone the request addresses. The emulator's extra 'with DNS name <name>' clause has no counterpart in AWS's sentence for this error class.

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): CreateResourceRecordSetProtections errors include InvalidResourceRecordSetProtectionBatch (httpError 400) whose @required Errors list holds ProtectionError{RecordName @required, RecordType @required, Code @required, Message @required}; ProtectionError.Code documents InvalidInput as the code for 'the name isn't in the hosted zone'; ResourceRecordSetProtectionConfig.RecordName must be the hosted zone name or a subdomain of it.

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: fixture route53-record-set-protection-create-batch-refusals-are-atomic, step task#6 — create a hosted zone, then POST /2013-04-01/hostedzone/{HostedZoneId}/rrsetprotection with a Protections batch containing an entry whose RecordName is NOT the zone apex or a subdomain of it (e.g. 'elsewhere.example.test.' against a zone apex of '<zone>.example.test.').
4. Expect 400 InvalidResourceRecordSetProtectionBatch whose body carries Errors/ProtectionError for that entry with Code 'InvalidInput' and Message 'RRSet protection is not permitted in zone <zone apex>.' (zone apex fully qualified, trailing dot), the whole batch applied atomically (no protection created).
5. Observe instead Message 'RRSet with DNS name <entry RecordName> is not permitted in zone <zone apex>.' — the ChangeResourceRecordSets out-of-zone sentence, with the entry's record name interpolated into the message.
