Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__s3__transcribe-streaming.post-call-analytics-redaction-output-without-a-redaction-type-is-rejected kms__s3__transcribe-streaming.post-call-analytics-stream-whose-role-cannot-put-objects-is-rejected kms__s3__transcribe-streaming.post-call-analytics-stream-whose-role-cannot-use-the-output-key-is-rejected
Issue-Key: kms__s3__transcribe-streaming.post-call-analytics-redaction-output-without-a-redaction-type-is-rejected|run#27|AwsCrtError|site.hostname, port, tls_connection_options=tls).result(cap)
Issue-Key: kms__s3__transcribe-streaming.post-call-analytics-stream-whose-role-cannot-put-objects-is-rejected|run#26|AwsCrtError|site.hostname, port, tls_connection_options=tls).result(cap)
Issue-Key: kms__s3__transcribe-streaming.post-call-analytics-stream-whose-role-cannot-use-the-output-key-is-rejected|run#26|AwsCrtError|site.hostname, port, tls_connection_options=tls).result(cap)
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.s3#AmazonS3 com.amazonaws.transcribestreaming#Transcribe
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# transcribe-streaming post-call-analytics endpoint fails TLS negotiation, so no streaming session can be opened (KMS-scoped checks)

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartCallAnalyticsStreamTranscription

## Description
Cause 1 of 1: the emulator's transcribe-streaming endpoint does not complete a TLS handshake for the bidirectional streaming client, so StartCallAnalyticsStreamTranscription can never be invoked.
AWS: StartCallAnalyticsStreamTranscription is an HTTP/2 bidirectional streaming operation served over TLS; the client (awscrt-based) negotiates TLS with ALPN h2 and then exchanges event-stream frames. Once connected, AWS refuses a redaction output without a redaction type, a data-access role that cannot PutObject to the output location, and a role that cannot use the output KMS key, each with a 400 BadRequestException naming the offending member. Smithy: the operation's input and output are event streams; the transport requirement is recorded behavior only.
Emulator: every attempt fails at connect time with awscrt.exceptions.AwsCrtError: AWS_IO_TLS_ERROR_NEGOTIATION_FAILURE: TLS (SSL) negotiation failed — the endpoint the emulator announces for this service does not negotiate TLS/h2 for this client, so not one of the three modeled refusals can be reached.
Why: no client can open a call-analytics stream at all; every validation and permission behaviour of the operation is unobservable, and a caller sees a transport error rather than the service's own refusal.
Fix: the transcribe-streaming service's endpoint/transport setup (TLS with HTTP/2 ALPN on the announced listener) in that service's handler wiring.
Traces: kms__s3__transcribe-streaming.post-call-analytics-redaction-output-without-a-redaction-type-is-rejected, kms__s3__transcribe-streaming.post-call-analytics-stream-whose-role-cannot-put-objects-is-rejected, kms__s3__transcribe-streaming.post-call-analytics-stream-whose-role-cannot-use-the-output-key-is-rejected.

## Evidence
All three checks end with awscrt.exceptions.AwsCrtError: AWS_IO_TLS_ERROR_NEGOTIATION_FAILURE: TLS (SSL) negotiation failed, raised while opening the call-analytics stream — the operation itself was never answered.

## Steps to Reproduce
1. Configure a KMS key, an output S3 bucket and a data-access role.
2. Call transcribe-streaming StartCallAnalyticsStreamTranscription against the emulator's announced endpoint with the awscrt-based streaming client.
3. The connection fails with AWS_IO_TLS_ERROR_NEGOTIATION_FAILURE before any request is served.
