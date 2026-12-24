Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: transcribe.custom-vocabulary-phrase-recovers-invented-word
Issue-Shape-Id: com.amazonaws.transcribe#Transcribe
Issue-Key: transcribe.custom-vocabulary-phrase-recovers-invented-word|run#21|AssertionError|assert word not in _tokens(plain), f"the invented word appears without a vocabulary: {plain!r}"
Issue-Finder-Service: com.amazonaws.transcribe#Transcribe
Issue-Trace-Services: com.amazonaws.transcribe#Transcribe
Issue-Commit: 290ac8a55ca7c536fb2bd75f632f4af33bd671d7

# transcribe: a transcription job run with NO custom vocabulary already recovers an invented out-of-vocabulary word, so Settings.VocabularyName has no observable effect

> _Note: this issue was identified against the code base at commit `290ac8a55ca7c536fb2bd75f632f4af33bd671d7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartTranscriptionJob

## Description
1 cause.

Cause 1 of 1: a transcription job started WITHOUT Settings.VocabularyName returns a transcript that already contains an invented word that is absent from the base language model, so a custom vocabulary cannot be distinguished from no custom vocabulary at all. Failing check: transcribe.custom-vocabulary-phrase-recovers-invented-word.

AWS: Smithy models only the knob, not the text — StartTranscriptionJob.Settings is a Settings structure whose VocabularyName member (target VocabularyName, @length 1..200, @pattern ^[0-9a-zA-Z._-]+$) is documented as "The name of the custom vocabulary you want to use in your transcription job request", and CreateVocabulary.Phrases is documented as the list of "all desired terms" that vocabulary adds, in one LanguageCode, applicable only to media in that same language. The transcript document itself is recorded behavior only. The requirement the model and those docs together state is that a custom vocabulary CHANGES the recognised word set: a term that the base model for the job's LanguageCode does not know is NOT produced by a job that names no vocabulary, and IS produced by a job over the same media that names a vocabulary listing it as a phrase. A made-up proper noun (here a product name synthesized via SSML <phoneme>) is exactly such a term; which particular word, which job names and which bucket a run uses are values filling that template, not part of it. There is no status or error here — both jobs succeed with 200/COMPLETED; the divergence is in the served transcript text.

Emulator: both jobs COMPLETE and the NO-vocabulary job's document already carries the invented word. For audio synthesized from the SSML sentence containing the invented product name twice, the plain (no-Settings) job's results.transcripts[0].transcript reads 'Our newest product is called Zorvexa and the whole team really loves Zorvexa' — the word appears with no vocabulary applied. The check fails at check_transcribe_custom_vocabulary_phrase_recovers_invented_word.py:226 with "AssertionError: the invented word appears without a vocabulary: 'Our newest product is called Zorvexa and the whole team really loves Zorvexa'". The transcript is the text that produced the audio reproduced verbatim (punctuation dropped), which indicates the job's transcript is rendered from the source text/synthesis metadata rather than from a model whose word set is gated by LanguageCode plus the job's Settings.VocabularyName. Note this is the OPPOSITE failure mode from open issue 20261217T032043Z-transcribe-8-net-new-causes-the-transcript-document.md, whose Cause 1 records this same check failing on an EMPTY transcript at the later assertion (replay key ...|assert word in _tokens(tuned)); that issue does not cover a transcript that over-recovers, and the check now fails earlier, on the plain-job assertion, so this cause is net-new and is not closed by it.

Why: custom vocabulary becomes a no-op a client cannot verify. A client that creates a vocabulary of domain terms (product names, drug names, call-centre jargon), waits for READY and passes it in Settings.VocabularyName gets identical output whether or not the vocabulary exists, is READY, or even names terms in the job's language — so a broken, FAILED, wrong-language or entirely missing vocabulary is indistinguishable from a working one and is never caught in testing. Conversely, anything built to measure vocabulary lift (A/B recognition of domain terms, accuracy dashboards, decisions about whether a vocabulary is worth maintaining) reads 100% recovery from the baseline arm and concludes the feature is unnecessary. Downstream, code that trusts the transcript to reflect what the recogniser could actually hear mis-attributes perfect recovery of arbitrary invented tokens to the base model.

Fix: the transcript-document builder in the transcription-job lifecycle of the transcribe service's state module — the word stream it renders must be produced through a recognition step constrained by the job's LanguageCode base word set, with Settings.VocabularyName (resolved to the named vocabulary's Phrases, and only when that vocabulary is READY and in the job's language) extending that set, instead of reproducing the source text of the media verbatim for every job.

Traces: transcribe.custom-vocabulary-phrase-recovers-invented-word.

## Evidence
Check: transcribe.custom-vocabulary-phrase-recovers-invented-word [mismatch], under the suite's ### transcribe heading.

The check synthesizes speech for an SSML sentence that pronounces an invented product name twice, uploads the WAV to S3, and runs TWO StartTranscriptionJob jobs over the SAME object: one with no Settings, one with Settings={"VocabularyName": <a CreateVocabulary name whose Phrases list that word>}.

Expected (AWS): the plain job's results.transcripts[0].transcript does NOT contain the invented word (it is not in the en-US base word set), while the vocabulary job's transcript does contain it along with the surrounding words.
Actual (emulator): the plain job's transcript is 'Our newest product is called Zorvexa and the whole team really loves Zorvexa' — the invented word is present with no vocabulary applied, so the first assertion fires before the vocabulary arm is ever compared.

  check_transcribe_custom_vocabulary_phrase_recovers_invented_word.py:226, assert word not in _tokens(plain) -> AssertionError: the invented word appears without a vocabulary: 'Our newest product is called Zorvexa and the whole team really loves Zorvexa'

The particular invented word, the sentence, the vocabulary name, the job names and the bucket name above are this run's values. The requirement is the behavioral rule: a term outside the job language's base word set is absent from a no-vocabulary job's transcript and present once a READY custom vocabulary listing it is named in Settings.VocabularyName.

## Steps to Reproduce
1. transcribe.create_vocabulary(VocabularyName=<vocab>, LanguageCode="en-US", Phrases=["Zorvexa"]) and poll get_vocabulary until VocabularyState == "READY".
2. polly.synthesize_speech(TextType="ssml", VoiceId="Joanna", OutputFormat="pcm", SampleRate="16000", Text='<speak>Our newest product is called <phoneme alphabet="ipa" ph="z\u0254\u0279\u02c8v\u025bks\u0259">Zorvexa</phoneme>, and the whole team really loves <phoneme alphabet="ipa" ph="z\u0254\u0279\u02c8v\u025bks\u0259">Zorvexa</phoneme>.</speak>'), wrap the PCM in a mono 16-bit WAV container and s3.put_object it to <bucket>/media/product.wav.
3. transcribe.start_transcription_job(TranscriptionJobName=<plain>, LanguageCode="en-US", MediaFormat="wav", MediaSampleRateHertz=16000, Media={"MediaFileUri": "s3://<bucket>/media/product.wav"}, OutputBucketName=<bucket>, OutputKey="transcripts/") — no Settings.
4. transcribe.start_transcription_job(TranscriptionJobName=<tuned>, ... same media ..., Settings={"VocabularyName": <vocab>}).
5. Poll get_transcription_job on both until COMPLETED, then s3.get_object each job's Transcript.TranscriptFileUri and read results.transcripts[0].transcript.
6. The PLAIN job's transcript already contains 'Zorvexa', where AWS produces it only in the job that named the custom vocabulary — the two arms are indistinguishable.

Replay: transcribe.custom-vocabulary-phrase-recovers-invented-word.
