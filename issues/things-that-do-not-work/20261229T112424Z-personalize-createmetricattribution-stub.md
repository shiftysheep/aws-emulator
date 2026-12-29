Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__personalize.metric-attribution-role-not-trusting-personalize-refused-until-trust-fixed iam__personalize__s3.metric-attribution-s3-output-refused-until-role-may-write-bucket kms__personalize.metric-attribution-s3-output-unknown-kms-key-rejected personalize.list-metric-attributions-max-results-outside-range-rejected personalize.metric-attribution-remove-metrics-drops-only-named personalize.metric-attribution-remove-unheld-metric-rejected personalize.metric-attribution-sum-of-reserved-field-rejected personalize__s3.import-job-publishes-attribution-report-to-s3-path personalize__s3.metric-attribution-destination-in-missing-bucket-rejected personalize__s3.metric-attribution-destination-outside-role-grant-rejected personalize__s3.metric-attribution-s3-output-refused-until-bucket-policy-admits-personalize
Issue-Key: iam__personalize.metric-attribution-role-not-trusting-personalize-refused-until-trust-fixed|run#29|AssertionError|assert got == ("InvalidInputException", _NO_ACCESS), (
Issue-Key: iam__personalize__s3.metric-attribution-s3-output-refused-until-role-may-write-bucket|run#39|AssertionError|assert got == ("InvalidInputException", _NO_ACCESS), (
Issue-Key: personalize|CreateMetricAttribution|NotImplemented
Issue-Key: personalize__s3.metric-attribution-s3-output-refused-until-bucket-policy-admits-personalize|run#39|AssertionError|assert got == blocked, (
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.kms#TrentService com.amazonaws.personalize#AmazonPersonalize com.amazonaws.s3#AmazonS3
Issue-Commit: f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6

# Implement personalize CreateMetricAttribution: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMetricAttribution

## Description
`CreateMetricAttribution` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/create_metric_attribution.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

11 recorded unit(s) fail on their `CreateMetricAttribution` call, so each one unblocks only when `CreateMetricAttribution` works: `iam__personalize.metric-attribution-role-not-trusting-personalize-refused-until-trust-fixed`, `iam__personalize__s3.metric-attribution-s3-output-refused-until-role-may-write-bucket`, `kms__personalize.metric-attribution-s3-output-unknown-kms-key-rejected`, `personalize.list-metric-attributions-max-results-outside-range-rejected`, `personalize.metric-attribution-remove-metrics-drops-only-named`, `personalize.metric-attribution-remove-unheld-metric-rejected`, `personalize.metric-attribution-sum-of-reserved-field-rejected`, `personalize__s3.import-job-publishes-attribution-report-to-s3-path`, `personalize__s3.metric-attribution-destination-in-missing-bucket-rejected`, `personalize__s3.metric-attribution-destination-outside-role-grant-rejected`, `personalize__s3.metric-attribution-s3-output-refused-until-bucket-policy-admits-personalize`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/create_metric_attribution.rs`. Replaying the corpus, the emulator refused the `CreateMetricAttribution` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_iam__personalize_metric_attribution_role_not_trusting_personalize_refused_until_trust_fixed.py", line 182, in run
    assert got == ("InvalidInputException", _NO_ACCESS), (
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: a role that does not trust Personalize was refused with ('NotImplemented', 'operation CreateMetricAttribution is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the personalize emulator
Call CreateMetricAttribution and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
