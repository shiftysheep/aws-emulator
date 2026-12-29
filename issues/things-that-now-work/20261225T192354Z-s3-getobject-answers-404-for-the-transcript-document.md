Issue-Source: trace-sweep-divergence
Issue-Trace: transcribe-polly-speech-transcribed-to-s3-transcript
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: transcribe-polly-speech-transcribed-to-s3-transcript
Issue-Shape-Id: com.amazonaws.transcribe#Transcribe
Issue-Key: s3|GetObject|2xx->4xx|$.accountId
Issue-Key: s3|GetObject|2xx->4xx|$.jobName
Issue-Key: s3|GetObject|2xx->4xx|$.results
Issue-Key: s3|GetObject|2xx->4xx|$.status
Issue-Related: 20261128T022809Z-s3-rejects-signed-requests-whose-header-values-carry.md
Issue-Related: 20261206T145629Z-s3-getobject-of-a-multipart-assembled-object-answers.md
Issue-Finder-Service: com.amazonaws.transcribe#Transcribe
Issue-Trace-Services: com.amazonaws.transcribe#Transcribe
Issue-Commit: ed8ee16c1b9c85064ac97824db71d0c94de45e20

# s3 GetObject answers 404 for the transcript document a COMPLETED transcription job reports at TranscriptFileUri

> _Note: this issue was identified against the code base at commit `ed8ee16c1b9c85064ac97824db71d0c94de45e20`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
1 cause.

Cause 1 of 1: GetObject on the transcript document whose address a COMPLETED transcription job reports in Transcript.TranscriptFileUri answers 404 instead of 200 — the object is not present in the object store at all, so the canonical speech-to-text workflow dead-ends at the fetch. Fixture transcribe-polly-speech-transcribed-to-s3-transcript, step task#6.

AWS: Smithy (s3, GetObject) — GET /{Bucket}/{Key+}, success code 200 with Body as the httpPayload streaming blob plus the object's stored metadata headers (ContentType -> Content-Type, ETag -> ETag, AcceptRanges -> accept-ranges, LastModified -> Last-Modified, ChecksumCRC64NVME -> x-amz-checksum-crc64nvme and ChecksumType -> x-amz-checksum-type, httpChecksum responseAlgorithms listing CRC64NVME first, ServerSideEncryption -> x-amz-server-side-encryption); modelled errors NoSuchKey (httpError 404) and InvalidObjectState (403). S3's contract is that a key which EXISTS is answered 200 with the stored bytes and the headers recorded at write time, and that NoSuchKey/404 (message fixed text "The specified key does not exist.", with the requested Key echoed as the variable part) is correct ONLY for a key that was never written. The SCHEMA of the transcript document is recorded behavior only — it is not modelled in the S3 model. The recording shows the document Amazon Transcribe writes at the job's output location: an envelope (jobName, accountId, status "COMPLETED") plus `results` holding transcripts[0].transcript (the spoken text of the processed media as one string), items[] (one entry per token, with id, type "pronunciation"/"punctuation", alternatives[{confidence, content}] and start_time/end_time for pronunciations) and audio_segments[] (the segment breakdown over those items). The job name, account id, words, confidences, times, bucket and key in the recording are this run's values and are NOT the requirement; the requirement is that the object REPORTED by the finished job is retrievable at all, answered 200, and carries that document shape under the object's stored media type and checksum headers.

Emulator: GetObject on the reported transcript key answers status 404 where 200 is required, and consequently EVERY asserted member of the response is absent rather than merely wrong: $.jobName, $.accountId, $.status and $.results are all missing (got None), as are the object headers accept-ranges, content-type, etag, last-modified, x-amz-checksum-crc64nvme, x-amz-checksum-type and x-amz-server-side-encryption (replay divergence key service=s3|GetObject|status=200->404|keys=$.accountId,$.jobName,$.results,$.status,$headers.accept-ranges,$headers.content-type,$headers.etag,$headers.last-modified,$headers.x-amz-checksum-crc64nvme,$headers.x-amz-checksum-type,$headers.x-amz-server-side-encryption,status). The 404 itself is well-formed for a key that is genuinely absent; the defect is that the key IS absent even though a job that reached COMPLETED advertised it.

Why: a client running the documented workflow — PutObject the audio, StartTranscriptionJob with an output location, poll GetTranscriptionJob to COMPLETED, then GetObject Transcript.TranscriptFileUri — is handed an address by the service and then told by the same service that the address holds nothing. Unlike a 200 with a thin body, this cannot be worked around or degraded over: every SDK raises NoSuchKey, retry/backoff loops that treat 404 as eventual consistency spin to their deadline, and the job record asserts success while its only artifact does not exist. The emulator's own transcribe state module documents the opposite contract (services/service-com-amazonaws-transcribe-transcribe/src/state.rs, module header lines ~47-73: "The LOCATION a finished job reports is one this emulator SERVES: the output document is stored at the reported Transcript.TranscriptFileUri ... so the canonical workflow ... completes"), so the served behavior contradicts the intended design.

Fix: not GetObject's read path, which correctly reports a key that was never stored — the WRITE side on the transcribe transcription-job completion path is the defect. The output-document write reached from the job lifecycle (store_job_outputs, with the address it reports via report_transcription_job_locations, in services/service-com-amazonaws-transcribe-transcribe/src/state.rs) must actually create the object before the job is projected as COMPLETED, and must store it under EXACTLY the bucket and key it reports in Transcript.TranscriptFileUri — a write that is skipped, that fails silently over the in-process object-store callback, or that lands under a key other than the one reported all surface identically as this 404. The same applies to the redacted-transcript and subtitle documents written alongside it.

Related but NOT covering this cause: the replay reports owned_by EMPTY for this cluster. Open issues 20261125T014745Z-s3-getobject-serves-the-transcribe-transcript-document-with.md, 20261112T121939Z-s3-serves-the-transcribe-transcript-document-with-an.md, 20261202T055602Z-s3-getobject-returns-the-completed-job-s-transcript-document.md and 20261124T020651Z-s3-transcript-document-served-by-getobject-carries-an-empty.md all describe a 200 whose BODY is an empty transcript on this same fixture/step, and behavioral issue 20261118T015953Z-transcribe-a-completed-transcription-job-serves-a-transcript-document.md records that same empty-document root cause; none of them covers an object that is ABSENT and answered 404, which is a different verdict (status 200->404) and a different root cause (the write never lands, rather than landing with thin content).

Traces: transcribe-polly-speech-transcribed-to-s3-transcript#task#6.

## Evidence
transcribe-polly-speech-transcribed-to-s3-transcript#task#6, operation GetObject, service s3, verdict mismatch, expected status 200 and got 404. Divergence key: service=s3|GetObject|status=200->404|keys=$.accountId,$.jobName,$.results,$.status,$headers.accept-ranges,$headers.content-type,$headers.etag,$headers.last-modified,$headers.x-amz-checksum-crc64nvme,$headers.x-amz-checksum-type,$headers.x-amz-server-side-encryption,status. affected_count 1.

Reported diffs:
- status: expected 200, got 404.
- $.jobName: missing (got None) — expected the transcription job's name (this recording: 'sim2real-probe-transcribe-job-6fa7be66', a per-run value).
- $.accountId: missing (got None) — expected the emulator's account id (this recording: '000000000000').
- $.status: missing (got None) — expected 'COMPLETED'.
- $.results: missing (got None) — expected {transcripts:[{transcript: <spoken text>}], items:[...one entry per token with id/type/alternatives[{confidence,content}]/start_time/end_time...], audio_segments:[...]}. The recording's text ('The quick brown fox jumps over the lazy dog.'), its ten items and its confidence/time values are this run's values, not the requirement.
- $headers.accept-ranges ('bytes'), $headers.content-type, $headers.etag, $headers.last-modified, $headers.x-amz-checksum-crc64nvme, $headers.x-amz-checksum-type, $headers.x-amz-server-side-encryption: all missing — no object was served at all.

Fixed vs variable: the fixed requirements are the 200 status, the document shape (envelope jobName/accountId/status plus results.transcripts[0].transcript, results.items[], results.audio_segments[]) and the presence of the object's stored metadata headers. The job name, account id, bucket, key, transcribed words, confidence numbers, start/end times, ETag, Last-Modified and checksum VALUES are taken from the request and the emulator's state and are not themselves requirements. The 404 the emulator returns would be the correct NoSuchKey response (fixed text "The specified key does not exist." with the requested Key as its variable part) for a key never written — it is wrong here only because the service itself advertised that key as its completed job's output.

## Steps to Reproduce
1. Create a bucket and PutObject the audio object into it.
2. Call StartTranscriptionJob with Media.MediaFileUri pointing at that object and an output location (OutputBucketName/OutputKey).
3. Poll GetTranscriptionJob until TranscriptionJobStatus is COMPLETED and read Transcript.TranscriptFileUri (transcripts/<job-name>.json).
4. GetObject the bucket and key that URI names.
5. Observed: HTTP 404 — the object the completed job reported does not exist, so no body and none of the object metadata headers are served. Expected: HTTP 200 with the transcript document (jobName, accountId, status COMPLETED, results.transcripts[0].transcript plus results.items and results.audio_segments) and the object's stored headers (Content-Type, ETag, accept-ranges, Last-Modified, x-amz-checksum-crc64nvme, x-amz-checksum-type, x-amz-server-side-encryption).
Replay: transcribe-polly-speech-transcribed-to-s3-transcript#task#6.
