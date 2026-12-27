Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__s3.nodejs22-global-fetch-tampered-presigned-url-rejected
Issue-Key: lambda__s3.nodejs22-global-fetch-tampered-presigned-url-rejected|_tamper#9|AssertionError|assert match, f"the presigned URL carries no signature (query keys {_query_keys(url)!r})"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: 527841332cc45e59b79a55c7171b67d27f927edc

# lambda__s3: a default-configured SDK client presigns S3 GetObject against the emulator with SigV2 query parameters (AWSAccessKeyId/Signature/Expires) instead of SigV4

> _Note: this issue was identified against the code base at commit `527841332cc45e59b79a55c7171b67d27f927edc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
Cause 1 of 1: a presigned S3 GetObject URL produced by a DEFAULT-configured SDK client talking to this emulator's S3 endpoint carries the legacy SigV2 query-string signature instead of AWS's SigV4 query-string signature. Failing check: lambda__s3.nodejs22-global-fetch-tampered-presigned-url-rejected.
AWS:      Smithy (com.amazonaws.s3#AmazonS3): GetObject is GET /{Bucket}/{Key+} and the service's auth scheme is sigv4; AWS S3 presigned URLs are SigV4 query-string presentations and carry the parameters X-Amz-Algorithm=AWS4-HMAC-SHA256, X-Amz-Credential, X-Amz-Date, X-Amz-Expires, X-Amz-SignedHeaders and X-Amz-Signature. Recorded behavior only for which scheme a default client resolves: against AWS, generate_presigned_url('get_object') with no explicit signature_version on an S3 client produces exactly those X-Amz-* parameters, and the URL is honoured inside its expiry window while a URL whose X-Amz-Signature has been altered is refused HTTP 403 with code SignatureDoesNotMatch and the message 'The request signature we calculated does not match the signature you provided. Check your key and signing method.' (fixed text; no variable parts).
Emulator: against this emulator the same default client resolves the legacy S3 (SigV2) query signature — the produced URL's query keys are ['AWSAccessKeyId', 'Signature', 'Expires'], with no X-Amz-Algorithm / X-Amz-Credential / X-Amz-Date / X-Amz-Expires / X-Amz-SignedHeaders / X-Amz-Signature at all. The check's own sibling that sets signature_version explicitly does get an X-Amz-* URL, so the divergence is in what the endpoint/auth metadata this emulator presents makes an unconfigured client choose. Hypothesis: the S3 endpoint's advertised auth scheme / signature-version metadata resolves to 's3' rather than 'sigv4', so every unconfigured SDK client presigns with SigV2.
Why:      a client that presigns with the SDK defaults — the normal case for application code and for in-Lambda SDK use — produces URLs in a scheme real S3 no longer mints, so nothing downstream that parses or validates a presigned URL behaves as it does against AWS: the X-Amz-Signature a browser, a CDN rule, a proxy or a test harness expects to find is simply absent, and the SignatureDoesNotMatch contract on a tampered URL cannot be exercised at all.
Fix:      the S3 service's advertised auth-scheme / signature-version metadata (the endpoint identity the emulator presents for the S3 endpoint), so that an SDK client with no explicit signature_version resolves sigv4 and presigns in SigV4 query form; and the query-string SigV4 verification path must honour such a URL and refuse an altered one with 403 SignatureDoesNotMatch and AWS's sentence for it.
Traces:   lambda__s3.nodejs22-global-fetch-tampered-presigned-url-rejected.

## Evidence
lambda__s3.nodejs22-global-fetch-tampered-presigned-url-rejected [mismatch]:
  File "check_lambda__s3_nodejs22_global_fetch_tampered_presigned_url_rejected.py", line 64, in run / tampered = _tamper(url)
  File "check_lambda__s3_nodejs22_global_fetch_tampered_presigned_url_rejected.py", line 87, in _tamper
  AssertionError: the presigned URL carries no signature (query keys ['AWSAccessKeyId', 'Signature', 'Expires'])

Expected: generate_presigned_url('get_object', ExpiresIn=600) on a default S3 client yields a URL whose query carries X-Amz-Algorithm=AWS4-HMAC-SHA256, X-Amz-Credential, X-Amz-Date, X-Amz-Expires, X-Amz-SignedHeaders and X-Amz-Signature; fetching it unchanged from a nodejs22.x handler answers 200 with the object's exact bytes, and fetching it with one character of X-Amz-Signature altered answers HTTP 403, Code SignatureDoesNotMatch, Message 'The request signature we calculated does not match the signature you provided. Check your key and signing method.'
Actual:   the URL carries only the SigV2 trio AWSAccessKeyId/Signature/Expires, so no X-Amz-Signature exists to alter and the refusal arm is never reached. (The bucket name, key and credential values are per-run; the requirement is the parameter SET of a SigV4 query presentation and the 403/SignatureDoesNotMatch/message triple on a tampered one.)

## Steps to Reproduce
1. CreateBucket and PutObject a small text object.
2. Build an S3 client with NO explicit signature_version (SDK defaults) pointed at the emulator's S3 endpoint, and call generate_presigned_url('get_object', Params={'Bucket': b, 'Key': k}, ExpiresIn=600).
3. Inspect the URL's query keys. Expected: X-Amz-Algorithm, X-Amz-Credential, X-Amz-Date, X-Amz-Expires, X-Amz-SignedHeaders, X-Amz-Signature. Observed: AWSAccessKeyId, Signature, Expires.
4. Deploy a nodejs22.x function and fetch(url) from it — expect 200 with the object's bytes; then alter one character of X-Amz-Signature and fetch again — expect 403 with Code SignatureDoesNotMatch and AWS's message for it.
5. Repeat step 2 with signature_version explicitly set to 's3v4' to confirm the scheme the default client resolved is the difference.
