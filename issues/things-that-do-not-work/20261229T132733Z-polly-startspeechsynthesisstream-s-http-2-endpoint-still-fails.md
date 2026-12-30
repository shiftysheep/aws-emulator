Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: polly.synthesis-stream-input-ended-without-close-stream-event-rejected polly.synthesis-stream-joins-text-split-across-events-into-audio-and-one-closed-event
Issue-Shape-Id: com.amazonaws.polly#Parrot_v1
Issue-Key: polly.synthesis-stream-input-ended-without-close-stream-event-rejected|_synthesis_stream#2|AwsCrtError|url.hostname, port, tls_connection_options=tls).result(wait_s)
Issue-Key: polly.synthesis-stream-joins-text-split-across-events-into-audio-and-one-closed-event|_synthesis_stream#2|AwsCrtError|url.hostname, port, tls_connection_options=tls).result(wait_s)
Issue-Finder-Service: com.amazonaws.polly#Parrot_v1
Issue-Trace-Services: com.amazonaws.polly#Parrot_v1
Issue-Commit: e93b2fbe652c22db6c6861b1d10559dcccb68c97

# polly: StartSpeechSynthesisStream's HTTP/2 endpoint still fails TLS negotiation, so the no-CloseStream refusal and the split-text joining contracts are never reached

> _Note: this issue was identified against the code base at commit `e93b2fbe652c22db6c6861b1d10559dcccb68c97`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSpeechSynthesisStream

## Description
Cause 1 of 1: the TLS listener serving Polly's bidirectional synthesis stream never completes a handshake with an HTTP/2 event-stream client, so no StartSpeechSynthesisStream contract can be graded at all.
AWS: Smithy: StartSpeechSynthesisStream POST /v1/synthesisStream, required headers x-amzn-Engine / x-amzn-OutputFormat / x-amzn-VoiceId, an input ActionStream (@streaming, httpPayload) and an output EventStream (@streaming, httpPayload); modelled errors ValidationException(400), ResourceNotFoundException(404), ConflictException(409), ServiceQuotaExceededException(402), ThrottlingException(400), ServiceFailureException(500). The operation is an application/vnd.amazon.eventstream bidirectional stream, which the SDK carries over HTTP/2, so the endpoint must complete a TLS handshake advertising ALPN h2 before any event is exchanged. Once connected, AWS (a) refuses an input stream whose text events end without a CloseStreamEvent rather than hanging or closing silently, and (b) joins text delivered across several TextEvents into one synthesis, emitting audio events and exactly one StreamClosedEvent for the whole input.
Emulator: the handshake itself fails. Both checks die in the awscrt HTTP/2 client with `awscrt.exceptions.AwsCrtError: AWS_IO_TLS_ERROR_NEGOTIATION_FAILURE: TLS (SSL) negotiation failed` before any request headers are sent, so neither the end-of-input refusal nor the split-text joining behaviour is ever observed. (Open issue 20261127T095437Z-polly-startspeechsynthesisstream-is-unreachable-the-tls-listener-fails.md and 20261201T220009Z-polly-startspeechsynthesisstream-cannot-be-opened-by-an-http.md describe the same unreachable listener but carry the replay keys of other checks only; these two checks are not covered by either and need their replay keys recorded.)
Why: a client cannot open a synthesis stream at all — the SDK surfaces a transport error rather than any Polly response, so every streaming-synthesis application fails at connect time and none of the stream's own semantics (input-termination refusal, multi-event text joining, StreamClosedEvent accounting) can be exercised.
Why (contract behind the gate): once the stream opens, an input that ends without CloseStreamEvent must be refused with Polly's own modelled error rather than left open, and text split across TextEvents must be synthesized as one utterance with a single StreamClosedEvent — neither can be verified while the handshake fails.
Fix: the TLS/ALPN configuration of the listener that serves /v1/synthesisStream (it must negotiate h2 for event-stream clients), and then the StartSpeechSynthesisStream handler's action-stream termination and text-accumulation logic.
Traces: polly.synthesis-stream-input-ended-without-close-stream-event-rejected, polly.synthesis-stream-joins-text-split-across-events-into-audio-and-one-closed-event

## Evidence
Expected: an HTTP/2 connection to the emulator's Polly endpoint completes TLS (ALPN h2), StartSpeechSynthesisStream is accepted on POST /v1/synthesisStream with x-amzn-Engine/x-amzn-OutputFormat/x-amzn-VoiceId, and the event stream is exchanged — after which the input ended without a CloseStreamEvent is refused with a modelled Polly error, and text split across TextEvents yields audio events plus exactly one StreamClosedEvent.

Actual (both checks, raised from the awscrt connection future before any request is written):
  File "_base.py", line 401, in __get_result
    raise self._exception
  awscrt.exceptions.AwsCrtError: AWS_IO_TLS_ERROR_NEGOTIATION_FAILURE: TLS (SSL) negotiation failed

No HTTP status, no Polly error code and no event-stream frame is produced; the failure is at the transport layer of the emulator's own listener.

## Steps to Reproduce
1. Build and boot the emulator.
2. With an awscrt HTTP/2 client (awscrt.http), open a TLS connection to the emulator's Polly endpoint and request ALPN h2.
3. Send a SigV4-signed POST /v1/synthesisStream carrying x-amzn-Engine, x-amzn-OutputFormat and x-amzn-VoiceId, then write an application/vnd.amazon.eventstream ActionStream.
4. Observe the connection future raises AWS_IO_TLS_ERROR_NEGOTIATION_FAILURE instead of completing the handshake.
5. The two graded contracts behind it: (a) end the input stream after TextEvents WITHOUT a CloseStreamEvent and expect Polly's refusal; (b) send one sentence split across several TextEvents then CloseStreamEvent and expect the joined audio plus exactly one StreamClosedEvent.
