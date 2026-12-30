Issue-Source: trace-sweep-divergence
Issue-Trace: transcribe-sync-transcribe-audio-speech
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: transcribe-sync-transcribe-audio-speech
Issue-Shape-Id: com.amazonaws.transcribe#Transcribe
Issue-Key: s3|GetObject|2xx->2xx|$.TranscriptResponse
Issue-Related: 20261125T014745Z-s3-getobject-serves-the-transcribe-transcript-document-with.md
Issue-Finder-Service: com.amazonaws.transcribe#Transcribe
Issue-Trace-Services: com.amazonaws.transcribe#Transcribe
Issue-Commit: 5fe00ab4708bd52ae7e90c479cd5ca5b9f7fb51c

# s3 GetObject serves the sync TranscribeAudio output document with no TranscriptResponse and the wrong content type

> _Note: this issue was identified against the code base at commit `5fe00ab4708bd52ae7e90c479cd5ca5b9f7fb51c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
Reading back the transcript document that synchronous TranscribeAudio wrote to S3 diverges in two ways at the same step; both must be closed.

Cause 1 of 2: the stored object has no TranscriptResponse at all (fixture transcribe-sync-transcribe-audio-speech, step task#6).
AWS: Smithy (transcribe): TranscribeAudio input/output member OutputConfiguration -> SyncOutputConfiguration.OutputMediaFileUri, documented as "The Amazon S3 location where you want your transcript written... If the location ends with an object key, Amazon Transcribe writes the transcript to that key", and "In a response, this is the location where Amazon Transcribe wrote your transcript." Recorded behavior for the document itself: a GetObject of that key returns 200 with a JSON body whose top-level member is TranscriptResponse, carrying Metadata (MediaFormat, MediaSampleRateHertz) and Results with the Transcript string and one Items entry per recognized token. The document is the same TranscriptResponse structure the API returns, persisted at the requested key.
Emulator: GetObject answers 200, but the body has no TranscriptResponse member whatsoever (replay: `$.TranscriptResponse: missing (expected {...}, got None)`). An object exists at the key and is served, but it does not contain the transcript document.
Why: the documented hand-off for the synchronous path is "write the transcript to S3, then read it from S3". A client that follows it gets a 200 and a body with no TranscriptResponse, so every downstream reader - indexing, captioning, review tooling - fails to parse or finds nothing, with no error anywhere in the chain to indicate the transcript was never written.
Fix: the object the TranscribeAudio handler persists to OutputConfiguration.OutputMediaFileUri (the handler's output-writing step and the state it stores) - the key must hold the serialized TranscriptResponse document, so that s3 GetObject serves it.
Traces: transcribe-sync-transcribe-audio-speech#task#6.

Cause 2 of 2: GetObject returns the wrong Content-Type for that object (same fixture and step).
AWS: recorded behavior only - the model binds no content type to this object's payload. The recording shows GetObject of the transcript key answering with response header content-type: application/octet-stream. That value is fixed text for this object class; nothing in it varies per request.
Emulator: returns content-type: binary/octet-stream (replay: `$headers.content-type: value_mismatch (expected 'application/octet-stream', got 'binary/octet-stream')`).
Why: content-type is what a client dispatches on when it decides how to decode a GET body. A client or proxy that matches the recorded application/octet-stream - or treats binary/octet-stream as an unknown legacy type - takes a different decoding path than it does against AWS, and content-type is also covered by the signed/compared response surface, so caches and conformance checks diverge on an otherwise successful read.
Fix: s3 GetObject's response serializer / the stored object metadata for the content type it defaults to when serving an object stored without an explicit one.
Traces: transcribe-sync-transcribe-audio-speech#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture transcribe-sync-transcribe-audio-speech, step task#6, operation GetObject, expected status 200 / actual 200:
  $.TranscriptResponse: missing (expected {'Metadata': {'MediaFormat': 'mp3', 'MediaSampleRateHertz': 22050}, 'Results': {'Items': [{'Content': 'Please', 'EndTime': 0.36, 'Id': 0, 'StartTime': 0.08}, ... {'Content': '.', 'Id': 9}], 'Transcript': 'Please send 12 boxes to the north office today.'}}, got None)
  $headers.content-type: value_mismatch (expected 'application/octet-stream', got 'binary/octet-stream')

The words, times, media format and sample rate above are this recording's audio and are not themselves requirements; the requirement is that the object served at the transcript key is the TranscriptResponse document produced for that request.

This cluster reported stub_path "" and owned_by [] - no already-filed issue carries its replay key. Open issues 20261112T121939Z-s3-serves-the-transcribe-transcript-document-with-an.md, 20261125T014745Z-s3-getobject-serves-the-transcribe-transcript-document-with.md and 20261202T055602Z-s3-getobject-returns-the-completed-job-s-transcript-document.md all concern the asynchronous transcription job's transcript document (the results/transcripts/items/audio_segments schema); this divergence is the synchronous TranscribeAudio output document (top-level TranscriptResponse) and is not covered by them.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Replay fixture transcribe-sync-transcribe-audio-speech to step task#6: synthesize speech to S3, call transcribe TranscribeAudio with OutputConfiguration.OutputMediaFileUri set to an s3:// key, then s3 GetObject that key.
4. Observe the 200 response: the JSON body contains no TranscriptResponse member, and the content-type response header is binary/octet-stream instead of application/octet-stream.
