Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-generic-job-error-paths
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-generic-job-error-paths sagemaker-generic-job-lifecycle
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DeleteJob|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 4c9743d7c1b7efd19362b32de69df9a4a87cb06d

# sagemaker DeleteJob not-found refusal uses emulator wording instead of AWS's job-key sentence

> _Note: this issue was identified against the code base at commit `4c9743d7c1b7efd19362b32de69df9a4a87cb06d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteJob

## Description
One net-new wire divergence on the bootstrapped sagemaker service.

Cause 1 of 1: DeleteJob's ResourceNotFound refusal names the job by bare name and job-type token instead of AWS's keyed-ARN sentence.
AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json): DeleteJob input = {JobName (required, @length 1..63, pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$), JobCategory (required, enum JobCategory = AgentRFT | SyntheticDataGeneration | DataQualityEvaluation | AgentRFTEvaluation | GenAIEvaluation | GapAnalysis | DataTransformation)}; errors = [ResourceInUse, ResourceNotFound], both errorKind client with httpError 400; ResourceNotFound carries a single member Message targeting FailureReason (@length 0..1024). For a DeleteJob naming a job that does not exist under the requested category, AWS refuses with HTTP 400 / ResourceNotFound. Message as AWS words it for this class (recorded behavior for the text; the status and error shape are modelled): the fixed text "RFT job not found for key: " followed by the composite job-key ARN built from the request and the caller's identity, arn:aws:sagemaker:<region>:<account-id>:job/<JobCategory>/<JobName>. The fixed text is the whole leading sentence; region, account id, the JobCategory token (rendered in its modelled casing, e.g. "AgentRFT", not an upper-snake form) and the JobName are the only variable parts, each taken from the request and the emulator's identity. The trailing " (Service: ..., Status Code: ..., Request ID: ...) (SDK Attempt Count: ...)" text in the recording is appended by the calling SDK and carries per-run values, so it is not part of the requirement.
Emulator: keeps HTTP 400 and the error code but substitutes its own sentence, "Job '<JobName>' not found for jobType <UPPER_SNAKE_CATEGORY>" (replay detail: $.Message value_mismatch — expected 'RFT job not found for key: arn:aws:sagemaker:us-west-2:000000000000:job/AgentRFT/<job-name> ...', got "Job '<job-name>' not found for jobType AGENT_RFT"). It never forms the job-key ARN and it renames the modelled JobCategory value into an upper-snake internal token.
Why: the AWS message is the only place the composite job key is echoed back to the caller, so a client that deletes a job under the wrong category cannot see which key was actually probed; error handling and log scraping that match on AWS's "RFT job not found for key: <arn>" wording, or that extract the ARN from the message, fail to classify the refusal and get nothing to extract. The leaked "AGENT_RFT" spelling is also not a value the JobCategory enum can ever take, so clients that parse the category out of the message read a token AWS never emits.
Fix: the DeleteJob handler's ResourceNotFound refusal constructor (its message templating) — it must render the job-key ARN from JobCategory + JobName in the modelled enum casing rather than the bare name plus an internal job-type token. The refusal's detection, status and error code are already correct, and the job state store is not implicated. Note: open issue 20261225T124358Z-sagemaker-5-net-new-causes-leaderboard-lifecycle-stopjob.md covers the same wording fault in the StopJob handler (its Cause 4) but does NOT own this DeleteJob step or its replay key.
Traces: sagemaker-generic-job-error-paths#task#2, sagemaker-generic-job-lifecycle#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up=true, 2132 steps, 1969 passed, score 92.4%). This cluster carries no stub_path and an empty owned_by, so it is not already filed.

Cause 1 — DeleteJob, divergence_key service=sagemaker|DeleteJob|status=400->400|keys=$.Message
  status: expected 400, got 400 (status and error code agree; only the message text diverges)
  expected $.Message: 'RFT job not found for key: arn:aws:sagemaker:us-west-2:000000000000:job/AgentRFT/sim2real-probe-sagemaker-agent-job-07b477f2 (Service: SageMakerDuplo, Status Code: 404, Request ID: 875b73e4-1201-4905-a44a-90ae958d0481) (SDK Attempt Count: 1)'
  actual   $.Message: "Job 'sim2real-probe-sagemaker-agent-job-07b477f2' not found for jobType AGENT_RFT"
  fixed text (requirement): 'RFT job not found for key: '
  variable parts (from request/state): region, account id, JobCategory ('AgentRFT'), JobName
  per-run SDK suffix (NOT a requirement): ' (Service: ..., Status Code: ..., Request ID: ...) (SDK Attempt Count: ...)'
  steps: sagemaker-generic-job-error-paths#task#2, sagemaker-generic-job-lifecycle#task#2 (affected_count 2)

Model evidence: DeleteJob input JobName (required) + JobCategory (required, enum incl. AgentRFT), errors=[ResourceInUse client/400, ResourceNotFound client/400]; ResourceNotFound.Message -> FailureReason @length 0..1024.

## Steps to Reproduce
Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus, then re-replay the named steps:

1. Fixture sagemaker-generic-job-error-paths, step task#2 (same cause also at sagemaker-generic-job-lifecycle#task#2): call DeleteJob with JobCategory=AgentRFT and a JobName that does not exist. Expect HTTP 400 ResourceNotFound whose Message is the fixed text 'RFT job not found for key: ' followed by arn:aws:sagemaker:<region>:<account-id>:job/AgentRFT/<job-name>; observe HTTP 400 with Message "Job '<job-name>' not found for jobType AGENT_RFT".
2. Repeat with another modelled JobCategory (e.g. GenAIEvaluation) to confirm the handler neither forms the job-key ARN nor renders the category in its modelled casing.
