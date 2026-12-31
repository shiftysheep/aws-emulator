Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-verified-access-delete-lifecycle
Issue-Step: task#13
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-verified-access-delete-lifecycle
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DeleteVerifiedAccessInstance|2xx->2xx|$.DeleteVerifiedAccessInstanceResponse.verifiedAccessInstance.lastUpdatedTime
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: aabfdbb7cd91222c3c0111c9baff89e9cdb04556

# EC2 DeleteVerifiedAccessInstance reports a freshly stamped lastUpdatedTime instead of the instance's stored value

> _Note: this issue was identified against the code base at commit `aabfdbb7cd91222c3c0111c9baff89e9cdb04556`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteVerifiedAccessInstance

## Description
Cause 1 of 1: the Verified Access instance returned by DeleteVerifiedAccessInstance carries a lastUpdatedTime that differs from the value the same instance reported earlier in the lifecycle, so the delete response restamps the member rather than echoing the instant of the instance's last configuration change.

AWS: recorded behavior only. Smithy: VerifiedAccessInstance$LastUpdatedTime is a String member (xmlName lastUpdatedTime, ec2QueryName LastUpdatedTime) documented only as "The last updated time"; DeleteVerifiedAccessInstanceResult$VerifiedAccessInstance is "Details about the Verified Access instance" and the shape models no status and no deletion time. The recording binds this member to a concrete value — the instant the instance's last configuration change established — rather than leaving it unasserted the way the corpus relaxes free-running stamps elsewhere (sibling fixtures assert createdDate/updatedDate as '<shaped-not-asserted>'). So on AWS the delete answers the record as the account last left it: lastUpdatedTime is the stamp already on the instance, unchanged by the delete call itself.

Emulator: the delete answers a lastUpdatedTime later than the one the instance already carried — the replay reports $.DeleteVerifiedAccessInstanceResponse.verifiedAccessInstance.lastUpdatedTime value_mismatch, expected the instance's established stamp and got a stamp taken tens of milliseconds later, i.e. one generated while the delete was being served. Status is 200 on both sides and every other member of the record matches; only this member moves.

Why: lastUpdatedTime is how a client decides whether a Verified Access instance changed. A client that reads the instance, deletes it and compares the two stamps — a reconciler, a drift detector, or any code that caches on last-modified — sees a configuration change that never happened, because the only thing that changed is the clock. The same restamp makes the delete response disagree with the last read of the same resource, so the two cannot be used interchangeably as the record's final state.

Fix: the DeleteVerifiedAccessInstance handler and the Verified Access instance state it removes (services/service-com-amazonaws-ec2-amazonec2/src/ops/delete_verified_access_instance.rs, which returns the record from state::remove_verified_access_instance, and the store's Verified Access instance record beside it). The removal path must hand back the stored record verbatim; no step on the delete path — neither the removal nor any late trust-provider/logging-configuration bookkeeping it triggers — may write lastUpdatedTime. Equivalently, lastUpdatedTime must only ever be written by an operation that actually modifies the instance's configuration, never by the read-out that accompanies its removal.

Traces: ec2-verified-access-delete-lifecycle#task#13 (DeleteVerifiedAccessInstance, 200/200, lastUpdatedTime value_mismatch). No open issue carries this replay key; the open ec2 Verified Access issues cover refusal wording and other members, not this stamp.

## Evidence
Fixture ec2-verified-access-delete-lifecycle, step task#13, operation DeleteVerifiedAccessInstance, service ec2.

Expected (recorded): HTTP 200, $.DeleteVerifiedAccessInstanceResponse.verifiedAccessInstance.lastUpdatedTime = the stamp the instance already carried (recorded as '2026-12-31T06:41:47.064058Z' in this run — the value bound from the instance's prior state, NOT a literal requirement).
Actual (emulator): HTTP 200, the same member = a later stamp taken while the delete was served ('2026-12-31T06:41:47.11837Z' in this run), ~54 ms after the value the record held.

Verdict: mismatch; divergence_key service=ec2|DeleteVerifiedAccessInstance|status=200->200|keys=$.DeleteVerifiedAccessInstanceResponse.verifiedAccessInstance.lastUpdatedTime. affected_count 1. The requirement is the equality (the delete echoes the instance's stored lastUpdatedTime), not either literal timestamp — both of the quoted instants are per-run values.

## Steps to Reproduce
1. Replay the wire corpus against the emulator: the fixture ec2-verified-access-delete-lifecycle drives the Verified Access instance lifecycle.
2. Create a Verified Access instance and take it through the fixture's configuration steps, then read the instance (DescribeVerifiedAccessInstances or the last modifying call) and note verifiedAccessInstance.lastUpdatedTime.
3. Call DeleteVerifiedAccessInstance for that VerifiedAccessInstanceId (step task#13) and read verifiedAccessInstance.lastUpdatedTime from the 200 response.
4. Compare the two stamps: AWS returns the same value; the emulator returns a later one minted while serving the delete.
