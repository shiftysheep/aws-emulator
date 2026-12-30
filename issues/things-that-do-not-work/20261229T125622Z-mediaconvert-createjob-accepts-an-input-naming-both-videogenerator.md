Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mediaconvert.create-job-input-with-generator-and-file-rejected
Issue-Shape-Id: com.amazonaws.mediaconvert#MediaConvert
Issue-Key: mediaconvert.create-job-input-with-generator-and-file-rejected|_refusal#19|AssertionError|raise AssertionError(f"the request was expected to be refused, but it was accepted: {answer!r}")
Issue-Finder-Service: com.amazonaws.mediaconvert#MediaConvert
Issue-Trace-Services: com.amazonaws.mediaconvert#MediaConvert
Issue-Commit: 5bd69ce9d1b7145b494a1fb84dd31baa9f15ba56

# mediaconvert: CreateJob accepts an input naming both VideoGenerator and FileInput instead of refusing it with BadRequestException

> _Note: this issue was identified against the code base at commit `5bd69ce9d1b7145b494a1fb84dd31baa9f15ba56`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateJob

## Description
Cause 1 of 1: CreateJob performs no mutual-exclusion validation between an input's video generator and its input file.
  AWS: Smithy (mediaconvert): CreateJob is POST /2017-08-29/jobs, success code 201, and models BadRequestException with httpError 400. An Input may carry either FileInput (the source media location) or VideoGenerator (a synthesised source), never both — AWS documents the generator as a replacement for an input file (https://docs.aws.amazon.com/mediaconvert/latest/ug/video-generator.html) and refuses a job whose input names both. The recorded refusal is error code "BadRequestException" with the message "/inputs/0: You specified both Video generator and Input file, but only one can be specified. To resolve: Remove Video generator, or remove Input file, and resubmit your job." Fixed text: "You specified both Video generator and Input file, but only one can be specified. To resolve: Remove Video generator, or remove Input file, and resubmit your job."; variable part: the JSON-pointer prefix "/inputs/<index>: ", whose index is the position of the offending input in the submitted Settings.Inputs list (0 for the first input).
  Emulator: the request is accepted and answers HTTP 201 with a full Job whose Settings.Inputs[0] carries BOTH 'FileInput': 's3://<bucket>/in/source.mp4' and 'VideoGenerator': {'Duration': 1000}, Status 'SUBMITTED'. No validation error is raised and the invalid job is created on the queue.
  Why: a client that relies on AWS refusing this contradiction gets a job accepted that real MediaConvert would never run — its request-validation error surfaces nowhere at submit time, the queue accumulates a job that cannot be reconciled against the caller's intent (generator output vs. file output), and tests that assert on the 400/BadRequestException contract for malformed settings pass against the emulator and fail against AWS. It also breaks the queue-content invariant in the same flow: after one accepted and one invalid submission the queue lists two jobs where AWS lists one.
  Fix: CreateJob's settings validation in the MediaConvert service crate — validate each Settings.Inputs[i] before the job is admitted and reject an input carrying both VideoGenerator and FileInput with BadRequestException/400 and the message above, with the input's index rendered into the "/inputs/<index>: " prefix.
  Traces: mediaconvert.create-job-input-with-generator-and-file-rejected.

## Evidence
Expected: CreateJob with Settings.Inputs[0] = {'VideoGenerator': {'Duration': 1000}, 'FileInput': 's3://<bucket>/in/source.mp4'} raises BadRequestException (HTTP 400) with message "/inputs/0: You specified both Video generator and Input file, but only one can be specified. To resolve: Remove Video generator, or remove Input file, and resubmit your job."
Actual (replay): the request was accepted —
  AssertionError: the request was expected to be refused, but it was accepted: {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'Job': {... 'Settings': {'Inputs': [{'FileInput': 's3://<bucket>/in/source.mp4', 'VideoGenerator': {'Duration': 1000}}], ...}, 'Status': 'SUBMITTED'}}
(The host/bucket/queue/role names, job id and timestamps in the replay output are per-run values, not part of the requirement.) The same check's preceding submission with the generator alone is correctly accepted, so only the both-members-present case is unvalidated.

## Steps to Reproduce
Create a PAUSED MediaConvert queue and a service role, then call CreateJob with Settings.Inputs = [{'VideoGenerator': {'Duration': 1000}, 'FileInput': 's3://<bucket>/in/source.mp4'}] and one FILE_GROUP_SETTINGS output group. Observe HTTP 201 and a SUBMITTED job instead of a 400 BadRequestException. Then ListJobs on the queue and observe two jobs where AWS lists only the accepted generator-only job. Replay mediaconvert.create-job-input-with-generator-and-file-rejected.
