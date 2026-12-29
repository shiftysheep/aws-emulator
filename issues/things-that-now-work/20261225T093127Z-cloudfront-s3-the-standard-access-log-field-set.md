Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__s3.obs-cloudfront-3-standard-log-fields-hit-miss-and-disabled-control-silent
Issue-Key: cloudfront__s3.obs-cloudfront-3-standard-log-fields-hit-miss-and-disabled-control-silent|_poll_until#30|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.s3#AmazonS3
Issue-Commit: 0afdaeeb647d89249e1847441652c337744bbdb1

# cloudfront__s3: the standard-access-log field-set/Hit-Miss check reaches no verdict — it is killed at the per-check time cap, so no legacy log line is ever observed

> _Note: this issue was identified against the code base at commit `0afdaeeb647d89249e1847441652c337744bbdb1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistribution

## Description
THIS BUNDLE CONTAINS 1 CAUSE.

Cause 1 of 1: the legacy standard-logging observation path does not converge inside the harness's per-check budget, so the documented log field set, the Hit/Miss result types and the silence of a logging-disabled control are all unobservable.
Failing check ids: cloudfront__s3.obs-cloudfront-3-standard-log-fields-hit-miss-and-disabled-control-silent.
AWS: partly modelled, partly recorded. The legacy standard-log record field set is documented and is also published by DescribeConfigurationTemplates(service=cloudfront, ACCESS_LOGS).defaultDeliveryConfigValues.recordFields as the same 33 names in the same order: date, time, x-edge-location, sc-bytes, c-ip, cs-method, cs(Host), cs-uri-stem, sc-status, cs(Referer), cs(User-Agent), cs-uri-query, cs(Cookie), x-edge-result-type, x-edge-request-id, x-host-header, cs-protocol, cs-bytes, time-taken, x-forwarded-for, ssl-protocol, ssl-cipher, x-edge-response-result-type, cs-protocol-version, fle-status, fle-encrypted-fields, c-port, time-to-first-byte, x-edge-detailed-result-type, sc-content-type, sc-content-len, sc-range-start, sc-range-end. Recorded behavior for the delivery itself: a distribution with legacy standard logging enabled to an S3 bucket and prefix writes gzipped log objects under that prefix whose header names those fields in that order and whose lines carry x-edge-result-type Miss for the first request for an object and Hit for the second under the managed CachingOptimized policy; a twin distribution with logging disabled writes no object under its prefix at all.
Emulator: the check produces no verdict — it is terminated by the harness at its 60 s per-check cap with no further diagnostic, while its own internal polls are budgeted at up to 1500 s for the distribution to reach Deployed and for the log object to appear. Nothing in the run shows the field header, a Hit line, a Miss line, or the disabled control's silence, so none of this behavior is demonstrated to work. Wall-clock numbers, bucket names and prefixes in a run are per-run values; the requirement is that an enabled distribution delivers a legacy log object with the documented 33-field header and a Hit and a Miss line, and that a disabled one delivers none.
Why: a client that enables legacy standard logging cannot tell whether its log pipeline works, which fields it will receive, or in what order, and cannot distinguish an edge Hit from a Miss — which is the entire point of the access log. A logging-disabled distribution that nevertheless wrote lines would also go unnoticed.
Fix: the cloudfront standard-logging (legacy) delivery path and its latency — the per-request log record assembly (field set and field order, x-edge-result-type / x-edge-response-result-type / x-edge-detailed-result-type derivation from the edge cache outcome), the gzipped object write into the configured S3 bucket and prefix, and the suppression of any write for a distribution whose Logging is disabled. Open issue 20261223T020525Z-apigateway-cloudfront-s3-cloudfront-standard-logging-legacy-to.md describes the legacy-logging family under the apigateway__cloudfront__s3 heading and does not carry this check's replay key.
Traces: cloudfront__s3.obs-cloudfront-3-standard-log-fields-hit-miss-and-disabled-control-silent.

## Evidence
Behavioral suite replay, service heading cloudfront__s3: 35/36 (97%), 1 failed.

Actual (emulator): `Error: Check timed out after 60.0s` — the only observable; the check is killed before reaching any of its assertions. Its own waits are sized far larger (distribution-to-Deployed and log-object polls at up to 1500 s with 10-15 s intervals), so no phase diagnostic is emitted.

Expected (AWS): the check completes and asserts (a) the delivered gzipped log object under prefix `cf-std/` opens with the 33 documented legacy field names in the documented order, (b) the log contains a line with x-edge-result-type Miss for the first GET of an object and a line with Hit for the immediately following GET of the same object under managed cache policy 658327ea-f89d-4fab-a63d-7e88639e58f6 (CachingOptimized), and (c) the logging-disabled control distribution produces no object under its prefix.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Create an S3 log bucket and an S3 origin bucket with one object.
3. CreateDistribution A with the origin bucket, DefaultCacheBehavior.CachePolicyId=658327ea-f89d-4fab-a63d-7e88639e58f6 (managed CachingOptimized) and Logging enabled to the log bucket with Prefix `cf-std/`; CreateDistribution B identically but with Logging disabled. Wait for both to reach Deployed.
4. GET the same object through A twice (to produce a Miss then a Hit) and once through B.
5. Poll the log bucket under `cf-std/` for A's gzipped log object, gunzip it, and read the `#Fields:` header and the x-edge-result-type column; poll B's prefix and confirm it stays empty.
6. Expected: A's header lists the 33 documented legacy fields in the documented order, its lines include one Miss and one Hit, and B's prefix holds no object. Observed: the check never gets this far — it is killed at the 60 s per-check cap.
7. Or replay the check id in trace_ids.
