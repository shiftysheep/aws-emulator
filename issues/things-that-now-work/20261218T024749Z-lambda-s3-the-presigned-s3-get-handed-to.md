Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__s3.nodejs22-global-fetch-tampered-presigned-url-rejected
Issue-Key: lambda__s3.nodejs22-global-fetch-tampered-presigned-url-rejected|_tamper#9|AssertionError|assert match, f"the presigned URL carries no signature (query keys {_query_keys(url)!r})"
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: 8d7c19d79747f7a8673131ab108f37a02984d986

# lambda__s3: the presigned S3 GET handed to a nodejs22.x handler carries the LEGACY SigV2 query credential, so a SigV4 signature can never be tampered with and S3's 403 SignatureDoesNotMatch is never exercised

> _Note: this issue was identified against the code base at commit `8d7c19d79747f7a8673131ab108f37a02984d986`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
One net-new root cause, surfaced by a behavioral check the suite lists under `### lambda__s3`. The suite did not mark it ALREADY FILED or OWNED, so it carries no replay key today.

Cause 1 of 1: a presigned GetObject URL generated against the endpoint this emulator announces for S3 is emitted in the LEGACY SigV2 query form instead of the SigV4 query form, so the scenario under test — S3 refusing a presigned GET whose signature was altered — is unreachable.

AWS: S3 presigns a GetObject for a modern SDK with the SigV4 query form — `X-Amz-Algorithm=AWS4-HMAC-SHA256`, `X-Amz-Credential`, `X-Amz-Date`, `X-Amz-Expires`, `X-Amz-SignedHeaders`, `X-Amz-Signature` (AWS General Reference, *Authenticating requests: using query parameters*; AmazonS3 2006-03-01, restXml, sigv4Name `s3`, `endpointResolution.endpointRuleSet: true`; `GetObject` models `Bucket`/`Key` as `@httpLabel @required` with `http {method: GET, uri: "/{Bucket}/{Key+}?x-id=GetObject", code: 200}` — the path-style fallback form only, the rule set being what moves the bucket into the authority). A fetch of the untouched URL serves the object with HTTP 200; a fetch of the same URL with one character of `X-Amz-Signature` changed is refused HTTP 403 with error code `SignatureDoesNotMatch` and the message `The request signature we calculated does not match the signature you provided. Check your key and signing method.` In that message every word is FIXED text — it carries no request- or state-derived variable part at all; the accompanying `<Resource>`/`<RequestId>` members are per-run values and are not part of the requirement. Botocore keeps the legacy signer and keeps path style when the configured endpoint authority is not a DNS name (recorded behavior only — that degradation is an SDK/endpoint-rules property, not a wire shape).

Emulator: the check puts an object, presigns a GET for it and alters the first character of the signature before handing both URLs to a `nodejs22.x` handler's global `fetch`. The presigned URL the SDK produces against the announced S3 endpoint carries only the legacy trio, so the tamper step aborts in setup: `AssertionError: the presigned URL carries no signature (query keys ['AWSAccessKeyId', 'Signature', 'Expires'])` (check_lambda__s3_nodejs22_global_fetch_tampered_presigned_url_rejected.py, `_tamper`). AWS would have produced `['X-Amz-Algorithm', 'X-Amz-Credential', 'X-Amz-Date', 'X-Amz-Expires', 'X-Amz-SignedHeaders', 'X-Amz-Signature']`. No function is created, no `Invoke` is issued and no request reaches the emulator's S3 front door, so there is no status, error code or message to quote on this path — the divergence is in the transport form of the announced endpoint. Hypothesis: the S3 listener advertises its bind address (an IP literal with a port) as the endpoint authority, and botocore, unable to treat an IP literal as a signing/DNS host, silently falls back from `s3v4` to the legacy `s3` signer. The emulator-side consequence is already recorded for OTHER checks in open issues 20261029T162908Z-lambda-the-sandbox-egress-check-can-never-be.md (IP-literal S3 endpoint, presigned URL degrading to path style and the legacy query form) and 20261027T190000Z-s3-legacy-query-credential-presigned-get.md (the framework authenticator refusing the legacy query form outright); neither carries this check's replay key, so a fixer who closes them and re-replays only their trace ids leaves this check failing. Note also that with the legacy form the check's outcome is not even stable: its tamper regex requires the first signature character to be `[0-9A-Za-z]`, while a URL-encoded base64 HMAC-SHA1 frequently begins `%2B`/`%2F`.

The requirement is NOT a particular host, port, bucket name, access key id, signature value or `Expires` instant — those are per-run environment values that merely fill the template. It is that (a) the announced S3 endpoint authority be a DNS-resolvable name so an SDK presigns with SigV4, (b) the presigned URL carry the `X-Amz-*` SigV4 query members, (c) the untouched URL serve the object with HTTP 200 and its exact bytes, and (d) the altered-signature URL be refused HTTP 403 `SignatureDoesNotMatch` with the fixed message above.

Why: a client relying on AWS's behavior gets two wrong answers. Any application that presigns an S3 URL and hands it to another component (a Lambda handler, a browser, a CDN origin, a webhook consumer) produces an `X-Amz-*` SigV4 URL in production but a legacy `AWSAccessKeyId`/`Signature`/`Expires` URL here, and the degradation is silent — no error, no warning. Worse, the entire negative class this check exists to verify (does S3 actually VERIFY a presigned signature, or does it serve the object to anyone who mangles the query string?) is never exercised, so a real signature-verification regression in the emulator's S3 front door would be indistinguishable from this setup failure.

Fix: the s3 crate's listener/front door and its endpoint announcement (the authority must be a DNS-resolvable name reachable from a Lambda execution environment), and the presigned-request path of its authentication layer, which must recognise and verify the SigV4 query form and refuse an altered signature with 403 `SignatureDoesNotMatch` and AWS's exact message.

Traces: lambda__s3.nodejs22-global-fetch-tampered-presigned-url-rejected.

## Evidence
Expected (AWS): `generate_presigned_url('get_object', ...)` returns a URL whose query keys are `['X-Amz-Algorithm', 'X-Amz-Credential', 'X-Amz-Date', 'X-Amz-Expires', 'X-Amz-SignedHeaders', 'X-Amz-Signature']`; the nodejs22.x handler's `fetch` of the untouched URL answers `{status: 200, body: <the object's exact bytes>}`, and its fetch of the same URL with one character of `X-Amz-Signature` replaced answers `{status: 403, code: 'SignatureDoesNotMatch', message: 'The request signature we calculated does not match the signature you provided. Check your key and signing method.'}`.

Actual (emulator): the check aborts in setup before any Lambda call:

  AssertionError: the presigned URL carries no signature (query keys ['AWSAccessKeyId', 'Signature', 'Expires'])

raised at check_lambda__s3_nodejs22_global_fetch_tampered_presigned_url_rejected.py line 87 in `_tamper`, called from line 64 in `run`. `CreateBucket` and `PutObject` both succeeded earlier in the check, so the object plane is not the defect; the defect is confined to the addressing/credential form of the announced S3 endpoint.

Fixed vs variable: the FIXED requirement is the set of `X-Amz-*` query members and, on the tampered fetch, HTTP 403 with code `SignatureDoesNotMatch` and the fully fixed message text quoted above. The host, port, bucket name, access key id, signature value and `Expires` epoch recorded in any single run are per-run values, not part of the requirement.

## Steps to Reproduce
Replay the behavioral suite and re-run exactly the check id in trace_ids: lambda__s3.nodejs22-global-fetch-tampered-presigned-url-rejected.

Manually:
1. Create a bucket (adding `CreateBucketConfiguration.LocationConstraint=<region>` when the region is not us-east-1) and `put_object(Bucket=<bucket>, Key='fetch/object.txt', Body=b'...', ContentType='text/plain')`.
2. `url = s3.generate_presigned_url('get_object', Params={'Bucket': <bucket>, 'Key': 'fetch/object.txt'}, ExpiresIn=600)` against the endpoint the emulator announces for S3.
3. Inspect the URL's query keys. AWS yields the `X-Amz-*` SigV4 query form; observe the emulator's endpoint yields `AWSAccessKeyId`, `Signature`, `Expires` instead.
4. Replace the first character of the signature with a different digit to build the tampered URL.
5. Create a `nodejs22.x` function whose handler `fetch`es both URLs and reports `{status, body}` for the good one and `{status, code, message}` parsed from the XML error for the tampered one; wait for `State=Active` and `Invoke` it with `{good, tampered}`.
6. Expect `good.status == 200` with the object's exact bytes, and `tampered.status == 403`, `tampered.code == 'SignatureDoesNotMatch'`, `tampered.message == 'The request signature we calculated does not match the signature you provided. Check your key and signing method.'` — currently unreachable because step 2 produces no SigV4 signature to tamper with.
