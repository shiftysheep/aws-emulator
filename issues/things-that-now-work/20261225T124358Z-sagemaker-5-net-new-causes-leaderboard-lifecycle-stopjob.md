Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-leaderboard-candidate-lifecycle
Issue-Step: task#17
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-leaderboard-candidate-lifecycle sagemaker-leaderboard-create-get-list-delete sagemaker-agent-rft-job-stop-unknown-name-refused sagemaker-hub-model-reference-listing
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|GetLeaderboard|4xx->2xx|$.Message
Issue-Key: sagemaker|GetLeaderboard|4xx->2xx|$.__type
Issue-Key: sagemaker|GetLeaderboard|4xx->2xx|status
Issue-Key: sagemaker|GetLeaderboard|2xx->2xx|$.CreationTime
Issue-Key: sagemaker|CreateLeaderboard|4xx->4xx|$.Message
Issue-Key: sagemaker|StopJob|4xx->4xx|$.Message
Issue-Key: sagemaker|ListHubContents|2xx->2xx|$.HubContentSummaries[*].HubContentDescription
Issue-Key: sagemaker|ListHubContents|2xx->2xx|$.HubContentSummaries[*].HubContentDisplayName
Issue-Key: sagemaker|ListHubContents|2xx->2xx|$.HubContentSummaries[*].HubContentSearchKeywords
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: bd3f9276004c893bcd466b40fb97e22b41ad0def

# sagemaker: 5 net-new causes — leaderboard lifecycle, StopJob and ListHubContents diverge

> _Note: this issue was identified against the code base at commit `bd3f9276004c893bcd466b40fb97e22b41ad0def`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetLeaderboard

## Description
Five net-new wire divergences on the bootstrapped sagemaker service, bundled because they all live in the same crate's leaderboard / job / hub handlers. Each must be closed independently.

Cause 1 of 5: GetLeaderboard serves 200 for a leaderboard that no longer exists.
AWS: Smithy: GetLeaderboard errors = [ResourceNotFound] (errorKind client, httpError 400); ResourceNotFound carries a single member Message (target FailureReason, @length max 1024). After the leaderboard named by the request Arn has been deleted, GetLeaderboard must refuse with HTTP 400 and __type "ResourceNotFound". Message as AWS words it for this class: the fixed text "Leaderboard not found: " followed by the leaderboard ARN taken from the request (arn:aws:sagemaker:<region>:<account-id>:leaderboard/<leaderboard-name>) — only that ARN is variable, the sentence itself is fixed (recorded behavior for the message text; the status and __type are modelled).
Emulator: answers HTTP 200 with a GetLeaderboardResponse body; $.__type and $.Message are both absent (replay: "status: expected 400, got 200; $.__type: missing (expected 'ResourceNotFound'); $.Message: missing"). The deleted leaderboard is still readable, i.e. DeleteLeaderboard does not remove it from the lookup GetLeaderboard performs, or GetLeaderboard performs no existence check at all.
Why: a client cannot tell a live leaderboard from a deleted one. Delete-then-poll-until-gone loops never terminate, and SDK retry/waiter logic that keys on ResourceNotFound sees a success instead, so callers go on reading and writing against a resource AWS has already removed.
Fix: the GetLeaderboard handler plus the leaderboard state store — the existence check against the leaderboard registry (and the removal DeleteLeaderboard performs) is missing, and the handler needs to raise the modelled ResourceNotFound(400) instead of projecting a response.
Traces: sagemaker-leaderboard-candidate-lifecycle#task#17, sagemaker-leaderboard-create-get-list-delete#task#7.

Cause 2 of 5: GetLeaderboard's CreationTime is serialized with sub-millisecond precision.
AWS: Smithy: GetLeaderboardResponse.CreationTime targets com.amazonaws.sagemaker#Timestamp (no timestampFormat override, so the awsJson default epoch-seconds applies). Recorded behavior only: the recording asserts the member's shape, not a literal value, and AWS's epoch-seconds rendering carries at most millisecond resolution.
Emulator: returns $.CreationTime as 1798202278.8809366 — a float carrying seven fractional digits, which fails the recorded shape assertion (replay: "$.CreationTime: value_mismatch (expected '<shaped-not-asserted>', got 1798202278.8809366)"). Hypothesis: the handler serializes the host clock's floating-point seconds directly instead of rounding/truncating to the millisecond resolution AWS emits.
Why: clients that parse the timestamp into a fixed-width millisecond type, or that compare a returned CreationTime against one they stored, see a value AWS would never produce; round-tripping it changes the value.
Fix: the GetLeaderboard serializer's timestamp projection (shared timestamp rendering for this service), not the leaderboard state.
Traces: sagemaker-leaderboard-create-get-list-delete#task#2.

Cause 3 of 5: CreateLeaderboard's duplicate-name refusal uses emulator wording.
AWS: Smithy: CreateLeaderboard errors = [ConflictException, ResourceAlreadyExists, ResourceLimitExceeded], all client/400; the recorded refusal's __type matched, only the message diverged. Message as AWS words it for the already-exists class: the fixed text "Leaderboard already exists: " followed by the ARN of the existing leaderboard, built from the request name and the emulator's state (arn:aws:sagemaker:<region>:<account-id>:leaderboard/<leaderboard-name>). The fixed text is the sentence; the ARN is the only variable part.
Emulator: returns the same 400 and error code but with its own sentence, 'A leaderboard named <name> already exists.' — emulator-authored wording that names the bare leaderboard name instead of AWS's "Leaderboard already exists: <arn>" (replay: "$.Message: value_mismatch").
Why: clients and operators that match on AWS's message text (log scrapers, idempotency handling, error-classification shims) do not recognise the refusal, and tooling that extracts the conflicting resource's ARN from the message gets nothing to extract. Related open issue 20261210T034307Z-sagemaker-create-time-refusal-messages-use-emulator-wording.md covers other create-time wording but does NOT own this step.
Fix: the CreateLeaderboard handler's already-exists refusal constructor (message templating), not its conflict detection, which already fires correctly.
Traces: sagemaker-leaderboard-create-get-list-delete#task#4.

Cause 4 of 5: StopJob's not-found refusal names the job by bare name instead of AWS's keyed ARN sentence.
AWS: Smithy: StopJob input = {JobName (required), JobCategory (required, enum AgentRFT|SyntheticDataGeneration|DataQualityEvaluation|AgentRFTEvaluation|GenAIEvaluation|GapAnalysis|DataTransformation)}, errors = [ResourceNotFound] client/400. Message as AWS words it for an unknown AgentRFT job: the fixed text "RFT job not found for key: " followed by the job key ARN composed from the request's JobCategory and JobName (arn:aws:sagemaker:<region>:<account-id>:job/<JobCategory>/<JobName>). Fixed text is the leading sentence; region, account, category and name are all taken from the request and the emulator's identity.
Emulator: keeps the 400 and the error code but answers its own sentence, 'Could not find job "<JobName>".' — it neither names the job category nor forms the job-key ARN (replay: "$.Message: value_mismatch").
Why: the AWS message is the only place the composite job key is echoed back, so a client that stops a job under the wrong category cannot see which key was probed; message-matching error handling also fails to classify the refusal.
Fix: the StopJob handler's ResourceNotFound refusal constructor — it must render the job-key ARN from JobCategory + JobName rather than the bare name.
Traces: sagemaker-agent-rft-job-stop-unknown-name-refused#task#1.

Cause 5 of 5: ListHubContents omits the descriptive members of each HubContentInfo summary.
AWS: Smithy: ListHubContentsResponse.HubContentSummaries targets HubContentInfoList of HubContentInfo, whose members include HubContentDisplayName (@length 0..255), HubContentDescription (@length 0..1023) and HubContentSearchKeywords (HubContentSearchKeywordList, @length 0..50). For a model reference in a hub these are populated from the referenced model's metadata, so each summary carries its display name, its description and its keyword list.
Emulator: returns 200 with the summaries present but $.HubContentSummaries[0].HubContentDisplayName, $.HubContentSummaries[0].HubContentDescription and $.HubContentSummaries[0].HubContentSearchKeywords all absent (replay: three "missing" findings on that element; the recording's keyword list carries the referenced model's '@framework:'/'@task:'/'@capability:' tags plus its free-text keywords).
Why: a console or client listing hub contents has no display name, no description and no searchable keywords, so hub browsing and keyword filtering return entries that cannot be rendered or searched — the listing looks populated but is content-free.
Fix: the ListHubContents handler's summary projection — it must copy the display name, description and search keywords from the stored hub-content record into each HubContentInfo instead of leaving them unset.
Traces: sagemaker-hub-model-reference-listing#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up=true, 2132 steps, 1945 passed, score 91.2%). The five clusters below carry no stub_path and no owned_by, so none is already filed.

Cause 1 — GetLeaderboard, divergence_key service=sagemaker|GetLeaderboard|status=400->200|keys=$.Message,$.__type,status
  expected: 400 / $.__type 'ResourceNotFound' / $.Message 'Leaderboard not found: arn:aws:sagemaker:us-west-2:000000000000:leaderboard/sim2real-probe-sagemaker-lb-c2ee189b'
  actual:   200 / $.__type missing / $.Message missing
  steps: sagemaker-leaderboard-candidate-lifecycle#task#17, sagemaker-leaderboard-create-get-list-delete#task#7 (affected_count 2)

Cause 2 — GetLeaderboard, divergence_key service=sagemaker|GetLeaderboard|status=200->200|keys=$.CreationTime
  expected: epoch-seconds timestamp of AWS's shape (<shaped-not-asserted>)
  actual:   1798202278.8809366 (seven fractional digits)
  step: sagemaker-leaderboard-create-get-list-delete#task#2

Cause 3 — CreateLeaderboard, divergence_key service=sagemaker|CreateLeaderboard|status=400->400|keys=$.Message
  expected: 'Leaderboard already exists: arn:aws:sagemaker:us-west-2:000000000000:leaderboard/<name>'
  actual:   'A leaderboard named <name> already exists.'
  step: sagemaker-leaderboard-create-get-list-delete#task#4

Cause 4 — StopJob, divergence_key service=sagemaker|StopJob|status=400->400|keys=$.Message
  expected: 'RFT job not found for key: arn:aws:sagemaker:us-west-2:000000000000:job/AgentRFT/<job-name>'
  actual:   'Could not find job "<job-name>".'
  step: sagemaker-agent-rft-job-stop-unknown-name-refused#task#1

Cause 5 — ListHubContents, divergence_key service=sagemaker|ListHubContents|status=200->200|keys=$.HubContentSummaries[0].HubContentDescription,$.HubContentSummaries[0].HubContentDisplayName,$.HubContentSummaries[0].HubContentSearchKeywords
  expected: each summary carries HubContentDisplayName, HubContentDescription and a HubContentSearchKeywords list (recorded list holds the referenced model's '@framework:xgboost', '@task:tabular classification', '@capability:training', ... plus free-text keywords)
  actual:   all three members None
  step: sagemaker-hub-model-reference-listing#task#5

Model evidence (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json): GetLeaderboard errors=[ResourceNotFound client/400]; ResourceNotFound.Message -> FailureReason @length max 1024; GetLeaderboardResponse.CreationTime -> Timestamp (no timestampFormat override); CreateLeaderboard errors=[ConflictException, ResourceAlreadyExists, ResourceLimitExceeded] all client/400; StopJob input JobName+JobCategory (enum incl. AgentRFT), errors=[ResourceNotFound client/400]; HubContentInfo members HubContentDisplayName/HubContentDescription/HubContentSearchKeywords.

## Steps to Reproduce
Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus, then re-replay each named step:

1. Cause 1 — fixture sagemaker-leaderboard-candidate-lifecycle, step task#17 (also sagemaker-leaderboard-create-get-list-delete, step task#7): CreateLeaderboard, DeleteLeaderboard, then GetLeaderboard with the deleted leaderboard's Arn. Expect 400 ResourceNotFound with Message 'Leaderboard not found: <leaderboard-arn>'; observe 200 with a response body.
2. Cause 2 — fixture sagemaker-leaderboard-create-get-list-delete, step task#2: CreateLeaderboard, then GetLeaderboard on it and inspect $.CreationTime. Expect an epoch-seconds timestamp at AWS's resolution; observe a float with seven fractional digits.
3. Cause 3 — same fixture, step task#4: CreateLeaderboard twice with the same Name. Expect 400 with Message 'Leaderboard already exists: <leaderboard-arn>'; observe 'A leaderboard named <name> already exists.'
4. Cause 4 — fixture sagemaker-agent-rft-job-stop-unknown-name-refused, step task#1: StopJob with JobCategory=AgentRFT and a JobName that does not exist. Expect 400 ResourceNotFound with Message 'RFT job not found for key: arn:aws:sagemaker:<region>:<account-id>:job/AgentRFT/<job-name>'; observe 'Could not find job "<job-name>".'
5. Cause 5 — fixture sagemaker-hub-model-reference-listing, step task#5: create a hub, import/reference a model into it, then ListHubContents for that hub and HubContentType. Expect every HubContentSummaries entry to carry HubContentDisplayName, HubContentDescription and HubContentSearchKeywords; observe all three absent.
