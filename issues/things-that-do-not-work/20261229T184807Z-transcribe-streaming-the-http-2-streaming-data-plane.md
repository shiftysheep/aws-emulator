Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: transcribe-streaming.stream-transcription-ends-with-conflict-when-its-session-id-is-reused transcribe-streaming.call-analytics-stream-ends-with-conflict-when-its-session-id-is-reused transcribe-streaming.medical-stream-transcribes-its-audio-events-in-the-order-they-were-sent
Issue-Shape-Id: com.amazonaws.transcribestreaming#Transcribe
Issue-Key: transcribe-streaming.stream-transcription-ends-with-conflict-when-its-session-id-is-reused|__init__#3|AwsCrtError|target.hostname, port, tls_connection_options=tls).result(self._wait)
Issue-Key: transcribe-streaming.call-analytics-stream-ends-with-conflict-when-its-session-id-is-reused|__init__#3|AwsCrtError|target.hostname, port, tls_connection_options=tls).result(self._wait)
Issue-Key: transcribe-streaming.medical-stream-transcribes-its-audio-events-in-the-order-they-were-sent|__init__#3|AwsCrtError|target.hostname, port, tls_connection_options=tls).result(self._wait)
Issue-Finder-Service: com.amazonaws.transcribestreaming#Transcribe
Issue-Trace-Services: com.amazonaws.transcribestreaming#Transcribe
Issue-Commit: fd375a270861ac105777fef533f8a553a2122792

# transcribe-streaming: the HTTP/2 streaming data plane still fails TLS (no ALPN h2), so session-conflict and audio-ordering behaviour of all three Start*StreamTranscription operations is unreachable

> _Note: this issue was identified against the code base at commit `fd375a270861ac105777fef533f8a553a2122792`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartStreamTranscription

## Description
Cause 1 of 1: the TLS listener fronting the transcribe-streaming data-plane endpoint refuses the handshake for any client that offers ALPN protocol "h2", so the modeled HTTP/2 transport of StartStreamTranscription, StartMedicalStreamTranscription and StartCallAnalyticsStreamTranscription cannot be opened at all. Failing check ids for this cause: transcribe-streaming.stream-transcription-ends-with-conflict-when-its-session-id-is-reused, transcribe-streaming.call-analytics-stream-ends-with-conflict-when-its-session-id-is-reused, transcribe-streaming.medical-stream-transcribes-its-audio-events-in-the-order-they-were-sent.

AWS: all three operations are restJson1 POSTs carried over a bidirectional HTTP/2 connection. Smithy (services/service-com-amazonaws-transcribestreaming-transcribe/smithy-model/com-amazonaws-transcribestreaming-transcribe.json): StartStreamTranscription POST /stream-transcription (code 200), StartMedicalStreamTranscription POST /medical-stream-transcription (code 200), StartCallAnalyticsStreamTranscription POST /call-analytics-stream-transcription (code 200); each takes AudioStream @httpPayload @streaming @required up and a @httpPayload @streaming result stream down (TranscriptResultStream / MedicalTranscriptResultStream / CallAnalyticsTranscriptResultStream), with its settings bound as @httpHeader request headers (x-amzn-transcribe-language-code, -media-encoding, -sample-rate with @range 8000..48000, -specialty, -type, -session-id with @length 36 and the UUID @pattern) and echoed back as response headers together with RequestId -> x-amzn-request-id. So the client negotiates h2 over TLS, POSTs the route with those headers and x-amz-content-sha256: STREAMING-AWS4-HMAC-SHA256-EVENTS, writes signed vnd.amazon.eventstream frames (AudioEvent, plus a leading ConfigurationEvent for Call Analytics) and reads an application/vnd.amazon.eventstream response at HTTP 200.

The specific behaviours these three checks grade, which this failure blocks:
(a) Session reuse: ConflictException is modeled on all three operations (errorKind client, httpError 409) and its own model doc reads "A new stream started with the same session ID. The current stream has been terminated.". When a second stream is opened under the session id of a stream that is still live, AWS admits the newer stream at 200 (echoing the same x-amzn-transcribe-session-id) and terminates the OLDER stream by emitting, as the last message of its result stream, exactly one event-stream message of :message-type exception / :exception-type ConflictException whose Message is the fixed text "Another stream is in progress with the same session ID." (recorded behavior only for the fact that the refusal arrives on the stream rather than as an HTTP status; the message is AWS's fixed wording for that class and interpolates nothing from the request). The older stream carries no other exception event and none of the newer stream's words; the newer stream carries no exception at all and transcribes its own audio. Two streams under DIFFERENT session ids both run to completion.
(b) Audio ordering: a medical stream transcribes its AudioEvents strictly in arrival order, so the same two spoken sentences sent in swapped order come back with their pronunciation items and start offsets in swapped order (recorded behavior only).

Emulator: the TLS handshake fails before a single HTTP byte is exchanged. All three checks die inside their _Http2EventCall helper at crt_http.Http2ClientConnection.new(host, port, tls_connection_options=tls) with awscrt.exceptions.AwsCrtError: AWS_IO_TLS_ERROR_NEGOTIATION_FAILURE: TLS (SSL) negotiation failed. The only thing distinguishing these clients from the WebSocket checks of the same service — which DO complete TLS against the same host/port with the same harness trust material and receive HTTP answers (403/404) — is options.alpn_list = ["h2"]. So this is the emulator's listener refusing the h2 ALPN protocol, not a runner TLS problem. No status, no error code, no body, no stream message is ever produced, so none of the behaviour in (a) or (b) can be observed.

Why: HTTP/2 is the transport every AWS SDK event-stream client uses for streaming transcription (the WebSocket route is the browser/presigned path). A client sees a transport-level TLS failure indistinguishable from a wrong endpoint, an untrusted certificate or a dead host, with no AWS error code to branch on and no retry classification. Streaming transcription, medical dictation and Call Analytics streaming are entirely unusable, and the session-identity contract clients depend on (reusing a session id to take over a stream, and the older stream being ended with ConflictException rather than silently interleaving or leaking the other stream's words) can never be exercised.

Fix: the TLS front door for this service's data-plane endpoint must advertise and accept h2 in its ALPN list (and serve prior-knowledge h2), and behind it the three Start*StreamTranscription handlers must open the stream at 200 with the echoed @httpHeader settings and a x-amzn-request-id. The session-conflict rule belongs in the streaming session state for this service (a session-id registry keyed per operation family): admitting the newer stream, keeping the session id on it, and having the older stream's result-stream serializer emit one ConflictException exception message with the fixed text above as its final message before closing — with no cross-stream transcript leakage. Audio-event ordering belongs in the AudioStream consumer of the medical handler, which must transcribe frames in arrival order.

Note on scope: the open issue 20261217T080128Z-transcribe-streaming-the-http-2-data-plane-is.md describes this same ALPN h2 failure, but it carries the replay keys of five OTHER checks only (the medical echo/sample-rate pair and the three call-analytics attribution/configuration/category checks) and does not cover the three checks listed here, nor the session-conflict and audio-ordering behaviour they grade; the suite does not report these three as owned by it. Fixing the ALPN handshake alone will not pass them.

Traces: the three failing check ids in trace_ids, all aborting identically at Http2ClientConnection.new with AWS_IO_TLS_ERROR_NEGOTIATION_FAILURE.

## Evidence
Suite: transcribe-streaming 0/26 (0%), total 0/35.

Expected (all three checks): a TLS connection offering alpn_list=["h2"] completes with h2 selected; the POST of /stream-transcription, /medical-stream-transcription or /call-analytics-stream-transcription is answered HTTP 200 with content-type application/vnd.amazon.eventstream, the echoed x-amzn-transcribe-* settings headers (including the caller's session id) and an x-amzn-request-id.

Actual (all three), raised from awscrt before any HTTP exchange:
  File "_base.py", line 401, in __get_result
    raise self._exception
  awscrt.exceptions.AwsCrtError: AWS_IO_TLS_ERROR_NEGOTIATION_FAILURE: TLS (SSL) negotiation failed
from crt_http.Http2ClientConnection.new(...) in each check's _Http2EventCall, where the TLS context is built from the harness trust material (override_default_trust_store_from_path(ctx.http_verify), or verify_peer=False) and options.alpn_list = ["h2"].

Isolation: the same endpoint, same trust material, over HTTP/1.1 completes TLS — the WebSocket checks of this service receive HTTP responses (403 AccessDenied, 404 UnknownService). The sole difference is the h2 ALPN offer.

Blocked assertions the fix must then satisfy:
- stream-transcription-ends-with-conflict-when-its-session-id-is-reused (_ROUTE /stream-transcription): first stream opened and left with its input open answers 200; a second stream opened under the SAME session id answers 200 and transcribes its own line; the first stream's LAST message is exactly ('exception', 'ConflictException', 'Another stream is in progress with the same session ID.'), it carries no other exception event and none of the second stream's words; with DIFFERENT session ids both streams complete with no exception event.
- call-analytics-stream-ends-with-conflict-when-its-session-id-is-reused (_ROUTE /call-analytics-stream-transcription): identical conflict contract on the Call Analytics result stream — tail message ('exception','ConflictException','Another stream is in progress with the same session ID.'), exceptions == ['ConflictException'], no leaked UtteranceEvent text from the taking stream.
- medical-stream-transcribes-its-audio-events-in-the-order-they-were-sent (_ROUTE /medical-stream-transcription, settings x-amzn-transcribe-language-code=en-US, -media-encoding=pcm, -sample-rate=16000, -specialty, -type): the two sentences streamed in swapped order come back with their final pronunciation items and start offsets in swapped order.

Message breakdown for the conflict refusal: it is not an HTTP status on the new stream — the new stream is 200. It is one event-stream message on the OLDER stream, :message-type=exception, :exception-type=ConflictException, Message = "Another stream is in progress with the same session ID." — entirely fixed text, no value taken from the request or from state. Smithy classifies ConflictException as errorKind client / httpError 409, so an HTTP-level refusal of this situation would be 409 with code ConflictException; what the recording shows is the on-stream exception message above.

## Steps to Reproduce
1. Boot the emulator and resolve the transcribe-streaming data-plane endpoint (ctx.service_url("https://transcribestreaming.<region>.amazonaws.com")).
2. Build an awscrt TLS context for that host from the harness trust material with options.alpn_list = ["h2"] and call crt_http.Http2ClientConnection.new(host, port, tls_connection_options=tls).result(60).
   Observed: awscrt.exceptions.AwsCrtError: AWS_IO_TLS_ERROR_NEGOTIATION_FAILURE: TLS (SSL) negotiation failed.
   Expected: the handshake completes with h2 selected. Equivalently `openssl s_client -alpn h2 -connect <host>:<port>` should report `ALPN protocol: h2`.
3. Contrast: open an HTTP/1.1 TLS connection to the SAME host/port with the same trust material — TLS completes and the emulator answers HTTP, confirming the divergence is ALPN h2 on the listener.
4. Once h2 negotiates, POST /stream-transcription with x-amzn-transcribe-language-code=en-US, -media-encoding=pcm, -sample-rate=16000 and a UUID -session-id, content-type application/vnd.amazon.eventstream, x-amz-content-sha256=STREAMING-AWS4-HMAC-SHA256-EVENTS, and write signed AudioEvent frames WITHOUT the terminating empty frame so the stream stays live. Expect 200 with the echoed settings.
5. Open a SECOND POST of /stream-transcription with the SAME x-amzn-transcribe-session-id and stream a different sentence to completion. Expect: the second stream answers 200, echoes that session id and transcribes only its own words; the FIRST stream's result stream ends with exactly one exception message :exception-type=ConflictException, Message "Another stream is in progress with the same session ID." and then closes, with no other exception event and no words from the second stream.
6. Repeat step 5 using two DIFFERENT session ids: both streams must complete with no exception event.
7. Repeat steps 4-5 against /call-analytics-stream-transcription, each stream prefixed with a ConfigurationEvent mapping ChannelId 0 -> AGENT and 1 -> CUSTOMER and fed stereo audio: the same conflict contract must hold on the UtteranceEvent stream.
8. POST /medical-stream-transcription with -specialty=PRIMARYCARE, -type=DICTATION at 16000 Hz and stream two sentences as 200 ms AudioEvents, then the same two in swapped order: the final pronunciation items and their start offsets must come back in the order the audio was sent.
9. Re-replay the three check ids in trace_ids.
