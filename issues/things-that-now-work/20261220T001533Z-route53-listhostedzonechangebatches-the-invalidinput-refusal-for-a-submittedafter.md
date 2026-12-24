Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53.change-history-window-before-retention-start-rejected
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53.change-history-window-before-retention-start-rejected|run#22|AssertionError|assert msg == f"SubmittedAfter is earlier than the earliest retained change history ({earliest}).", (
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 91eedab273f7c164e131c032e8a51373210b49fa

# route53 ListHostedZoneChangeBatches: the InvalidInput refusal for a SubmittedAfter before RetentionStartsAt renders the retention-start timestamp with trailing zeros stripped instead of fixed 3-digit milliseconds

> _Note: this issue was identified against the code base at commit `91eedab273f7c164e131c032e8a51373210b49fa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListHostedZoneChangeBatches

## Description
One net-new root cause in service route53, grounded in the single failing behavioral check in the '### route53' section that the suite report marks neither ALREADY FILED nor OWNED.

Model evidence: services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json — ListHostedZoneChangeBatches GET /2013-04-01/hostedzone/{HostedZoneId}/changebatches, success code 200; input SubmittedAfter -> ChangeHistoryTimeBound (httpQuery submittedafter, @length 0..35, @pattern ^[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])T([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9](\.[0-9]{1,9})?(Z|[+-]([01][0-9]|2[0-3]):[0-5][0-9])$); errors {FeatureNotEnabled 403, InvalidInput 400, InvalidPaginationToken 400, NoSuchHostedZone 404}.

=== Cause 1 of 1: the retention-start timestamp embedded in the InvalidInput message is serialized with trailing fractional-second zeros removed ===
AWS: Smithy models only the error class (InvalidInput, httpError 400); the message wording is recorded behavior only. On an ADVANCED-tier hosted zone whose Features.ChangeHistory.Status is ENABLED, calling ListHostedZoneChangeBatches with a SubmittedAfter strictly earlier than that zone's Features.ChangeHistory.RetentionStartsAt is refused 400 InvalidInput with the message "SubmittedAfter is earlier than the earliest retained change history (<earliest>)." Fixed text: the member name "SubmittedAfter", the clause " is earlier than the earliest retained change history (", the closing ")." — everything outside the parenthesised value. Variable part taken from the emulator's own state: <earliest> is the zone's RetentionStartsAt, rendered in UTC as %Y-%m-%dT%H:%M:%S followed by a '.', then exactly THREE digits of milliseconds (the microsecond field integer-divided by 1000, zero-padded to width 3), then 'Z'. The millisecond field is always three digits — that fixed width is the requirement, not any one run's digits.
Emulator: the status (400) and the error code (InvalidInput) are correct and the sentence template is correct, but the timestamp is serialized with trailing zeros stripped: for a RetentionStartsAt whose millisecond component is 930 the emulator renders '2026-12-20T00:08:34.93Z' where AWS renders '2026-12-20T00:08:34.930Z'. The two strings denote the same instant, so this is purely a rendering divergence in the fractional-second field: the emulator emits a minimal/variable-width fraction, AWS emits a fixed three-digit one. (The values are per-run; what diverges is the width rule, which is reproducible for any RetentionStartsAt whose millisecond value is a multiple of 10.)
Why: a client that matches, parses or asserts on AWS's refusal text — the only place the service states the earliest time a change-history window may start — does not match the emulator's. Any caller that round-trips the parenthesised value straight back into a corrected SubmittedAfter request, or that diffs the message against AWS's, sees a different string from AWS for ~10% of retention-start instants and an identical one otherwise, which makes the defect intermittent and hard to diagnose downstream. Note that open issue 20261219T155900Z-route53-7-net-new-causes-change-guardrail-refusal.md already covers a DIFFERENT ListHostedZoneChangeBatches InvalidInput message (its cause 5, the StartAfterChangeId-not-in-retained-history wording) and carries no replay key for this check, so this cause is net-new and not owned by it.
Fix: the ListHostedZoneChangeBatches handler's SubmittedAfter retention-bound validation — specifically the timestamp formatter it uses to interpolate RetentionStartsAt into the InvalidInput message, which must emit a fixed three-digit millisecond fraction rather than a trimmed one.
Traces: route53.change-history-window-before-retention-start-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 262/352 checks passed (74.4%), 77 mismatched, 13 errored, 0 skipped, 0 unloadable, bootstrap_signal=false. Service route53: 223/256 (87%), 33 failed; 32 of those are OWNED by open issues, the one below is not.

Cause 1 — [mismatch] route53.change-history-window-before-retention-start-rejected, at check_route53_change_history_window_before_retention_start_rejected.py line 96:

    assert msg == f"SubmittedAfter is earlier than the earliest retained change history ({earliest})."
    AssertionError: InvalidInput message 'SubmittedAfter is earlier than the earliest retained change history (2026-12-20T00:08:34.93Z).'

The check first creates a hosted zone with HostedZoneConfig {Comment, HostedZoneTier: 'ADVANCED'}, asserts GetHostedZone reports Features.ChangeHistory.Status == 'ENABLED', reads RetentionStartsAt from that same response, and waits until ListHostedZoneChangeBatches(SubmittedAfter=RetentionStartsAt) lists the zone's creation batch — all of which passed. It then calls ListHostedZoneChangeBatches with SubmittedAfter = RetentionStartsAt - 1 millisecond and asserts the refusal. The error code assertion (code == 'InvalidInput') passed; only the message assertion failed.

The expected string is built from the SAME RetentionStartsAt the emulator itself returned, via `earliest = f"{utc_start:%Y-%m-%dT%H:%M:%S}.{utc_start.microsecond // 1000:03d}Z"` — i.e. the expectation is not a recorded clock value but the emulator's own state re-serialized with a three-digit millisecond field. Expected: 'SubmittedAfter is earlier than the earliest retained change history (2026-12-20T00:08:34.930Z).' Actual: 'SubmittedAfter is earlier than the earliest retained change history (2026-12-20T00:08:34.93Z).' The sole difference is the dropped trailing '0' of the millisecond field, so this is not a clock/per-run-value difference but a fixed-width formatting defect; the date-time digits shown are this run's values and are not part of the requirement.

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): ListHostedZoneChangeBatches GET /2013-04-01/hostedzone/{HostedZoneId}/changebatches code 200, SubmittedAfter -> ChangeHistoryTimeBound httpQuery submittedafter @length 0..35 with a fractional-second-permitting pattern, errors {FeatureNotEnabled 403, InvalidInput 400, InvalidPaginationToken 400, NoSuchHostedZone 404}. The model constrains the request-side timestamp grammar but says nothing about the refusal message, hence 'recorded behavior only' for the wording.

## Steps to Reproduce
1. git_clone the project repository and build/boot the emulator from that checkout.
2. run_behavioral_suite (simparity-behavioral-aws-v1) and read the '### route53' section of the failing list.
3. Replay route53.change-history-window-before-retention-start-rejected.
4. Manually: CreateHostedZone with Name '<unique>.example.' and HostedZoneConfig {Comment: 'retention start', HostedZoneTier: 'ADVANCED'}.
5. GetHostedZone on the new zone id and read HostedZone.Features.ChangeHistory.RetentionStartsAt (Status must be ENABLED). Choose a zone whose RetentionStartsAt has a millisecond component that is a multiple of 10 (e.g. .930) so the trailing-zero trim is observable; any instant exposes the rule.
6. Call ListHostedZoneChangeBatches(HostedZoneId=<zone>, SubmittedAfter=<RetentionStartsAt minus 1 millisecond, ISO-8601 UTC>).
7. Assert the refusal is 400 InvalidInput AND that Message is exactly "SubmittedAfter is earlier than the earliest retained change history (<RetentionStartsAt in UTC as %Y-%m-%dT%H:%M:%S.mmmZ with a three-digit millisecond field>)." Today the parenthesised timestamp comes back with trailing fractional zeros stripped (e.g. '...34.93Z' instead of '...34.930Z').
