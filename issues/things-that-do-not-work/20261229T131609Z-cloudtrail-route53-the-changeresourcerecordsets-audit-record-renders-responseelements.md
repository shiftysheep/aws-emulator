Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__route53.change-rrsets-duplicate-create-rejected-and-audited-beside-the-accepted-batch
Issue-Key: cloudtrail__route53.change-rrsets-duplicate-create-rejected-and-audited-beside-the-accepted-batch|run#46|ValueError|stamp = datetime.datetime.strptime(audited_info.get("submittedAt") or "", "%Y-%m-%dT%H:%M:%SZ")
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 29528e51943b134459deac5d1be3c668a1139717

# cloudtrail__route53: the ChangeResourceRecordSets audit record renders responseElements.changeInfo.submittedAt with fractional seconds, where CloudTrail serializes it to whole-second ISO-8601

> _Note: this issue was identified against the code base at commit `29528e51943b134459deac5d1be3c668a1139717`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
LookupEvents

## Description
ONE net-new root cause. No open issue covers it: 20261216T202136Z-cloudtrail-route53-the-refused-route-53-changeresourcerecordsets-audit-check-never.md, which previously covered this check, is RESOLVED — the check now runs all the way to the audit-record assertions and fails on the timestamp rendering, which is a different defect from the timeout that issue closed (the call is not refused, so this is not a reopen).

Cause 1 of 1: the CloudTrail audit record for an accepted ChangeResourceRecordSets carries responseElements.changeInfo.submittedAt with a milliseconds fraction.
AWS: recorded behavior only (the Smithy model types CloudTrailEvent as an opaque JSON string, so it constrains nothing here). CloudTrail renders the service's response elements as ISO-8601 UTC timestamps truncated to whole seconds — '%Y-%m-%dT%H:%M:%SZ', e.g. '<YYYY>-<MM>-<DD>T<hh>:<mm>:<ss>Z' with no fractional part — and that value equals the ChangeInfo.SubmittedAt the ChangeResourceRecordSets call returned, truncated to the second. A consumer parses it with exactly that format.
Emulator: the audited value carries three fractional digits — the replay shows '2026-12-29T13:03:13.945Z' — so strptime with '%Y-%m-%dT%H:%M:%SZ' raises ValueError and the record cannot be read.
Why: the CloudTrailEvent body is a contract a client parses, not prose. Any consumer that parses submittedAt with AWS's format (the documented whole-second form) fails outright on this record rather than reading a timestamp, so audit pipelines that correlate a change id with the time the API reported break on every Route 53 change event.
Fix: the timestamp serialization of the Route 53 responseElements projection in the CloudTrail event builder (the component that renders changeInfo into the CloudTrailEvent JSON) — truncate to whole seconds and emit the trailing 'Z' with no fractional component, keeping the value equal to the ChangeInfo.SubmittedAt the call returned.
Traces: cloudtrail__route53.change-rrsets-duplicate-create-rejected-and-audited-beside-the-accepted-batch.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 325/377 checks passed (86.2%), bootstrap_signal false; service cloudtrail__route53 1/2 (50%), the failure net-new (not marked 'ALREADY FILED' or 'OWNED by').

[error] cloudtrail__route53.change-rrsets-duplicate-create-rejected-and-audited-beside-the-accepted-batch — the check got as far as the accepted batch's audit record (so the event is delivered, the header fields match, and the refused-record assertions passed) and then failed in the standard library while parsing the audited timestamp:
  File "_strptime.py", line 653, in _strptime_datetime ... File "_strptime.py", line 432, in _strptime
  ValueError: time data '2026-12-29T13:03:13.945Z' does not match format '%Y-%m-%dT%H:%M:%SZ'
The failing assertion is:
  stamp = datetime.datetime.strptime(audited_info.get("submittedAt") or "", "%Y-%m-%dT%H:%M:%SZ")
  assert stamp == submitted.replace(microsecond=0)
where audited_info = json.loads(event["CloudTrailEvent"])["responseElements"]["changeInfo"] for the accepted ChangeResourceRecordSets event and `submitted` is the ChangeInfo.SubmittedAt the API call returned. Expected rendering: whole-second ISO-8601 with a 'Z' suffix and no fraction; actual: the same instant with '.945' before the 'Z'. The date, time and fraction in the quoted value are per-run values — the divergence is the FORMAT (a fractional-seconds component where AWS emits none), not the instant.

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the behavioral suite simparity-behavioral-aws-v1 (run_behavioral_suite).
3. Replay cloudtrail__route53.change-rrsets-duplicate-create-rejected-and-audited-beside-the-accepted-batch — create a hosted zone, submit an accepted two-change ChangeResourceRecordSets batch with a comment, wait for GetChange to report INSYNC, then LookupEvents (us-east-1) with EventName=ChangeResourceRecordSets until the accepted and the refused records for that zone are delivered.
4. json.loads the accepted event's CloudTrailEvent and read responseElements.changeInfo.submittedAt: it must parse with '%Y-%m-%dT%H:%M:%SZ' and equal the ChangeInfo.SubmittedAt the ChangeResourceRecordSets call returned, truncated to whole seconds — i.e. no fractional-seconds component in the serialized value.
