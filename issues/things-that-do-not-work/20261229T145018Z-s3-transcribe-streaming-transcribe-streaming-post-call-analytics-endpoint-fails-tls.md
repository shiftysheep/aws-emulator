Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__transcribe-streaming.post-call-analytics-flags-only-the-category-whose-rule-the-audio-matched s3__transcribe-streaming.post-call-analytics-records-the-call-audio-in-a-wav-file-beside-the-transcript s3__transcribe-streaming.post-call-analytics-rejects-a-data-access-role-that-cannot-write-the-output-location s3__transcribe-streaming.post-call-analytics-stores-the-session-transcript-in-the-output-location
Issue-Key: s3__transcribe-streaming.post-call-analytics-flags-only-the-category-whose-rule-the-audio-matched|_stream_call#11|AwsCrtError|where.hostname, port, tls_connection_options=tls).result(io_wait)
Issue-Key: s3__transcribe-streaming.post-call-analytics-records-the-call-audio-in-a-wav-file-beside-the-transcript|_stream_call#8|AwsCrtError|where.hostname, port, tls_connection_options=tls).result(io_wait)
Issue-Key: s3__transcribe-streaming.post-call-analytics-rejects-a-data-access-role-that-cannot-write-the-output-location|_stream_call#11|AwsCrtError|where.hostname, port, tls_connection_options=tls).result(io_wait)
Issue-Key: s3__transcribe-streaming.post-call-analytics-stores-the-session-transcript-in-the-output-location|_stream_call#8|AwsCrtError|where.hostname, port, tls_connection_options=tls).result(io_wait)
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.transcribestreaming#Transcribe
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# transcribe-streaming post-call-analytics endpoint fails TLS negotiation, so no streaming session can be opened

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartCallAnalyticsStreamTranscription

## Description
Cause 1 of 1: the emulator's transcribe-streaming endpoint does not complete a TLS handshake for the bidirectional streaming client, so StartCallAnalyticsStreamTranscription can never be invoked.
AWS: StartCallAnalyticsStreamTranscription is an HTTP/2 bidirectional streaming operation served over TLS; the awscrt-based client negotiates TLS with ALPN h2 and then exchanges event-stream frames. Once connected AWS flags only the category whose rule the audio matched, writes the session transcript (and, when configured, a WAV recording of the call audio) into the output location, and refuses a data-access role that cannot write that location with a 400 BadRequestException. Smithy: the operation's input and output are event streams; the transport requirement is recorded behavior only.
Emulator: every attempt fails at connect time with awscrt.exceptions.AwsCrtError: AWS_IO_TLS_ERROR_NEGOTIATION_FAILURE: TLS (SSL) negotiation failed, so none of the above is reachable.
Why: no client can open a call-analytics stream; the transcript and recording never appear in S3 and a caller sees a transport error instead of the service's own behaviour.
Fix: the transcribe-streaming service's endpoint/transport setup (TLS with HTTP/2 ALPN on the announced listener) in that service's handler wiring.
Traces: s3__transcribe-streaming.post-call-analytics-flags-only-the-category-whose-rule-the-audio-matched, s3__transcribe-streaming.post-call-analytics-records-the-call-audio-in-a-wav-file-beside-the-transcript, s3__transcribe-streaming.post-call-analytics-rejects-a-data-access-role-that-cannot-write-the-output-location, s3__transcribe-streaming.post-call-analytics-stores-the-session-transcript-in-the-output-location.

## Evidence
All four checks end with awscrt.exceptions.AwsCrtError: AWS_IO_TLS_ERROR_NEGOTIATION_FAILURE: TLS (SSL) negotiation failed while opening the call-analytics stream; the operation was never answered and no transcript or recording object was written.

## Steps to Reproduce
1. Create an output S3 bucket and a data-access role.
2. Call transcribe-streaming StartCallAnalyticsStreamTranscription against the emulator's announced endpoint with the awscrt-based streaming client.
3. The connection fails with AWS_IO_TLS_ERROR_NEGOTIATION_FAILURE before any request is served.
