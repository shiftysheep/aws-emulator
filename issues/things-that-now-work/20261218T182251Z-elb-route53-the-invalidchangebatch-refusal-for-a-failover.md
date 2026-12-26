Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elb__route53.failover-primary-alias-to-classic-load-balancer-without-target-health-rejected
Issue-Key: elb__route53.failover-primary-alias-to-classic-load-balancer-without-target-health-rejected|run#20|AssertionError|assert message.startswith("[RRSet with DNS name ") and message.endswith(
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7 com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: fc7f829c1eb156447754ec49457d7e3f72d27023

# elb__route53: the InvalidChangeBatch refusal for a failover PRIMARY alias with no health signal is reworded — it says "cannot be created because a failover alias RRSet must have EvaluateTargetHealth set to true" instead of AWS's "cannot be a primary without EvaluateTargetHealth set to true or an associated health check as a secondary would never be returned"

> _Note: this issue was identified against the code base at commit `fc7f829c1eb156447754ec49457d7e3f72d27023`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ChangeResourceRecordSets

## Description
One net-new root cause under the elb__route53 heading, in the ChangeResourceRecordSets validation stage that refuses a failover PRIMARY alias carrying no health signal.

OVERLAP NOTE (read first): the open issue 20261216T221208Z-elb-route53-2-net-new-causes-an-alias.md, Cause 2 of 2, recorded that this same change was ACCEPTED (200 with a PENDING ChangeInfo). On this run the change is correctly refused with InvalidChangeBatch, so that cause's replay key (`_refusal#17|AssertionError|expected a refusal, but the call succeeded`) no longer binds and the suite did NOT mark this check OWNED. What remains is the refusal's MESSAGE text. Fix this together with that issue if it is still open; this entry re-grounds the check on its current failure site so the behaviour is not lost when that issue is closed.

Cause 1 of 1: the refusal message for a failover PRIMARY alias with EvaluateTargetHealth false and no HealthCheckId is worded differently from AWS's.
AWS: Smithy (com.amazonaws.route53#AWSDnsV20130401) — ChangeResourceRecordSets, POST /2013-04-01/hostedzone/{HostedZoneId}/rrset, error InvalidChangeBatch (client, HTTP 400), whose documentation states it "contains a list of messages that might contain one or more error messages. Each error message indicates one error in the change batch." AliasTarget.EvaluateTargetHealth is a required boolean defaulting to false. Per the DNS-failover configuration documentation, a failover PRIMARY record must carry a health signal (either HealthCheckId or an AliasTarget with EvaluateTargetHealth true), and a batch that violates this is refused with InvalidChangeBatch whose message is the bracketed list of per-change messages. For this error class the message is: fixed text "[RRSet with DNS name ", then the record's DNS name as stored (fully qualified, trailing dot, lower-cased from the request), then fixed text ", type ", the record type, fixed text ", SetIdentifier ", the request's SetIdentifier, and then the fixed tail " cannot be a primary without EvaluateTargetHealth set to true or an associated health check as a secondary would never be returned.]". The DNS name, type and SetIdentifier are the only values taken from the request; the two fixed spans are the requirement.
Emulator: the HTTP status (400) and the error code (InvalidChangeBatch) are right, but the message tail is rewritten. Recorded message: "[RRSet with DNS name <name>., type A, SetIdentifier primary cannot be created because a failover alias RRSet must have EvaluateTargetHealth set to true.]" — i.e. the head "[RRSet with DNS name " matches, but " cannot be created because a failover alias RRSet must have EvaluateTargetHealth set to true.]" replaces AWS's " cannot be a primary without EvaluateTargetHealth set to true or an associated health check as a secondary would never be returned.]". The emulator's wording also drops the alternative AWS states (an associated health check) and the reason (a secondary would never be returned).
Why: a client that matches, logs or surfaces the per-change message of an InvalidChangeBatch — the documented way to learn WHICH change in a batch was rejected and why — sees text it cannot match against real Route 53, and an operator reading it is told the only remedy is EvaluateTargetHealth=true when attaching a HealthCheckId to the PRIMARY is equally valid.
Fix: the ChangeResourceRecordSets validation stage for the failover/alias health-signal rule — the message builder for this per-change error must emit AWS's fixed text around the record's name, type and SetIdentifier.
Traces: elb__route53.failover-primary-alias-to-classic-load-balancer-without-target-health-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 242/352 passed (68.8%), 80 mismatched, 30 errored, 0 skipped, 0 unloadable, bootstrap_signal=false. Heading elb__route53: 0/2 passed; the other failing check is marked OWNED, this one is net-new on this run (no ALREADY FILED / OWNED marker).

Check elb__route53.failover-primary-alias-to-classic-load-balancer-without-target-health-rejected, verdict [mismatch], detail:
  AssertionError: unexpected refusal message '[RRSet with DNS name subject.sim2real-clbfo-<id>.example.test., type A, SetIdentifier primary cannot be created because a failover alias RRSet must have EvaluateTargetHealth set to true.]'

What the check does: CreateHostedZone for a public apex; CreateLoadBalancer (Classic, internal, TCP:80) and DescribeLoadBalancers for its DNSName and CanonicalHostedZoneNameID; ChangeResourceRecordSets CREATE of a control failover pair at control.<apex> (PRIMARY alias with EvaluateTargetHealth true plus a SECONDARY A record), which must be stored; then the same pair at subject.<apex> with AliasTarget.EvaluateTargetHealth=false and no HealthCheckId.

Expected: ClientError with Code == InvalidChangeBatch (HTTP 400) and a Message that begins with the fixed head "[RRSet with DNS name " and ends with the fixed tail ", type A, SetIdentifier primary cannot be a primary without EvaluateTargetHealth set to true or an associated health check as a secondary would never be returned.]"; ListResourceRecordSets then shows neither record of the refused pair.

Observed: Code InvalidChangeBatch is correct and the head matches, but the tail is the emulator's own wording (quoted above). The divergence is purely in the fixed text of the message; the variable spans (the record's DNS name, type A and SetIdentifier "primary") are interpolated correctly. The per-run zone name in the quoted message is a fixture value, not part of the requirement.

## Steps to Reproduce
1. git clone the project repository and boot the emulator built from that checkout.
2. Replay behavioral suite simparity-behavioral-aws-v1 and read the failures under '### elb__route53'.
3. CreateHostedZone for a public apex and CreateLoadBalancer for an internal Classic Load Balancer; read DNSName and CanonicalHostedZoneNameID from DescribeLoadBalancers.
4. ChangeResourceRecordSets CREATE a failover pair at control.<apex>: a PRIMARY A alias to that balancer with AliasTarget.EvaluateTargetHealth=true, plus a SECONDARY A record with a TTL and one address. Confirm both are stored.
5. ChangeResourceRecordSets CREATE the same pair at subject.<apex>, but with AliasTarget.EvaluateTargetHealth=false and no HealthCheckId on the PRIMARY.
6. Inspect the refusal: HTTP 400, Code InvalidChangeBatch, and Message exactly '[RRSet with DNS name <name>., type <type>, SetIdentifier <set id> cannot be a primary without EvaluateTargetHealth set to true or an associated health check as a secondary would never be returned.]' — the name, type and SetIdentifier coming from the request, the rest fixed text. The emulator instead ends the message with 'cannot be created because a failover alias RRSet must have EvaluateTargetHealth set to true.]'.
7. Confirm ListResourceRecordSets stores neither record of the refused pair, and that the identical pair with EvaluateTargetHealth=true is accepted.
