Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: transcribe.custom-vocabulary-phrase-recovers-invented-word transcribe.pii-redaction-replaces-spoken-phone-number transcribe.transcript-word-times-track-synthesized-speech-marks transcribe.transcript-keeps-spliced-sentences-in-audio-order transcribe.speaker-labels-change-once-at-the-voice-splice transcribe.subtitle-files-srt-and-vtt-agree-with-transcript transcribe.transcription-jobs-recover-german-neural-voice-speech-and-identify-its-language transcribe.transcription-jobs-recover-german-standard-voice-speech-and-identify-its-language transcribe.transcription-jobs-recover-japanese-neural-voice-speech-and-identify-its-language transcribe.transcription-jobs-recover-japanese-standard-voice-speech-and-identify-its-language transcribe.transcription-jobs-recover-us-english-neural-voice-speech-and-identify-its-language transcribe.transcription-jobs-recover-us-english-standard-voice-speech-and-identify-its-language transcribe.transcription-jobs-recover-us-spanish-neural-voice-speech-and-identify-its-language transcribe.transcription-jobs-recover-us-spanish-standard-voice-speech-and-identify-its-language transcribe.speaker-labels-without-max-speaker-labels-rejected transcribe.start-transcription-job-language-options-without-identify-language-rejected transcribe.start-transcription-job-with-language-code-and-identify-language-rejected transcribe.start-transcription-job-single-language-option-rejected
Issue-Shape-Id: com.amazonaws.transcribe#Transcribe
Issue-Key: transcribe.custom-vocabulary-phrase-recovers-invented-word|run#22|AssertionError|assert word in _tokens(tuned), (
Issue-Key: transcribe.pii-redaction-replaces-spoken-phone-number|run#16|AssertionError|assert len(digits) >= 7, f"unredacted transcript {plain!r} does not carry the spoken number"
Issue-Key: transcribe.transcript-word-times-track-synthesized-speech-marks|run#24|AssertionError|assert items, f"transcript has no pronunciation items: {doc['results']!r}"
Issue-Key: transcribe.transcript-keeps-spliced-sentences-in-audio-order|run#21|AssertionError|assert len({w[0] for _, w in first_hits}) >= _MIN_RECOVERY * len(only_first), (
Issue-Key: transcribe.speaker-labels-change-once-at-the-voice-splice|run#15|KeyError|labels = doc["results"]["speaker_labels"]
Issue-Key: transcribe.subtitle-files-srt-and-vtt-agree-with-transcript|run#18|AssertionError|assert len(srt_cues) >= 2, f"expected several srt cues for four sentences, got {srt_cues!r}"
Issue-Key: transcribe.transcription-jobs-recover-german-neural-voice-speech-and-identify-its-language|run#21|AssertionError|assert not problems, (
Issue-Key: transcribe.transcription-jobs-recover-german-standard-voice-speech-and-identify-its-language|run#21|AssertionError|assert not problems, (
Issue-Key: transcribe.transcription-jobs-recover-japanese-neural-voice-speech-and-identify-its-language|run#21|AssertionError|assert not problems, (
Issue-Key: transcribe.transcription-jobs-recover-japanese-standard-voice-speech-and-identify-its-language|run#21|AssertionError|assert not problems, (
Issue-Key: transcribe.transcription-jobs-recover-us-english-neural-voice-speech-and-identify-its-language|run#21|AssertionError|assert not problems, (
Issue-Key: transcribe.transcription-jobs-recover-us-english-standard-voice-speech-and-identify-its-language|run#21|AssertionError|assert not problems, (
Issue-Key: transcribe.transcription-jobs-recover-us-spanish-neural-voice-speech-and-identify-its-language|run#21|AssertionError|assert not problems, (
Issue-Key: transcribe.transcription-jobs-recover-us-spanish-standard-voice-speech-and-identify-its-language|run#21|AssertionError|assert not problems, (
Issue-Key: transcribe.speaker-labels-without-max-speaker-labels-rejected|run#10|AssertionError|assert (code, message) == REFUSED, f"refusal was {(code, message)!r}"
Issue-Key: transcribe.start-transcription-job-language-options-without-identify-language-rejected|run#18|AssertionError|assert got == ("BadRequestException", REFUSED), f"refused request answered {got!r}"
Issue-Key: transcribe.start-transcription-job-with-language-code-and-identify-language-rejected|run#18|AssertionError|assert got == ("BadRequestException", REFUSED), f"refused request answered {got!r}"
Issue-Key: transcribe.start-transcription-job-single-language-option-rejected|_refusal#17|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.transcribe#Transcribe
Issue-Trace-Services: com.amazonaws.transcribe#Transcribe
Issue-Commit: 7ffe7c883f89c9f2c60b2bbcf15e608ad7e76c74

# transcribe: 8 net-new causes — the transcript document carries no speech (no words, items, audio_segments, speaker_labels or subtitle cues), IdentifyLanguage always reports en-US, and four StartTranscriptionJob validation refusals use non-AWS messages or do not fire at all

> _Note: this issue was identified against the code base at commit `7ffe7c883f89c9f2c60b2bbcf15e608ad7e76c74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartTranscriptionJob

## Description
8 causes.

Cause 1 of 8: a COMPLETED transcription job serves a transcript document whose results.transcripts[0].transcript is the empty string and whose results.items and results.audio_segments are empty, so no spoken word is ever recovered and every feature layered on the word stream (custom vocabulary, content redaction, word timings, audio-order splicing) cannot be observed at all. Failing checks: transcribe.custom-vocabulary-phrase-recovers-invented-word, transcribe.pii-redaction-replaces-spoken-phone-number, transcribe.transcript-word-times-track-synthesized-speech-marks, transcribe.transcript-keeps-spliced-sentences-in-audio-order.
AWS: Smithy models only the location, not the document — Transcript.TranscriptFileUri / RedactedTranscriptFileUri (target Uri, @length 1..2000, @pattern ^(s3://|http(s*)://).+$). The document schema is recorded behavior only: AWS writes {jobName, accountId, status:"COMPLETED", results:{transcripts:[{transcript:<the full spoken text of the media>}], items:[{id, type:"pronunciation"|"punctuation", alternatives:[{confidence, content}], start_time, end_time}], audio_segments:[...]}}. The requirement is that the transcript text is the speech contained in the media the job processed, that items[] carries one entry per token in audio order with second-valued start_time/end_time for pronunciations, that a job started with Settings.VocabularyName resolves the phrases that vocabulary adds, and that a job started with ContentRedaction={RedactionType:"PII",RedactionOutput:"redacted_and_unredacted"} serves an unredacted document holding the spoken digits and a redacted document with [PII] in their place. Particular words, confidences, times, job names and account ids of any single run are values filling that template, never part of it.
Emulator: the job reaches COMPLETED and the URI is served 200, but the payload is {'transcripts': [{'transcript': ''}], 'items': [], 'audio_segments': []}. The checks fail with "AssertionError: the vocabulary phrase is missing from the tuned transcript: ''", "AssertionError: unredacted transcript '' does not carry the spoken number", "AssertionError: transcript has no pronunciation items: {'transcripts': [{'transcript': ''}], 'items': [], 'audio_segments': []}" and "AssertionError: first sentence recovered [] of ['above', 'drifted', 'harbor', 'kite', 'orange', 'quiet', 'slowly', 'the']: []".
Why: the single workflow this service exists for terminates successfully while yielding nothing. A client gets a terminal COMPLETED job and no speech, so keyword extraction, captioning, search indexing and redaction silently receive nothing instead of failing loudly; there is no status, code or message to key on. A client that enables PII redaction and reads the redacted document cannot tell redaction from a total absence of transcription.
Fix: the transcript-document builder on the transcribe side (the transcript_document / store_job_outputs path reached from the transcription-job lifecycle in the transcribe service's state module) must render the words of the media the job pointed at into results.transcripts[0].transcript and emit results.items and results.audio_segments consistent with that text, then apply Settings.VocabularyName and ContentRedaction over it. S3's read path is not at fault: it serves the stored bytes correctly.
Related but NOT covering it: open issue 20261118T015953Z-transcribe-a-completed-transcription-job-serves-a-transcript-document.md records the same empty document but carries only replay key transcribe.native-speech-to-text-round-trip-via-polly; the four checks above are not owned by it and exercise the vocabulary, redaction, timing and ordering layers it does not name.

Cause 2 of 8: a job started with Settings={ShowSpeakerLabels:true, MaxSpeakerLabels:N} serves a transcript document with NO results.speaker_labels member at all. Failing check: transcribe.speaker-labels-change-once-at-the-voice-splice.
AWS: recorded behavior only — when ShowSpeakerLabels is true the transcript document's results gains speaker_labels:{speakers:<count>, segments:[{start_time, end_time, speaker_label:"spk_<n>", items:[{start_time, end_time, speaker_label}]}]}, and each pronunciation item in results.items carries the matching speaker_label. Smithy: Settings.ShowSpeakerLabels (Boolean) with Settings.MaxSpeakerLabels (@range 2..30) gates it.
Emulator: results has no 'speaker_labels' key, so reading it raises "KeyError: 'speaker_labels'" (check line 210, doc["results"]["speaker_labels"]). The member is ABSENT rather than an empty structure, so a client that walks diarization output crashes instead of seeing zero speakers.
Why: diarization consumers index a member AWS always provides when they asked for it; they get an attribute error rather than a result they can reason about, and there is no signal that diarization did not run.
Fix: the transcript-document builder and the transcription-job settings path in the transcribe service's state module must emit results.speaker_labels (and per-item speaker_label) whenever Settings.ShowSpeakerLabels is true.

Cause 3 of 8: a job started with Subtitles={Formats:["srt","vtt"]} produces subtitle files that contain no cues. Failing check: transcribe.subtitle-files-srt-and-vtt-agree-with-transcript.
AWS: Smithy: Subtitles.Formats targets SubtitleFormats over enum SubtitleFormat with values [vtt, srt]; Subtitles.OutputStartIndex @range 0..1; the docs state "if you select both WebVTT (vtt) and SubRip (srt) formats, two output files are generated" placed beside the transcript, and SubtitleFileUris reports their locations. Recorded behavior: each file carries one cue per caption segment — SRT as "<index>\n<HH:MM:SS,mmm> --> <HH:MM:SS,mmm>\n<text>" and WebVTT as a WEBVTT header followed by "<HH:MM:SS.mmm> --> <HH:MM:SS.mmm>\n<text>" — whose concatenated text agrees with results.transcripts[0].transcript and whose timings agree with results.items.
Emulator: for four spoken sentences the SRT file parses to zero cues — "AssertionError: expected several srt cues for four sentences, got []".
Why: a captioning client receives a syntactically present but empty caption track; players show no captions and the client cannot distinguish "no speech" from "captioning not performed".
Fix: the subtitle_document builder reached from the transcription-job lifecycle in the transcribe service's state module, once Cause 1 supplies the word stream it must segment.

Cause 4 of 8: a job started with IdentifyLanguage=true over non-English speech reports TranscriptionJob.LanguageCode 'en-US' regardless of the audio, and the transcript document omits language_code entirely. Failing checks: transcribe.transcription-jobs-recover-german-neural-voice-speech-and-identify-its-language, transcribe.transcription-jobs-recover-german-standard-voice-speech-and-identify-its-language, transcribe.transcription-jobs-recover-japanese-neural-voice-speech-and-identify-its-language, transcribe.transcription-jobs-recover-japanese-standard-voice-speech-and-identify-its-language, transcribe.transcription-jobs-recover-us-english-neural-voice-speech-and-identify-its-language, transcribe.transcription-jobs-recover-us-english-standard-voice-speech-and-identify-its-language, transcribe.transcription-jobs-recover-us-spanish-neural-voice-speech-and-identify-its-language, transcribe.transcription-jobs-recover-us-spanish-standard-voice-speech-and-identify-its-language.
AWS: Smithy: StartTranscriptionJob.IdentifyLanguage (Boolean) and LanguageOptions (LanguageOptions, @length min 1); on a job with IdentifyLanguage=true the output TranscriptionJob carries LanguageCode set to the language actually detected in the media (restricted to LanguageOptions when given) together with IdentifyLanguage=true and an IdentifiedLanguageScore. Recorded behavior: the transcript document additionally carries a top-level "results"-sibling language_code naming that same detected language. The requirement is that the reported code is derived from the media, not a constant; the specific code of any one run is a value, not part of the template.
Emulator: every identify-language job answers LanguageCode 'en-US' even for German, Japanese and Spanish audio, and the transcript document's language_code is None/absent. The checks report e.g. "33 problem(s) over 16 jobs: [... \"0-id: LanguageCode 'en-US'\", '0-id: transcript language_code None', ...]"; the recovery entries that accompany them ('0-lc=0.00', '0-id=0.00', "recovered 0.00 ... from ''") are Cause 1's empty transcript seen through these checks.
Why: a client that routes on the detected language — picking a translation target, a downstream voice, or a per-locale index — is told every recording is US English, so all non-English media is mis-routed with no error; a client reading the document's language_code gets None where AWS always names a language.
Fix: the language-identification path of the transcription-job lifecycle in the transcribe service's state module must derive LanguageCode (and IdentifiedLanguageScore, and the document's language_code) from the media, constrained to LanguageOptions, instead of defaulting to en-US.

Cause 5 of 8: StartTranscriptionJob with Settings.ShowSpeakerLabels=true and no Settings.MaxSpeakerLabels is refused with the wrong message. Failing check: transcribe.speaker-labels-without-max-speaker-labels-rejected.
AWS: BadRequestException (client, httpError 400; Smithy: "Your request didn't pass one or more validation tests ... when you combine parameters in a way that isn't supported"), message exactly "To enable speaker labeling, you must set ShowSpeakerLabels to true and provide a value for MaxSpeakerLabels." — the whole message is fixed text naming the two members; it carries no request or state values.
Emulator: the status and code are right (BadRequestException) but the message is 'Settings.MaxSpeakerLabels is required when Settings.ShowSpeakerLabels is specified. Correct your request and try again.' — invented wording with a member path prefix AWS does not use and a trailing "Correct your request and try again." sentence AWS does not append to this error.
Why: clients and test suites that match on the refusal text (the only way to distinguish these combination errors, since all share code BadRequestException and no Reason) do not recognise the refusal and cannot surface the real cause.
Fix: the StartTranscriptionJob request-validation layer in the transcribe service's handler/validation module.

Cause 6 of 8: StartTranscriptionJob with LanguageOptions and neither IdentifyLanguage nor IdentifyMultipleLanguages is refused with the wrong message. Failing check: transcribe.start-transcription-job-language-options-without-identify-language-rejected.
AWS: BadRequestException, 400, message exactly "You must set IdentifyLanguage or IdentifyMultipleLanguages to true when specifying LanguageOptions" — fixed text, no variable parts, and no trailing period.
Emulator: BadRequestException with 'IdentifyLanguage or IdentifyMultipleLanguages is required when LanguageOptions is specified. Correct your request and try again.'
Why: same as Cause 5 — the message is the only discriminator for this refusal and it does not match.
Fix: the StartTranscriptionJob request-validation layer.

Cause 7 of 8: StartTranscriptionJob carrying both LanguageCode and IdentifyLanguage=true is refused with the wrong message. Failing check: transcribe.start-transcription-job-with-language-code-and-identify-language-rejected.
AWS: BadRequestException, 400, message exactly "You must either add a language code or set IdentifyLanguage to true, but not both." — fixed text, no variable parts.
Emulator: BadRequestException with 'Your request must include exactly one of LanguageCode, IdentifyLanguage, or IdentifyMultipleLanguages. Correct your request and try again.'
Why: same as Cause 5.
Fix: the StartTranscriptionJob request-validation layer.

Cause 8 of 8: StartTranscriptionJob with IdentifyLanguage=true and exactly ONE entry in LanguageOptions is ACCEPTED instead of refused. Failing check: transcribe.start-transcription-job-single-language-option-rejected.
AWS: BadRequestException, 400, message exactly "If using language options, at least two options should be provided." Smithy constrains LanguageOptions only to @length min 1, so this two-option floor is a service-level rule the model does not express — the refusal is recorded behavior; identifying a language among one candidate is meaningless, hence the refusal.
Emulator: the job is created and returned IN_PROGRESS with IdentifyLanguage true and LanguageOptions ['en-US'] ("AssertionError: expected a refusal, but the job was accepted: {'TranscriptionJobName': ..., 'TranscriptionJobStatus': 'IN_PROGRESS', ..., 'IdentifyLanguage': True, 'LanguageOptions': ['en-US'], ...}" — the job name, bucket and timestamps there are this run's values).
Why: a request AWS rejects at submission instead consumes a job slot and reaches a terminal state, so a client building a language-identification pipeline never learns its LanguageOptions list is unusable and gets an identification result that cannot have been derived from a choice.
Fix: the StartTranscriptionJob request-validation layer — enforce the minimum of two LanguageOptions when IdentifyLanguage / IdentifyMultipleLanguages is set.

Traces: see trace_ids; transcribe.native-speech-to-text-round-trip-via-polly is excluded as already owned.

## Evidence
All 18 non-owned failing checks under the suite's ### transcribe heading.

Cause 1 — expected: the document at Transcript.TranscriptFileUri of the COMPLETED job holds the speech of the submitted media in results.transcripts[0].transcript plus a populated results.items[] and results.audio_segments[]. Actual: {'transcripts': [{'transcript': ''}], 'items': [], 'audio_segments': []}.
  check_transcribe_custom_vocabulary_phrase_recovers_invented_word.py:227 -> AssertionError: the vocabulary phrase is missing from the tuned transcript: ''
  check_transcribe_pii_redaction_replaces_spoken_phone_number.py:202 -> AssertionError: unredacted transcript '' does not carry the spoken number
  check_transcribe_transcript_word_times_track_synthesized_speech_marks.py:197 -> AssertionError: transcript has no pronunciation items: {'transcripts': [{'transcript': ''}], 'items': [], 'audio_segments': []}
  check_transcribe_transcript_keeps_spliced_sentences_in_audio_order.py:201 -> AssertionError: first sentence recovered [] of ['above', 'drifted', 'harbor', 'kite', 'orange', 'quiet', 'slowly', 'the']: []

Cause 2 — expected: results.speaker_labels present (speakers + segments with speaker_label spk_0/spk_1) for a job with ShowSpeakerLabels=true. Actual: the member is absent.
  check_transcribe_speaker_labels_change_once_at_the_voice_splice.py:210, labels = doc["results"]["speaker_labels"] -> KeyError: 'speaker_labels'

Cause 3 — expected: several SRT cues for four spoken sentences. Actual: zero.
  check_transcribe_subtitle_files_srt_and_vtt_agree_with_transcript.py:227 -> AssertionError: expected several srt cues for four sentences, got []

Cause 4 — expected: an IdentifyLanguage job over German/Japanese/Spanish speech reports the detected LanguageCode and a transcript-document language_code. Actual: LanguageCode 'en-US' for every job and language_code None.
  check_transcribe_transcription_jobs_recover_german_neural_voice_speech_and_identify_its_language.py:269 -> AssertionError: 33 problem(s) over 16 jobs: [... "0-id: LanguageCode 'en-US'", '0-id: transcript language_code None', ...]
  the same assertion fires for german-standard, japanese-neural (floor 0.5), japanese-standard, us-spanish-neural and us-spanish-standard; the us-english pair reports 25 problems (the 'LanguageCode' entries drop out because en-US happens to be right there, leaving 'transcript language_code None' and the empty-transcript recovery failures).

Cause 5 — expected ('BadRequestException', 'To enable speaker labeling, you must set ShowSpeakerLabels to true and provide a value for MaxSpeakerLabels.'); actual ('BadRequestException', 'Settings.MaxSpeakerLabels is required when Settings.ShowSpeakerLabels is specified. Correct your request and try again.').
  check_transcribe_speaker_labels_without_max_speaker_labels_rejected.py:169 -> AssertionError: refusal was ('BadRequestException', 'Settings.MaxSpeakerLabels is required when Settings.ShowSpeakerLabels is specified. Correct your request and try again.')

Cause 6 — expected ('BadRequestException', 'You must set IdentifyLanguage or IdentifyMultipleLanguages to true when specifying LanguageOptions'); actual ('BadRequestException', 'IdentifyLanguage or IdentifyMultipleLanguages is required when LanguageOptions is specified. Correct your request and try again.').
  check_transcribe_start_transcription_job_language_options_without_identify_language_rejected.py:137 -> AssertionError: refused request answered (...)

Cause 7 — expected ('BadRequestException', 'You must either add a language code or set IdentifyLanguage to true, but not both.'); actual ('BadRequestException', 'Your request must include exactly one of LanguageCode, IdentifyLanguage, or IdentifyMultipleLanguages. Correct your request and try again.').
  check_transcribe_start_transcription_job_with_language_code_and_identify_language_rejected.py:137 -> AssertionError: refused request answered (...)

Cause 8 — expected ('BadRequestException', 'If using language options, at least two options should be provided.'); actual: HTTP 200 with a created job.
  check_transcribe_start_transcription_job_single_language_option_rejected.py:136/34 -> AssertionError: expected a refusal, but the job was accepted: {'TranscriptionJobName': 'sim2real-asrneg-0f02e1679578', 'TranscriptionJobStatus': 'IN_PROGRESS', 'MediaFormat': 'wav', 'Media': {'MediaFileUri': 's3://sim2real-asrneg-c50df8092530/speech.wav'}, ..., 'IdentifyLanguage': True, 'LanguageOptions': ['en-US'], ...}

In every quotation above the job names, bucket names, sentences, word lists, timestamps and request ids are this run's values; the requirements are the statuses, error codes, fixed message texts and document members named in the description.

## Steps to Reproduce
Cause 1:
1. polly.synthesize_speech(Text=<a sentence>, OutputFormat="mp3"/"pcm", VoiceId=...) and upload the audio to an S3 bucket.
2. transcribe.start_transcription_job(TranscriptionJobName=<name>, LanguageCode="en-US", Media={"MediaFileUri": "s3://<bucket>/<key>"}, OutputBucketName=<bucket>) — optionally with Settings={"VocabularyName": <a CreateVocabulary name>} or ContentRedaction={"RedactionType":"PII","RedactionOutput":"redacted_and_unredacted"}.
3. Poll get_transcription_job until COMPLETED, then GET Transcript.TranscriptFileUri.
4. results.transcripts[0].transcript is '' and results.items / results.audio_segments are [] where AWS serves the spoken words with one item per token.

Cause 2:
1. As above but with Settings={"ShowSpeakerLabels": True, "MaxSpeakerLabels": 2} over audio spliced from two voices.
2. Fetch the transcript document: doc["results"] has no "speaker_labels" key (KeyError) where AWS provides speakers + segments.

Cause 3:
1. As Cause 1 but with Subtitles={"Formats": ["srt", "vtt"], "OutputStartIndex": 1} over four spoken sentences.
2. Fetch the files named by SubtitleFileUris: the SRT parses to zero cues where AWS emits one cue per caption segment.

Cause 4:
1. Synthesize German (or Japanese, or Spanish) speech with Polly and upload it.
2. transcribe.start_transcription_job(..., IdentifyLanguage=True, LanguageOptions=["de-DE","en-US",...]) with no LanguageCode.
3. Poll to COMPLETED: TranscriptionJob.LanguageCode is 'en-US' for every job regardless of the audio, and the transcript document carries no language_code.

Cause 5:
1. transcribe.start_transcription_job(TranscriptionJobName=<name>, LanguageCode="en-US", Media={...}, Settings={"ShowSpeakerLabels": True}) with no MaxSpeakerLabels.
2. The BadRequestException message is 'Settings.MaxSpeakerLabels is required when Settings.ShowSpeakerLabels is specified. Correct your request and try again.' instead of 'To enable speaker labeling, you must set ShowSpeakerLabels to true and provide a value for MaxSpeakerLabels.'

Cause 6:
1. transcribe.start_transcription_job(..., LanguageOptions=["en-US","es-US"]) with no IdentifyLanguage/IdentifyMultipleLanguages.
2. The message is 'IdentifyLanguage or IdentifyMultipleLanguages is required when LanguageOptions is specified. Correct your request and try again.' instead of 'You must set IdentifyLanguage or IdentifyMultipleLanguages to true when specifying LanguageOptions'.

Cause 7:
1. transcribe.start_transcription_job(..., LanguageCode="en-US", IdentifyLanguage=True).
2. The message is 'Your request must include exactly one of LanguageCode, IdentifyLanguage, or IdentifyMultipleLanguages. Correct your request and try again.' instead of 'You must either add a language code or set IdentifyLanguage to true, but not both.'

Cause 8:
1. transcribe.start_transcription_job(..., IdentifyLanguage=True, LanguageOptions=["en-US"]).
2. The call returns 200 with an IN_PROGRESS job instead of BadRequestException 'If using language options, at least two options should be provided.'

Replay: the check ids in trace_ids.
