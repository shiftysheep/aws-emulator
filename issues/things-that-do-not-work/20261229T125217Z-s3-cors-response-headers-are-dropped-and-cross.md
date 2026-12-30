Issue-Source: trace-sweep-divergence
Issue-Trace: s3-cors-configuration-preflights-and-origin-requests
Issue-Step: task#48
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-cors-configuration-preflights-and-origin-requests s3-cors-preflights-without-origin-and-origin-on-heads-puts-and-misses
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|PutObject|2xx->4xx|$headers.access-control-allow-credentials
Issue-Key: s3|PutObject|2xx->4xx|$headers.access-control-allow-methods
Issue-Key: s3|PutObject|2xx->4xx|$headers.access-control-allow-origin
Issue-Key: s3|PutObject|2xx->4xx|$headers.access-control-expose-headers
Issue-Key: s3|PutObject|2xx->4xx|$headers.access-control-max-age
Issue-Key: s3|PutObject|2xx->4xx|$headers.vary
Issue-Key: s3|GetObject|4xx->4xx|$headers.access-control-allow-credentials
Issue-Key: s3|GetObject|4xx->4xx|$headers.access-control-allow-methods
Issue-Key: s3|GetObject|4xx->4xx|$headers.access-control-allow-origin
Issue-Key: s3|GetObject|4xx->4xx|$headers.access-control-expose-headers
Issue-Key: s3|GetObject|4xx->4xx|$headers.access-control-max-age
Issue-Key: s3|GetObject|4xx->4xx|$headers.vary
Issue-Key: s3|HeadObject|4xx->4xx|$headers.access-control-allow-credentials
Issue-Key: s3|HeadObject|4xx->4xx|$headers.access-control-allow-methods
Issue-Key: s3|HeadObject|4xx->4xx|$headers.access-control-allow-origin
Issue-Key: s3|HeadObject|4xx->4xx|$headers.access-control-expose-headers
Issue-Key: s3|HeadObject|4xx->4xx|$headers.access-control-max-age
Issue-Key: s3|HeadObject|4xx->4xx|$headers.vary
Issue-Related: 20261128T022809Z-s3-rejects-every-signed-request-that-carries-an.md
Issue-Related: 20261128T022809Z-s3-rejects-signed-requests-whose-header-values-carry.md
Issue-Related: 20261217T210340Z-s3-sse-c-header-validation-returns-the-wrong.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: ad06bd777a4b36a63018d4fbd947fd9ebaa969f2

# s3 CORS response headers are dropped and cross-origin object requests refused

> _Note: this issue was identified against the code base at commit `ad06bd777a4b36a63018d4fbd947fd9ebaa969f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutObject

## Description
A signed object request carrying an Origin header that the bucket's CORS configuration allows is refused outright, and no Access-Control-* response headers are produced on any path. 4 causes.

Cause 1 of 4: PutObject with an allowed Origin.
  AWS: recorded behavior only (CORS is not expressed in the Smithy operation model). Recording: 200, and the response additionally carries Access-Control-Allow-Origin set to the request's Origin, Access-Control-Allow-Methods and Access-Control-Expose-Headers from the matching CORSRule, Access-Control-Max-Age from the rule's MaxAgeSeconds, Access-Control-Allow-Credentials 'true', and a Vary header - alongside the normal ETag and x-amz-server-side-encryption.
  Emulator: 403 Code 'AccessDenied', Message 'Requests a browser sends from another site are refused', and none of the Access-Control-* headers.
  Why: a browser upload to a bucket whose CORS configuration explicitly allows the origin fails; the message is also not AWS wording for any S3 error class.
  Fix: the CORS evaluation in the request pipeline must match the Origin against the bucket's CORSConfiguration and allow the request, and the response serializer must emit the Access-Control-* / Vary headers for matched origins.
  Traces: s3-cors-configuration-preflights-and-origin-requests#task#48 (5 affected steps)

Cause 2 of 4: GetObject for an absent key with an allowed Origin.
  AWS: recorded behavior only. Recording: 404 Code 'NoSuchKey', Message 'The specified key does not exist.' (fixed text) with Error.Key set to the requested key, and the Access-Control-* headers still present on the 404 - AWS applies CORS to error responses too.
  Emulator: 403 AccessDenied 'Requests a browser sends from another site are refused', no Error.Key, no Access-Control-* headers.
  Why: the browser sees an opaque CORS failure instead of a readable 404, and the Key member that identifies the missing object is lost.
  Fix: the CORS gate must not pre-empt the key lookup, and the error serializer must carry the Access-Control-* headers.
  Traces: s3-cors-configuration-preflights-and-origin-requests#task#54 (3 affected steps)

Cause 3 of 4: GetObject for an absent key under a second allowed origin pattern.
  AWS: recording: 404 NoSuchKey with Error.Key and the Access-Control-Allow-Origin/Allow-Methods/Allow-Credentials/Vary headers for that origin.
  Emulator: 403 AccessDenied with none of them.
  Why: the wildcard/sub-domain origin form is also not matched, so a second CORSRule shape is unserved.
  Fix: the origin-matching in the CORS evaluation (it must honour every AllowedOrigin pattern of every rule).
  Traces: s3-cors-preflights-without-origin-and-origin-on-heads-puts-and-misses#task#41

Cause 4 of 4: HeadObject for an absent key with an allowed Origin.
  AWS: recording: 404 (no body, as HEAD) still carrying Access-Control-Allow-Origin, Access-Control-Allow-Methods, Access-Control-Expose-Headers, Access-Control-Max-Age, Access-Control-Allow-Credentials and Vary.
  Emulator: 403 with none of them.
  Why: a browser HEAD probe cannot distinguish 'missing' from 'forbidden'.
  Fix: as causes 2-3, on the HeadObject path.
  Traces: s3-cors-preflights-without-origin-and-origin-on-heads-puts-and-misses#task#43

Related open issue that does NOT cover these four (it owns the GetObject/HeadObject success-path clusters only): 20261217T091649Z-s3-object-reads-carrying-an-origin-header-are.md.

## Evidence
Replay clusters index 39,44,52,54 (service 's3', verdict 'mismatch', owned_by empty, stub_path empty).

PutObject, s3-cors-configuration-preflights-and-origin-requests#task#48: status expected 200, got 403; access-control-allow-origin (expected the request Origin), access-control-allow-methods, access-control-expose-headers, access-control-max-age ('600' in the recording), access-control-allow-credentials ('true'), vary, etag and x-amz-server-side-encryption all missing.
GetObject, ...#task#54: status expected 404, got 403; Code expected 'NoSuchKey', got 'AccessDenied'; Message expected 'The specified key does not exist.', got 'Requests a browser sends from another site are refused'; $.Error.Key missing; all access-control-* headers and vary missing.
GetObject, s3-cors-preflights-without-origin-and-origin-on-heads-puts-and-misses#task#41: same expected/actual pair for the second allowed origin.
HeadObject, ...#task#43: status expected 404, got 403; access-control-allow-origin/-methods/-expose-headers/-max-age/-allow-credentials and vary missing.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture s3-cors-configuration-preflights-and-origin-requests (it puts a CORSConfiguration first) and compare steps task#48 and task#54.
3. Replay fixture s3-cors-preflights-without-origin-and-origin-on-heads-puts-and-misses and compare steps task#41 and task#43.
