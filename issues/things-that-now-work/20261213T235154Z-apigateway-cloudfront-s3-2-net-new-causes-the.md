Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudfront__s3.cloudfront-apigateway-viewer-protocol-policy-positive apigateway__cloudfront__s3.cli-cloudfront-invalidate-cache-after-s3-update apigateway__cloudfront__s3.cli-s3-cors-cloudfront-preflight-workflow apigateway__cloudfront__s3.cli-s3-sync-cloudfront-invalidate-workflow
Issue-Key: apigateway__cloudfront__s3.cloudfront-apigateway-viewer-protocol-policy-positive|_http_get#5|BadStatusLine|resp = conn.getresponse()
Issue-Key: apigateway__cloudfront__s3.cli-cloudfront-invalidate-cache-after-s3-update|_wait_for_cache_hit#27|Timeout|time.sleep(interval_s)
Issue-Key: apigateway__cloudfront__s3.cli-s3-cors-cloudfront-preflight-workflow|_poll_options#29|Timeout|time.sleep(interval_s)
Issue-Key: apigateway__cloudfront__s3.cli-s3-sync-cloudfront-invalidate-workflow|_wait_for_cache_hit#32|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.s3#AmazonS3
Issue-Commit: 4868b925efb4e0f59f262398da043d2618017df2

# apigateway__cloudfront__s3: 2 net-new causes — the edge aborts a plain-HTTP viewer request with a TLS fatal alert so redirect-to-https is unobservable, and the three CLI-driven S3→CloudFront workflows never converge

> _Note: this issue was identified against the code base at commit `4868b925efb4e0f59f262398da043d2618017df2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistribution

## Description
Two distinct root causes in the apigateway__cloudfront__s3 edge scenarios. Neither is marked ALREADY FILED or OWNED by the replay report (the four OWNED failures in this service — cloudfront-apigw-viewer-request-header-passthrough, cloudfront-s3-origin-mismatched-bucket-region-negative and the two s3-eventbridge negatives — are excluded).

Cause 1 of 2: a plain-HTTP viewer request to a distribution with ViewerProtocolPolicy=redirect-to-https is aborted with a TLS fatal alert instead of being redirected.
AWS: Smithy — `ViewerProtocolPolicy` is an enum with values `allow-all`, `https-only`, `redirect-to-https`. With `redirect-to-https`, CloudFront accepts the cleartext HTTP viewer request on the distribution's edge and answers it with a 301/302 Moved whose `Location` is the same URI re-schemed to https; the viewer then follows that redirect and the request is served normally by the API Gateway origin behind the behavior. The viewer always receives an HTTP response on the cleartext leg.
Emulator: the cleartext leg never produces an HTTP response. The connection is aborted after the bytes `15 03 03 00 02 02 32` — a TLS alert record (level fatal, description 50) — which `http.client` reports as `BadStatusLine: 2` because that is the printable tail of the alert payload it tried to parse as a status line. The edge listener therefore speaks TLS only.
Why: the whole protocol-upgrade contract is unreachable — a client cannot observe the redirect, cannot follow it, and any viewer arriving over HTTP (health checker, old client, redirect test) gets a transport failure rather than AWS's 301. The same transport fault is filed for another service's checks as 20261213T223504Z-cloudfront-dynamodb-lambda-the-distribution-s-edge-now.md, which carries only that service's two check ids and so does not own this one.
Fix: the CloudFront edge data-plane front door / distribution edge listener — accept cleartext HTTP on the published edge address and dispatch on the cache behavior's ViewerProtocolPolicy (emit the 301 with an https Location for redirect-to-https).
Traces: apigateway__cloudfront__s3.cloudfront-apigateway-viewer-protocol-policy-positive.

Cause 2 of 2: the three CLI-driven S3-behind-CloudFront workflows never converge — each consumes its entire per-check budget without reaching an assertion.
AWS: recorded behavior only. Each scenario is an ordinary CLI round trip against real services: (a) upload an object to S3, fetch it through a caching distribution, update the object, `aws cloudfront create-invalidation`, and the edge serves the new body once the invalidation completes; (b) `aws s3 sync` an updated file to the bucket behind a caching distribution, invalidate, and the edge serves the resynced body; (c) put a CORS configuration on the bucket and send a preflight OPTIONS through a distribution that forwards the CORS headers — the preflight is answered with the bucket's exact Access-Control-Allow-Origin and Access-Control-Allow-Methods values. All three complete in seconds against AWS. The checks declare the `aws` CLI through `require_tools("aws")`, which would have reported a missing tool rather than hanging, so the CLI is present and the hang is the emulator's.
Emulator: all three are killed at the 60.0 s per-check cap having reached no assertion — the edge/invalidation round trip never settles. These are not the checks owned by 20261029T175823Z-apigateway-cloudfront-s3-29-more-cloudfront-api-gateway.md or by 20261024T043741Z-apigateway-cloudfront-s3-five-more-cloudfront-api-gateway.md; neither of those open issues carries these three check ids.
Why: the entire publish-then-invalidate workflow — the single most common way a static site behind CloudFront is updated — produces no observable result, and a preflight through a distribution never returns the bucket's CORS values, so clients cannot verify cache refresh or browser access at all.
Fix: the CloudFront edge data plane (S3-origin fetch, cache-entry eviction on invalidation completion, and CORS header forwarding per the cache/origin-request policy) together with the invalidation completion path in CloudFront state.
Traces: apigateway__cloudfront__s3.cli-cloudfront-invalidate-cache-after-s3-update, apigateway__cloudfront__s3.cli-s3-sync-cloudfront-invalidate-workflow, apigateway__cloudfront__s3.cli-s3-cors-cloudfront-preflight-workflow.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (apigateway__cloudfront__s3 53/61, 8 failed; the other 4 failures are marked OWNED and excluded).

Cause 1:
  [error] apigateway__cloudfront__s3.cloudfront-apigateway-viewer-protocol-policy-positive
    File "client.py", line 343, in begin / version, status, reason = self._read_status()
    File "client.py", line 325, in _read_status / raise BadStatusLine(line)
    http.client.BadStatusLine:  2
  Expected: the cleartext HTTP GET to the edge is answered 301/302 with Location = the same URI with scheme https, and the followed redirect is served 200 from the API Gateway origin.
  Actual: no HTTP status line is ever read; the connection carries a TLS alert record (0x15 0x03 0x03 0x00 0x02 0x02 0x32 — fatal, description 50) whose printable tail ' 2' is what BadStatusLine reports. The identical byte sequence is visible in full in cloudfront.https-only-and-disallowed-method-rejected-at-edge: BadStatusLine('\x15\x03\x03\x00\x02\x022').

Cause 2:
  [mismatch] apigateway__cloudfront__s3.cli-cloudfront-invalidate-cache-after-s3-update — Error: Check timed out after 60.0s
  [mismatch] apigateway__cloudfront__s3.cli-s3-sync-cloudfront-invalidate-workflow   — Error: Check timed out after 60.0s
  [mismatch] apigateway__cloudfront__s3.cli-s3-cors-cloudfront-preflight-workflow    — Error: Check timed out after 60.0s
  All three declare require_tools("aws") (so the CLI was present — a missing tool is reported, not hung) and all three are GROUP="cli-workflow" scenarios whose asserted step is an edge fetch or an edge preflight.
  Expected: the post-invalidation GET through the edge returns the updated object body, and the preflight OPTIONS returns the bucket's exact Access-Control-Allow-Origin / Access-Control-Allow-Methods.
  Actual: no assertion is ever reached within the whole per-check budget.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout; replay the behavioral suite (simparity-behavioral-aws-v1).

Cause 1:
2. Create a REST API, deploy it, and create a CloudFront distribution with that API Gateway stage as a custom origin and a default cache behavior whose ViewerProtocolPolicy is redirect-to-https; wait for Deployed.
3. GET the published edge address over cleartext http:// — AWS answers 301/302 with an https Location; the emulator aborts the connection with a TLS fatal alert and no status line. Re-run apigateway__cloudfront__s3.cloudfront-apigateway-viewer-protocol-policy-positive.

Cause 2:
4. Create a bucket, put an object, and front it with a caching distribution; `aws s3 cp`/`aws s3 sync` an updated body, then `aws cloudfront create-invalidation --paths '/<key>'` and poll the edge for the new body. Re-run apigateway__cloudfront__s3.cli-cloudfront-invalidate-cache-after-s3-update and apigateway__cloudfront__s3.cli-s3-sync-cloudfront-invalidate-workflow.
5. `aws s3api put-bucket-cors` on the bucket, then send an OPTIONS preflight through the distribution with Origin and Access-Control-Request-Method set, and compare the returned Access-Control-Allow-Origin / Access-Control-Allow-Methods with the bucket's configuration. Re-run apigateway__cloudfront__s3.cli-s3-cors-cloudfront-preflight-workflow.
