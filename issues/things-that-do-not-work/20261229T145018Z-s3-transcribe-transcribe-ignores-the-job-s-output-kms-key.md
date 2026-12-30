Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__transcribe.transcript-object-sse-s3-without-key-and-sse-kms-with-named-key s3__transcribe.vocabulary-table-from-s3-renders-display-as-in-transcript
Issue-Key: s3__transcribe.transcript-object-sse-s3-without-key-and-sse-kms-with-named-key|run#27|AssertionError|assert sealed_head.get("ServerSideEncryption") == "aws:kms", (
Issue-Key: s3__transcribe.vocabulary-table-from-s3-renders-display-as-in-transcript|run#27|AssertionError|assert _DISPLAY in shaped, f"transcript using the table lacks {_DISPLAY!r}: {shaped!r}"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.transcribe#Transcribe
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# Transcribe ignores the job's output KMS key and the custom vocabulary table's DisplayAs column

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartTranscriptionJob

## Description
Two net-new root causes in the transcription-job output path.

Cause 1 of 2: a job that names an OutputEncryptionKMSKeyId writes the transcript with SSE-S3.
AWS: when StartTranscriptionJob carries OutputEncryptionKMSKeyId, the transcript object in the output bucket is encrypted with that key and HeadObject reports ServerSideEncryption 'aws:kms' with SSEKMSKeyId set to it; only a job without the member gets 'AES256'. Smithy: StartTranscriptionJob carries OutputEncryptionKMSKeyId; the object-level effect is recorded behavior only.
Emulator: the transcript written for the job that names a key reports ServerSideEncryption 'AES256'.
Why: a client that must prove its transcripts are sealed with a customer managed key (or whose bucket policy denies non-KMS writes) sees the wrong encryption class on every transcript.
Fix: the transcription-job output writer — pass OutputEncryptionKMSKeyId through to the S3 PutObject that stores the transcript.
Traces: s3__transcribe.transcript-object-sse-s3-without-key-and-sse-kms-with-named-key.

Cause 2 of 2: a custom vocabulary table loaded from S3 does not change the transcript's rendering.
AWS: a custom vocabulary created from an S3 table file renders each matched term as its DisplayAs column value in the transcript.
Emulator: the transcript produced with the table attached does not contain the DisplayAs form at all ('TGU-Capital' absent from the rendered sentence).
Why: a client that normalises domain terms through a vocabulary table gets raw transcripts, so the whole table feature is inert.
Fix: the transcription path's custom-vocabulary application in the transcribe handler.
Traces: s3__transcribe.vocabulary-table-from-s3-renders-display-as-in-transcript.

## Evidence
transcript-object-sse-s3-without-key-and-sse-kms-with-named-key: AssertionError: transcript with a key has ServerSideEncryption 'AES256', expected 'aws:kms'.
vocabulary-table-from-s3-renders-display-as-in-transcript: AssertionError: transcript using the table lacks 'TGU-Capital': 'Next week our team flies to Tegucigalpa for the regional meeting.'

## Steps to Reproduce
1. Create a KMS key and an output bucket; StartTranscriptionJob with OutputBucketName and OutputEncryptionKMSKeyId set, then HeadObject the transcript — ServerSideEncryption is AES256.
2. Upload a vocabulary table whose DisplayAs column maps a spoken term to a display form, create the custom vocabulary from it, run a job with that vocabulary and inspect the transcript — the display form is absent.
