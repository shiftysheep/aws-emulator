Issue-Source: trace-sweep-divergence
Issue-Trace: transcribe-sync-transcribe-audio-speech
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: transcribe-sync-transcribe-audio-speech
Issue-Shape-Id: com.amazonaws.transcribe#Transcribe
Issue-Key: transcribe|TranscribeAudio|2xx->2xx|$.TranscriptResponse.Results.Items[*]
Issue-Key: transcribe|TranscribeAudio|2xx->2xx|$.TranscriptResponse.Results.Transcript
Issue-Key: transcribe|TranscribeAudio|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.transcribe#Transcribe
Issue-Trace-Services: com.amazonaws.transcribe#Transcribe
Issue-Commit: 5fe00ab4708bd52ae7e90c479cd5ca5b9f7fb51c

# transcribe sync TranscribeAudio returns an empty transcript and the wrong BadRequestException message (2 causes)

> _Note: this issue was identified against the code base at commit `5fe00ab4708bd52ae7e90c479cd5ca5b9f7fb51c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TranscribeAudio

## Description
Two net-new causes on the synchronous speech-to-text path of transcribe: the successful TranscribeAudio response carries no transcribed words at all, and the validation failure for an unreachable media URI is returned with the wrong message text. Both must be closed.

Cause 1 of 2: TranscribeAudio succeeds but returns an empty transcript with no items (fixture transcribe-sync-transcribe-audio-speech, step task#4).
AWS: Smithy: TranscribeAudio output member TranscriptResponse -> TranscriptResponse.Results -> TranscribeAudioResults, whose Transcript member is documented as "The full text of your transcript" and whose Items member (SyncItemList) is documented as "The words and punctuation in your transcript, with timing and any labels you requested." A 200 response to a request whose Media resolves to intelligible audio therefore carries Results.Transcript set to the recognized text and one Results.Items entry per token, each with Id, Content and - for pronunciation tokens - StartTime/EndTime (punctuation tokens carry Id and Content only). The recording shows exactly that shape: a Transcript string and ten Items, nine pronunciation tokens with start/end times and a final punctuation token with no times.
Emulator: returns HTTP 200 with TranscriptResponse.Results.Transcript as the empty string "" and TranscriptResponse.Results.Items absent entirely (replay: `$.TranscriptResponse.Results.Transcript: value_mismatch (expected '...', got '')` and `$.TranscriptResponse.Results.Items[0..9]: missing (... got None)`). The response envelope and Metadata are produced, only the recognized content is not.
Why: a client that calls TranscribeAudio to turn speech into text gets a successful call with nothing in it. There is no error to branch on, so caller logic that reads Results.Transcript sees an empty string and caller logic that iterates Results.Items sees no list at all - a synthesized-then-transcribed round trip silently loses every word, and anything keyed on word timings (captioning, alignment) has no input.
Fix: the TranscribeAudio handler's transcript production and the serialization of TranscribeAudioResults - the operation must populate Results.Transcript and Results.Items from the recognized audio instead of emitting an empty Transcript and omitting Items.
Traces: transcribe-sync-transcribe-audio-speech#task#4.

Cause 2 of 2: the BadRequestException for a MediaFileUri that points at no S3 object carries the mediaDownloadFailed reason-code description instead of the AWS message (fixture transcribe-sync-transcribe-audio-speech, step task#7; same cluster also covers step task#8).
AWS: Smithy: TranscribeAudio error BadRequestException (client, httpError 400) with members Message (FailureReason) and Reason (BadRequestExceptionReason). The status (400) and the message text come from the recorded response: when the request's SyncMedia.MediaFileUri names an object that does not exist, the Message is the fixed text "The URI that you provided doesn't point to an S3 object. Make sure that the object exists and try your request again." - this message has no variable parts; it is fixed text in its entirety, and the offending URI appears nowhere in it.
Emulator: answers 400 (status is right) but serializes `$.Message` as "Amazon Transcribe couldn't download the audio at your MediaFileUri." - the prose the model uses to *document* the `mediaDownloadFailed` value of BadRequestExceptionReason, not the message AWS returns for a missing object.
Why: the HTTP status and error shape match, so a client's error branch is entered, but any handling keyed on the message text diverges: operators matching or logging the documented "doesn't point to an S3 object ... Make sure that the object exists" wording never see it, and the substituted text misattributes a missing-object condition to a download failure, pointing remediation at network/permission problems rather than at the absent key.
Fix: the TranscribeAudio handler's media-resolution validation / its error serializer - emit the missing-object message text for this error class rather than reusing the Reason enum's documentation string.
Traces: transcribe-sync-transcribe-audio-speech#task#7, transcribe-sync-transcribe-audio-speech#task#8.

## Evidence
Replay of trace set simparity-wire-aws-v1 (16 fixtures, 109 steps, 103 passed, 6 mismatched).

Cause 1 - fixture transcribe-sync-transcribe-audio-speech step task#4, TranscribeAudio, expected status 200 / actual 200:
  $.TranscriptResponse.Results.Transcript: value_mismatch (expected 'Please send 12 boxes to the north office today.', got '')
  $.TranscriptResponse.Results.Items[0]: missing (expected {'Content': 'Please', 'EndTime': 0.36, 'Id': 0, 'StartTime': 0.08}, got None)
  ... Items[1]..Items[8] likewise missing (pronunciation tokens with Id/Content/StartTime/EndTime)
  $.TranscriptResponse.Results.Items[9]: missing (expected {'Content': '.', 'Id': 9}, got None)
(The literal words, times and ids above are this recording's audio; the requirement is that Transcript and Items be populated from the recognized audio, not these specific values.)

Cause 2 - fixture transcribe-sync-transcribe-audio-speech steps task#7 and task#8, TranscribeAudio, expected status 400 / actual 400:
  $.Message: value_mismatch (expected "The URI that you provided doesn't point to an S3 object. Make sure that the object exists and try your request again.", got "Amazon Transcribe couldn't download the audio at your MediaFileUri.")
The expected string is fixed text with no interpolated values; the actual string is the Smithy documentation line for BadRequestExceptionReason value `mediaDownloadFailed`.

Neither cluster reported stub_path or owned_by, so neither is covered by an already-filed issue. Open issue 20261118T015953Z-transcribe-a-completed-transcription-job-serves-a-transcript-document.md describes the empty transcript of an asynchronous transcription *job*'s S3 transcript document; cause 1 here is the synchronous TranscribeAudio API response body and is not covered by it.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture transcribe-sync-transcribe-audio-speech up to step task#4 - synthesize speech to S3, then call transcribe TranscribeAudio with SyncMedia.MediaFileUri pointing at that audio object. Inspect the 200 response body: TranscriptResponse.Results.Transcript is "" and TranscriptResponse.Results.Items is absent.
4. Cause 2: continue the same fixture to steps task#7/task#8 - call TranscribeAudio with a SyncMedia.MediaFileUri whose key does not exist. The response is 400 BadRequestException, but $.Message reads "Amazon Transcribe couldn't download the audio at your MediaFileUri." instead of "The URI that you provided doesn't point to an S3 object. Make sure that the object exists and try your request again.".
