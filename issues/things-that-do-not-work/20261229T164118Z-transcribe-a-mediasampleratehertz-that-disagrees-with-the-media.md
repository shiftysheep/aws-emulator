Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: transcribe.transcription-job-declared-sample-rate-mismatch-fails-with-reason transcribe.medical-transcription-job-declared-sample-rate-mismatch-fails-with-reason
Issue-Shape-Id: com.amazonaws.transcribe#Transcribe
Issue-Key: transcribe.transcription-job-declared-sample-rate-mismatch-fails-with-reason|run#18|AssertionError|assert failed["TranscriptionJobStatus"] == "FAILED", (
Issue-Key: transcribe.medical-transcription-job-declared-sample-rate-mismatch-fails-with-reason|run#17|AssertionError|assert broken["TranscriptionJobStatus"] == "FAILED", (
Issue-Finder-Service: com.amazonaws.transcribe#Transcribe
Issue-Trace-Services: com.amazonaws.transcribe#Transcribe
Issue-Commit: 843c57376d7c5641864bac5ddb5a86eb3e6e104a

# transcribe: a MediaSampleRateHertz that disagrees with the media's detected sample rate is ignored — both StartTranscriptionJob and StartMedicalTranscriptionJob complete the job instead of ending FAILED with the sample-rate FailureReason

> _Note: this issue was identified against the code base at commit `843c57376d7c5641864bac5ddb5a86eb3e6e104a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartTranscriptionJob

## Description
Two net-new causes in the transcribe service, both of them the declared-sample-rate check that Amazon Transcribe performs after it reads the media object. The emulator never compares the caller's declared MediaSampleRateHertz against the rate it reads out of the media file, so a job that AWS ends FAILED is driven to COMPLETED and a transcript is written.

Cause 1 of 2: StartTranscriptionJob — a job whose MediaSampleRateHertz disagrees with the media file's actual rate completes instead of failing.
AWS: TranscriptionJob.MediaSampleRateHertz is modelled @range min 8000 max 48000 (Smithy: com.amazonaws.transcribe#TranscriptionJob$MediaSampleRateHertz -> MediaSampleRateHertz), and the value is only a declaration — Transcribe reads the real rate from the object. The model documents the terminal outcome on TranscriptionJob.FailureReason: "If TranscriptionJobStatus is FAILED, FailureReason contains information about why the transcription job request failed", and it enumerates the sample-rate disagreement as one of its fixed values ("The sample rate provided does not match the detected sample rate" — "The sample rate specified in MediaSampleRateHertz doesn't match the sample rate detected in your input media file"). The recorded behavior this check replays gives the FailureReason wording as the fixed sentence "The specified sample rate does not match the detected sample rate." — the whole sentence is fixed text, it carries no value from the request or from state. The job's terminal record keeps the DECLARED MediaSampleRateHertz (the value sent in the request, not the detected one), carries NO Transcript.TranscriptFileUri, and the same FailureReason string is also carried by the job's summary row in ListTranscriptionJobs(Status=FAILED). No transcript object is written under the job's OutputKey prefix. A job declaring the media's true rate completes normally and writes exactly one transcript named <TranscriptionJobName>.json under the OutputKey prefix.
Emulator: GetTranscriptionJob reports TranscriptionJobStatus 'COMPLETED' for the job that declared 8000 Hz for a 16000 Hz mono 16-bit PCM WAV object ("the 8000 Hz job ended 'COMPLETED', expected FAILED"). No FailureReason is set, the job is absent from the FAILED listing, and a transcript is written under the bad/ prefix.
Why: a client that relies on Transcribe to reject media whose rate does not match its declaration gets a transcript of audio decoded at the wrong rate and no signal that anything was wrong. Error-handling paths keyed on TranscriptionJobStatus == FAILED / FailureReason, and consoles that list failed jobs by Status=FAILED, are never exercised; a pipeline silently ships a garbage transcript instead of surfacing a bad ingest.
Fix: the StartTranscriptionJob handler's job-execution path — the stage that reads the media object has to compare the declared MediaSampleRateHertz against the rate parsed from the media container, and on disagreement end the job FAILED with the fixed FailureReason sentence, write no transcript and leave Transcript.TranscriptFileUri unset, while still echoing the declared MediaSampleRateHertz; the FAILED summary row must carry the same FailureReason.
Traces: transcribe.transcription-job-declared-sample-rate-mismatch-fails-with-reason.

Cause 2 of 2: StartMedicalTranscriptionJob — the same check is missing on the medical job path.
AWS: MedicalTranscriptionJob.MediaSampleRateHertz is modelled @range min 16000 max 48000 (Smithy: com.amazonaws.transcribe#MedicalTranscriptionJob$MediaSampleRateHertz -> MedicalMediaSampleRateHertz) and MedicalTranscriptionJob.FailureReason documents the same enumerated value "The sample rate provided does not match the detected sample rate". Recorded behavior: the job ends FAILED with the fixed FailureReason sentence "The specified sample rate does not match the detected sample rate.", GetMedicalTranscriptionJob still reports the DECLARED MediaSampleRateHertz, ListMedicalTranscriptionJobs(Status=FAILED, JobNameContains=<name>) carries that same FailureReason on the job's summary, and no transcript JSON is written under the failed job's OutputKey prefix, while the sibling job that declares the true rate completes and writes one transcript named <MedicalTranscriptionJobName>.json.
Emulator: GetMedicalTranscriptionJob reports 'COMPLETED' for the dictation job that declared 32000 Hz for 16000 Hz audio ("the 32000 Hz job ended 'COMPLETED', expected FAILED") — no FailureReason, no FAILED listing row, and a transcript written under the off/ prefix.
Why: medical dictation pipelines lose the only signal that the uploaded audio was mis-declared and accept a transcript produced at the wrong rate — in a clinical workflow a silently wrong transcript is worse than a failed job.
Fix: the StartMedicalTranscriptionJob handler's job-execution path, same rule and same FailureReason text as Cause 1, propagated to MedicalTranscriptionJobSummary.FailureReason.
Traces: transcribe.medical-transcription-job-declared-sample-rate-mismatch-fails-with-reason.

## Evidence
Cause 1 — check transcribe.transcription-job-declared-sample-rate-mismatch-fails-with-reason:
  Setup: a 2 s mono 16-bit PCM WAV at 16000 Hz is put to S3; two jobs are started on it, one declaring MediaSampleRateHertz=16000 (OutputKey ok/), one declaring 8000 (OutputKey bad/).
  Expected: the 16000 Hz job -> COMPLETED with one transcript ok/<job>.json; the 8000 Hz job -> TranscriptionJobStatus 'FAILED', FailureReason 'The specified sample rate does not match the detected sample rate.', no Transcript.TranscriptFileUri, exactly one row in ListTranscriptionJobs(Status='FAILED') carrying that FailureReason, and no .json under bad/.
  Actual: AssertionError: the 8000 Hz job ended 'COMPLETED', expected FAILED
          (check_transcribe_transcription_job_declared_sample_rate_mismatch_fails_with_reason.py line 145)

Cause 2 — check transcribe.medical-transcription-job-declared-sample-rate-mismatch-fails-with-reason:
  Setup: a 16000 Hz mono 16-bit PCM WAV dictation object; two DICTATION/PRIMARYCARE medical jobs on it, declaring 16000 (OutputKey match/) and 32000 (OutputKey off/).
  Expected: the 16000 Hz job -> COMPLETED with one transcript match/<job>.json; the 32000 Hz job -> TranscriptionJobStatus 'FAILED', FailureReason 'The specified sample rate does not match the detected sample rate.', MediaSampleRateHertz still reported as the declared 32000, ListMedicalTranscriptionJobs(Status='FAILED') row carrying that FailureReason, and no .json under off/.
  Actual: AssertionError: the 32000 Hz job ended 'COMPLETED', expected FAILED
          (check_transcribe_medical_transcription_job_declared_sample_rate_mismatch_fails_with_reason.py line 157)

In both causes the control job (true rate declared) completed, so only the mismatch arm diverges: the declared rate is accepted and never checked against the media.

## Steps to Reproduce
1. Create an S3 bucket and put a mono 16-bit PCM WAV object recorded at 16000 Hz (e.g. a 2 s tone).
2. StartTranscriptionJob(TranscriptionJobName=<A>, LanguageCode='en-US', MediaFormat='wav', MediaSampleRateHertz=16000, Media={'MediaFileUri': 's3://<bucket>/media/tone.wav'}, OutputBucketName=<bucket>, OutputKey='ok/').
3. StartTranscriptionJob(TranscriptionJobName=<B>, ... MediaSampleRateHertz=8000 ..., OutputKey='bad/') on the SAME object.
4. Poll GetTranscriptionJob for both until terminal. Observe: <B> reports 'COMPLETED' with no FailureReason and a transcript under bad/; AWS ends it 'FAILED' with FailureReason 'The specified sample rate does not match the detected sample rate.' and writes nothing.
5. ListTranscriptionJobs(Status='FAILED', JobNameContains=<B>) returns no row for <B>.
6. Repeat with the medical path: StartMedicalTranscriptionJob(..., Specialty='PRIMARYCARE', Type='DICTATION', MediaSampleRateHertz=32000) against the same 16000 Hz object, with a 16000 Hz control job. Observe the 32000 Hz job reports 'COMPLETED' and ListMedicalTranscriptionJobs(Status='FAILED') lists nothing.
