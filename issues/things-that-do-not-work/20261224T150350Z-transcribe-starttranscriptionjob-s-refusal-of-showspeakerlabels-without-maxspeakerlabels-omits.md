Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: transcribe.speaker-labels-without-max-speaker-labels-rejected
Issue-Shape-Id: com.amazonaws.transcribe#Transcribe
Issue-Key: transcribe.speaker-labels-without-max-speaker-labels-rejected|run#10|AssertionError|assert (code, message) == REFUSED, f"refusal was {(code, message)!r}"
Issue-Finder-Service: com.amazonaws.transcribe#Transcribe
Issue-Trace-Services: com.amazonaws.transcribe#Transcribe
Issue-Commit: 4775bd8f8457e10b76b801bac4e17c005ebfdd95

# StartTranscriptionJob's refusal of ShowSpeakerLabels without MaxSpeakerLabels omits the second sentence of the AWS BadRequestException message

> _Note: this issue was identified against the code base at commit `4775bd8f8457e10b76b801bac4e17c005ebfdd95`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartTranscriptionJob

## Description
One net-new cause on transcribe's StartTranscriptionJob request validation.

Cause 1 of 1: the BadRequestException returned when Settings.ShowSpeakerLabels is true and Settings.MaxSpeakerLabels is absent carries only the first sentence of the message AWS returns; the sentence stating the permitted MaxSpeakerLabels range and what the value means is missing.

AWS: Smithy (services/service-com-amazonaws-transcribe-transcribe/smithy-model): StartTranscriptionJob input member Settings -> com.amazonaws.transcribe#Settings; its ShowSpeakerLabels member is documented "If you enable ShowSpeakerLabels in your request, you must also include MaxSpeakerLabels", and MaxSpeakerLabels targets com.amazonaws.transcribe#MaxSpeakers (@range min 2). The error class is BadRequestException (errorKind client, httpError 400). The message text itself is recorded behavior only: for this combination AWS refuses with code BadRequestException and the two-sentence message "To enable speaker labeling, you must set ShowSpeakerLabels to true and provide a value for MaxSpeakerLabels. MaxSpeakerLabels must be between 2 and 10 and should be set to the expected number of speakers in the input audio." Both sentences are FIXED text for this error class — there are no request- or state-derived variable parts in it, and the job name, bucket and submitted settings appear nowhere in it. (Note the recorded wording says "between 2 and 10" even though the model's MaxSpeakers @range is 2..30; the recorded wording is the requirement for the message.)

Emulator: answers with the right HTTP status (400) and the right error code (BadRequestException), but serializes the message as only the first sentence — "To enable speaker labeling, you must set ShowSpeakerLabels to true and provide a value for MaxSpeakerLabels." — dropping the trailing " MaxSpeakerLabels must be between 2 and 10 and should be set to the expected number of speakers in the input audio." Replay: `AssertionError: refusal was ('BadRequestException', 'To enable speaker labeling, you must set ShowSpeakerLabels to true and provide a value for MaxSpeakerLabels.')`. The rest of the check's expectations hold: the refused job is not created (GetTranscriptionJob reports the absent-job BadRequestException) and the same request with MaxSpeakerLabels=2 is accepted and completes.

Why: the error message is part of the contract a client sees. A caller or operator that matches, logs or surfaces the AWS refusal text never receives the half of the message that tells it what to do next — the valid range for MaxSpeakerLabels and that the value is the expected speaker count. Code that asserts on or string-matches the documented refusal wording (exactly what this check does) diverges against the emulator even though the status and code are right, and a human reading the emulator's message is given no remediation detail.

Fix: the StartTranscriptionJob handler's Settings validation (the ShowSpeakerLabels/MaxSpeakerLabels cross-member check) and the constant message text it passes to the BadRequestException it raises — it must emit the full two-sentence message for this error class, not just the leading sentence.

Traces: transcribe.speaker-labels-without-max-speaker-labels-rejected (behavioral suite simparity-behavioral-aws-v1).

This is not covered by any open issue: 20261217T001221Z-transcribe-sync-transcribeaudio-returns-an-empty-transcript-and.md concerns the synchronous TranscribeAudio path (empty transcript, and the missing-S3-object message), not StartTranscriptionJob's speaker-label validation; the other open transcribe issues concern transcript document contents and the streaming data plane.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, 45/60 passed. Failing check [mismatch] transcribe.speaker-labels-without-max-speaker-labels-rejected (not marked ALREADY FILED and not OWNED by any open issue).

The check calls StartTranscriptionJob with LanguageCode en-US, MediaFormat wav, Media.MediaFileUri pointing at a WAV object in S3, OutputBucketName/OutputKey set, and Settings={"ShowSpeakerLabels": true} with no MaxSpeakerLabels, then compares the ClientError's (Code, Message):

  expected: ('BadRequestException',
             'To enable speaker labeling, you must set ShowSpeakerLabels to true and provide a value for MaxSpeakerLabels. MaxSpeakerLabels must be between 2 and 10 and should be set to the expected number of speakers in the input audio.')
  actual:   ('BadRequestException',
             'To enable speaker labeling, you must set ShowSpeakerLabels to true and provide a value for MaxSpeakerLabels.')

  File "check_transcribe_speaker_labels_without_max_speaker_labels_rejected.py", line 169, in run
    assert (code, message) == REFUSED, f"refusal was {(code, message)!r}"
  AssertionError: refusal was ('BadRequestException', 'To enable speaker labeling, you must set ShowSpeakerLabels to true and provide a value for MaxSpeakerLabels.')

Status (400) and error code (BadRequestException) match; the sole divergence is the truncated message. Both sentences of the expected message are fixed text for this error class — no part of it is taken from the request or from emulator state, so there are no per-run values in this comparison.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Create an S3 bucket and put a mono 16-bit PCM WAV object at media/short.wav.
3. Call transcribe StartTranscriptionJob with TranscriptionJobName=<any name>, LanguageCode='en-US', MediaFormat='wav', MediaSampleRateHertz=16000, Media={'MediaFileUri': 's3://<bucket>/media/short.wav'}, OutputBucketName=<bucket>, OutputKey='transcripts/', and Settings={'ShowSpeakerLabels': True} (MaxSpeakerLabels deliberately omitted).
4. Observe the refusal: HTTP 400, Error.Code 'BadRequestException', Error.Message 'To enable speaker labeling, you must set ShowSpeakerLabels to true and provide a value for MaxSpeakerLabels.' — AWS returns that sentence followed by ' MaxSpeakerLabels must be between 2 and 10 and should be set to the expected number of speakers in the input audio.'
5. Equivalently: replay behavioral check transcribe.speaker-labels-without-max-speaker-labels-rejected.
