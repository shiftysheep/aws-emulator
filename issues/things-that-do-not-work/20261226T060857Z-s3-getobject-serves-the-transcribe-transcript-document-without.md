Issue-Source: trace-sweep-divergence
Issue-Trace: transcribe-polly-speech-transcribed-to-s3-transcript
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: transcribe-polly-speech-transcribed-to-s3-transcript
Issue-Shape-Id: com.amazonaws.transcribe#Transcribe
Issue-Key: s3|GetObject|2xx->2xx|$.results.audio_segments[*].items[*]
Issue-Key: s3|GetObject|2xx->2xx|$.results.audio_segments[*].transcript
Issue-Related: 20261112T121939Z-s3-serves-the-transcribe-transcript-document-with-an.md
Issue-Finder-Service: com.amazonaws.transcribe#Transcribe
Issue-Trace-Services: com.amazonaws.transcribe#Transcribe
Issue-Commit: 299156d8e97f581c8fc2f42aeaeba3cd35b7ebe8

# s3 GetObject serves the Transcribe transcript document without its sentence-final punctuation token

> _Note: this issue was identified against the code base at commit `299156d8e97f581c8fc2f42aeaeba3cd35b7ebe8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
1 cause.

Cause 1 of 1: GetObject on the transcript document that a COMPLETED transcription job reports at Transcript.TranscriptFileUri answers 200 and the document now carries the spoken words, but the sentence-terminating PUNCTUATION token of the speech is dropped everywhere it should appear: it is missing from the transcript string, from results.items[] and from the per-segment copy of both in results.audio_segments[].

AWS: Smithy (s3, GetObject) — GET /{Bucket}/{Key+}, success code 200, output Body (httpPayload, streaming blob) served as the exact stored bytes, with the object's recorded ContentType -> Content-Type; modelled errors NoSuchKey (404) and InvalidObjectState (403). So S3's own contract here is only that the stored bytes come back unchanged — the SCHEMA of the transcript document is recorded behavior only, it is not modelled in the S3 model. The recording shows the document Amazon Transcribe writes to the job's output location: `results.transcripts[0].transcript` is the full text of the processed speech INCLUDING its punctuation; `results.items[]` holds one entry per token in order, where a token is either type 'pronunciation' (with alternatives[{confidence, content}] and start_time/end_time) or type 'punctuation' (with alternatives[{confidence, content}] and NO start/end times, because a punctuation mark occupies no audio); and `results.audio_segments[]` repeats, per segment, the segment's own transcript text and the ids of exactly the items it spans — so a segment that ends a sentence ends on the id of that sentence's punctuation item. AWS emits a punctuation item for every sentence boundary its engine detects, which is why the item count exceeds the word count and why the transcript string ends in a terminator rather than a bare word.

Emulator: status matches (200), body diverges. For a media file carrying one spoken sentence, $.results.transcripts[0].transcript is the word sequence with the terminating mark removed (recording: expected 'The quick brown fox jumps over the lazy dog.', got 'The quick brown fox jumps over the lazy dog'); $.results.items[9] — the trailing punctuation entry, expected {'id': 9, 'type': 'punctuation', 'alternatives': [{'confidence': '0.0', 'content': '.'}]} — is MISSING (got None), i.e. the items array stops at the last pronunciation token; $.results.audio_segments[0].transcript is the same de-punctuated string; and $.results.audio_segments[0].items[9], the segment's reference to that punctuation item's id, is missing. Fixed vs variable: the requirement is that a punctuation token the speech ends on appears as its own items[] entry of type 'punctuation' with no time bounds, that the transcript string and each audio_segments[].transcript include that mark, and that each segment's items[] list the ids it spans including it. The particular words, the id 9, the confidence '0.0', the bucket, key, job name and account id in the recording are this run's values and are NOT the requirement.

Why: a client that reads the transcript as text gets sentences run together with no terminator, so any downstream sentence segmentation, captioning, punctuation-sensitive NLP or diff against the expected transcript is wrong. A client that walks results.items to rebuild the text or to align timings sees an item stream one token short with no punctuation entries at all, and a client that walks results.audio_segments[].items to map segments onto items finds the segment's last id absent from the segment list, so the segment it reconstructs is shorter than the text AWS reports for it. The response is a successful 200 throughout, so nothing fails loudly — the loss is silent.

Fix: not GetObject's read path, which faithfully serves the stored bytes; the defect is on the WRITE side, in the transcript-document builder of the transcribe service (the `transcript_document` / `store_job_outputs` path reached from the transcription-job completion lifecycle, documented in services/service-com-amazonaws-transcribe-transcribe/src/state.rs, module header lines ~41-73, over the word stream that `speech_in_media` reads out of the stored samples). It must emit a punctuation token per detected sentence boundary as an items[] entry of type 'punctuation' (alternatives[{confidence, content}], no start_time/end_time), include that mark in results.transcripts[0].transcript, and include it in the segment transcript and item-id list of the audio_segments[] entry whose sentence it closes — and the same for the redacted-transcript copy built alongside it.

Related but NOT covering this cluster (replay reports owned_by empty for it): open issues 20261125T014745Z-s3-getobject-serves-the-transcribe-transcript-document-with.md, 20261112T121939Z-s3-serves-the-transcribe-transcript-document-with-an.md, 20261124T020651Z-s3-transcript-document-served-by-getobject-carries-an-empty.md and 20261202T055602Z-s3-getobject-returns-the-completed-job-s-transcript-document.md all describe the transcript document being served EMPTY (no words, no items, no audio_segments) on this same fixture and step; the document now carries its words and segments, and what remains diverging is only the punctuation token, which none of those issues' keys cover.

Traces: transcribe-polly-speech-transcribed-to-s3-transcript#task#6.

## Evidence
Fixture transcribe-polly-speech-transcribed-to-s3-transcript, step task#6, operation GetObject, service s3, expected status 200, actual status 200, verdict mismatch. Divergence key: service=s3|GetObject|status=200->200|keys=$.results.audio_segments[0].items[9],$.results.audio_segments[0].transcript,$.results.items[9],$.results.transcripts[0].transcript (affected_count 1).

Reported diffs:
- $.results.transcripts[0].transcript: value_mismatch — expected 'The quick brown fox jumps over the lazy dog.' (the spoken text WITH its terminator), got 'The quick brown fox jumps over the lazy dog'.
- $.results.items[9]: missing — expected {'id': 9, 'type': 'punctuation', 'alternatives': [{'confidence': '0.0', 'content': '.'}]}, got None.
- $.results.audio_segments[0].transcript: value_mismatch — expected 'The quick brown fox jumps over the lazy dog.', got 'The quick brown fox jumps over the lazy dog'.
- $.results.audio_segments[0].items[9]: missing — expected the id 9 of that punctuation item in the segment's item-id list, got None.

Smithy consulted: s3 GetObject — GET /{Bucket}/{Key+}, code 200, output Body httpPayload/streaming, ContentType -> Content-Type, errors NoSuchKey (404) / InvalidObjectState (403). The transcript document's own schema is recorded behavior only.

## Steps to Reproduce
1. Create a bucket and PutObject an audio file carrying one spoken sentence into it (e.g. synthesized with Polly).
2. Call StartTranscriptionJob with Media.MediaFileUri pointing at that object and an output location.
3. Poll GetTranscriptionJob until TranscriptionJobStatus is COMPLETED and read Transcript.TranscriptFileUri.
4. GetObject that bucket/key and parse the JSON body.
5. Observed: 200 whose results.transcripts[0].transcript ends on the last word with no terminating punctuation, whose results.items[] contains only pronunciation entries (the trailing type 'punctuation' entry is absent), and whose results.audio_segments[0] repeats the de-punctuated transcript and omits that item's id from its items list. Expected: the terminator present in the transcript string and in each audio_segments[].transcript, plus an items[] entry of type 'punctuation' with alternatives[{confidence, content}] and no start_time/end_time, referenced by the id list of the segment it closes.
Replay: transcribe-polly-speech-transcribed-to-s3-transcript#task#6.
