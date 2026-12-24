Issue-Source: trace-sweep-divergence
Issue-Trace: route53-record-routing-policy-change-batch-refusals
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53-record-routing-policy-change-batch-refusals
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|ChangeResourceRecordSets|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: abd2460e66cbbfafdb1c2bf22536389737dfd247

# route53 ChangeResourceRecordSets rewords the multivalue-answer refusal sentence

> _Note: this issue was identified against the code base at commit `abd2460e66cbbfafdb1c2bf22536389737dfd247`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ChangeResourceRecordSets

## Description
One net-new root cause in the route53 ChangeResourceRecordSets change-batch validation stage, in the per-change message it emits when a change carries MultiValueAnswer=false.

Cause 1 of 1: a change batch whose resource record set sets the multivalue-answer flag to false is refused with the emulator's own sentence instead of Route 53's.
AWS: Smithy (com.amazonaws.route53#AWSDnsV20130401) — ChangeResourceRecordSets, POST /2013-04-01/hostedzone/{HostedZoneId}/rrset, modeled error InvalidChangeBatch (client, HTTP 400). ResourceRecordSet.MultiValueAnswer is documented as the multivalue-answer selector: "To route traffic approximately randomly to multiple resources ... create one multivalue answer record for each resource and specify true for MultiValueAnswer" — i.e. the member exists only to be set to true, so the flag being PRESENT and false is not a valid routing policy. The recorded AWS response refuses the batch with HTTP 400, error code InvalidChangeBatch, and the bracketed per-change message list whose sole entry is the sentence "The MultiRecordAnswer boolean may not be false if present." followed by the batch-level tail "No changes made.", rendered as the single string "[The MultiRecordAnswer boolean may not be false if present. No changes made.]". That whole string is FIXED text for this error class — it interpolates nothing from the request (no DNS name, type or SetIdentifier), so there is no variable part to fill from the request or from emulator state, and the legacy member spelling "MultiRecordAnswer" (not "MultiValueAnswer") is part of the fixed wording AWS serves.
Emulator: the HTTP status (400) and the error code (InvalidChangeBatch) are right, but the message is rewritten to "[Multivalue answer rrset should have MultiValueAnswer set to true. No changes made.]". Only the batch-level tail "No changes made.]" matches; the per-change sentence is the emulator's own phrasing, restates the rule as a positive requirement, and uses the wire member name "MultiValueAnswer" where AWS says "MultiRecordAnswer".
Why: InvalidChangeBatch's per-change message list is the documented way a client learns WHICH change in a batch was rejected and why, so clients match, log and surface it. A client asserting on, or routing on, Route 53's sentence sees text that never matches, and an operator or support tool grepping for the "MultiRecordAnswer boolean may not be false if present" string that real Route 53 emits finds nothing. Because the refusal is otherwise correct, the divergence is silent: the call fails the same way but the explanation does not match AWS.
Fix: the ChangeResourceRecordSets change-batch validation stage in the route53 service crate — specifically the message builder for the multivalue-answer rule inside the InvalidChangeBatch per-change message list. The status and code need no change; only the fixed sentence does.
Traces: route53-record-routing-policy-change-batch-refusals#task#2 (representative), and the same refusal at #task#4, #task#6 and #task#8 of that fixture, which are the other members of this one cluster.

No open issue covers this sentence. The nearest open issues concern different per-change messages of the same error: 20261218T182251Z-elb-route53-the-invalidchangebatch-refusal-for-a-failover.md (the failover PRIMARY alias health-signal sentence) and 20261219T155900Z-route53-7-net-new-causes-change-guardrail-refusal.md (abridged change-guardrail refusal messages). Neither names the multivalue-answer sentence, and the replay marked this cluster un-owned.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 133 fixtures replayed, 894 steps, 836 passed, 51 mismatched, 7 blocked, score 93.5%, bootstrap_signal=false, emulator_up=true. 21 divergence clusters; this is the only one with no owning open issue and no blocking stub.

Cluster divergence_key: service=route53|ChangeResourceRecordSets|status=400->400|keys=$.ErrorResponse.Error.Message
Fixture route53-record-routing-policy-change-batch-refusals, step task#2 (verdict mismatch), affected_count=4: task#2, task#4, task#6, task#8.

Expected status 400, actual status 400 — the status and the error code (InvalidChangeBatch, Type Sender) agree. The single diverging key is the message:
  $.ErrorResponse.Error.Message: value_mismatch
    expected: "[The MultiRecordAnswer boolean may not be false if present. No changes made.]"
    actual:   "[Multivalue answer rrset should have MultiValueAnswer set to true. No changes made.]"

Fixed vs variable: for this error class AWS's message is entirely fixed text — the bracketed per-change sentence "The MultiRecordAnswer boolean may not be false if present." plus the batch tail "No changes made." There are NO request- or state-derived spans in it (unlike sibling InvalidChangeBatch messages, which interpolate the record's DNS name, type and SetIdentifier). The emulator reproduces only the trailing "No changes made." span and substitutes its own text for the rest, including the member spelling.

All four affected steps are CREATE change batches in the same fixture that set MultiValueAnswer false on the record set, and all four diverge identically, so the defect is in the message builder for the rule, not in one request's values. Nothing in the quoted strings is per-run (no host, id, timestamp or request id).

## Steps to Reproduce
1. git clone the project repository and boot the emulator built from that checkout.
2. Replay wire fixture corpus simparity-wire-aws-v1 and read the divergence cluster with divergence_key 'service=route53|ChangeResourceRecordSets|status=400->400|keys=$.ErrorResponse.Error.Message'.
3. Re-replay fixture route53-record-routing-policy-change-batch-refusals, step task#2 (and task#4, task#6, task#8).
4. Equivalently by hand: CreateHostedZone for a public apex, then POST /2013-04-01/hostedzone/{HostedZoneId}/rrset with a ChangeBatch containing one CREATE change whose ResourceRecordSet carries a SetIdentifier and MultiValueAnswer=false (the flag present and false).
5. Inspect the refusal body: HTTP 400 with ErrorResponse.Error.Code=InvalidChangeBatch and Error.Message exactly '[The MultiRecordAnswer boolean may not be false if present. No changes made.]' — the whole sentence is fixed text for this error class.
6. Observe the emulator instead serves Error.Message '[Multivalue answer rrset should have MultiValueAnswer set to true. No changes made.]' while the status and code are correct.
7. Confirm the control case still behaves: the same change with MultiValueAnswer=true is accepted, so only the refusal's wording is at fault.
