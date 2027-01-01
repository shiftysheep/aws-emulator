Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis-video-media.get-media-continuation-token-over-max-length-rejected
Issue-Shape-Id: com.amazonaws.kinesisvideomedia#AWSAcuityInletService
Issue-Key: kinesis-video-media.get-media-continuation-token-over-max-length-rejected|run#9|AssertionError|assert re.match(r"^https://[^/]+", endpoint), f"GetDataEndpoint returned {endpoint!r}"
Issue-Finder-Service: com.amazonaws.kinesisvideomedia#AWSAcuityInletService
Issue-Trace-Services: com.amazonaws.kinesisvideomedia#AWSAcuityInletService
Issue-Commit: 15f8ed6b14eb51ddac8be34e75b10203cda2a31d

# kinesis-video-media: GetDataEndpoint returns a DataEndpoint with an http:// scheme, so the data-plane endpoint AWS always announces over TLS is announced in the clear

> _Note: this issue was identified against the code base at commit `15f8ed6b14eb51ddac8be34e75b10203cda2a31d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDataEndpoint

## Description
Cause 1 of 1: the DataEndpoint the emulator hands back for APIName=GET_MEDIA is not an https URL.

AWS: Smithy: GetDataEndpoint (kinesisvideo, 2017-09-30) output member GetDataEndpointOutput$DataEndpoint is documented as "The endpoint value. To read data from the stream or to write data to it, specify this endpoint in your application." The model does not spell out the scheme, so this is recorded behavior: every DataEndpoint real AWS returns for GET_MEDIA (and for the other APINames) is an absolute URL whose scheme is https — of the form https://<host>, where only the host part is environment/account specific. That is the string a caller feeds straight into an SDK client as its endpoint, and AWS never announces a data endpoint that is not TLS-protected.

Emulator: GetDataEndpoint(StreamName=<name>, APIName="GET_MEDIA") returns DataEndpoint 'http://127.0.0.1:36963' — an http:// scheme. Only the scheme is the divergence being reported here; the host and port are properties of where the emulator is reached and are not part of the requirement. The behavioral check asserts only `re.match(r"^https://[^/]+", endpoint)` and fails with "GetDataEndpoint returned 'http://127.0.0.1:<port>'".

Why: a client that takes DataEndpoint at face value — the documented way to reach the data plane — is told to talk to the service over plaintext, so it sends SigV4-signed requests (and media) unencrypted, and any client or SDK configuration that requires an https endpoint (TLS-only transports, endpoint validation, proxies that reject non-TLS AWS endpoints) rejects the value outright. The scheme is also the one part of the returned URL a test can assert portably, so a suite written against AWS fails here. A knock-on effect: this check never gets to exercise what it was written for — GetMedia's ContinuationToken length bound (a 128-character token must pass @length and be refused InvalidArgumentException "Invalid version :  <token>", a 129-character one must be refused ValidationException "1 validation error detected: Value at 'startSelector.continuationToken' failed to satisfy constraint: Member must have length less than or equal to 128") — so that behavior remains unverified behind this abort and may hide further divergence.

Fix: the kinesisvideo GetDataEndpoint handler's endpoint composition (the code that builds the DataEndpoint string from the emulator's own advertised address) must announce the endpoint with the https scheme, as AWS does, rather than echoing the plaintext listener URL.

Traces: kinesis-video-media.get-media-continuation-token-over-max-length-rejected. Neither open kinesis-video-media issue covers this: 20261229T191823Z-kinesis-video-media-getmedia-startselector-validation-continuation-token.md bundles five GetMedia StartSelector/fragment-number causes (its checks are marked OWNED and were skipped here) and reaches the data plane through this same endpoint without asserting its scheme, and 20261229T160451Z-kinesis-video-media-kms-kinesis-video-media-getmedia-on-a-cmk-stream.md is the KMS error-tag issue.

## Evidence
kinesis-video-media.get-media-continuation-token-over-max-length-rejected, at check line 76 (immediately after CreateStream + DescribeStream reached ACTIVE):
  request:  kinesisvideo GetDataEndpoint(StreamName=<sim2real-kvm-toklen-...>, APIName="GET_MEDIA")
  expected: DataEndpoint matching ^https://[^/]+  (AWS returns an https:// URL; the host after the scheme is environment specific and not asserted)
  actual:   DataEndpoint 'http://127.0.0.1:36963'  -> AssertionError: GetDataEndpoint returned 'http://127.0.0.1:36963'
The control-plane call itself succeeds (HTTP 200) and the earlier CreateStream StreamARN matched arn:aws:kinesisvideo:<region>:<account>:stream/<name>/<n>, so the only divergence in the response is the scheme of DataEndpoint. Because the check aborts here, the two GetMedia ContinuationToken assertions that follow (128-char token -> InvalidArgumentException "Invalid version :  <token>"; 129-char token -> ValidationException "1 validation error detected: Value at 'startSelector.continuationToken' failed to satisfy constraint: Member must have length less than or equal to 128") were never evaluated.

## Steps to Reproduce
1. kinesisvideo CreateStream(StreamName=<unique>, DataRetentionInHours=1).
2. Poll DescribeStream(StreamName=<name>) until StreamInfo.Status == ACTIVE.
3. Call kinesisvideo GetDataEndpoint(StreamName=<name>, APIName="GET_MEDIA") and read DataEndpoint.
4. Observe the value begins with 'http://' instead of 'https://' (assert re.match(r"^https://[^/]+", endpoint) fails).
5. Replay kinesis-video-media.get-media-continuation-token-over-max-length-rejected to confirm, which then also exercises the GetMedia ContinuationToken length bounds it is blocked on.
