Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-lens-review-upgrade-to-new-version
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-lens-review-upgrade-to-new-version
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|UpgradeLensReview|2xx->4xx|$
Issue-Key: wellarchitected|UpgradeLensReview|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: d737b3e401ee4886a3e3f26e9b3bec2a101ae0b2

# UpgradeLensReview answers ConflictException on a milestone name AWS accepts

> _Note: this issue was identified against the code base at commit `d737b3e401ee4886a3e3f26e9b3bec2a101ae0b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpgradeLensReview

## Description
Cause 1 of 1 — a lens-review upgrade that AWS completes with an empty 200 is refused by the emulator with a 409 ConflictException about the milestone name it was asked to record.
AWS: Smithy: UpgradeLensReview, http PUT /workloads/{WorkloadId}/lensReviews/{LensAlias}/upgrade, success code 200 with an EMPTY body (output shape Unit); input MilestoneName @required @length 3..100 and ClientRequestToken @length 1..2048. ConflictException (409, members Message/ResourceId/ResourceType, all required) is modeled but, per the recording, is not what this request produces: AWS answers 200 and {} for it. Whether the upgrade is a repeat of one already performed (same ClientRequestToken / same milestone) is recorded behavior only — the recording shows the call succeeding rather than conflicting.
Emulator: answers HTTP 409 with __type 'ConflictException' and Message '[Conflict] Milestone with name <MilestoneName> already exists under workload <WorkloadId>. Capitalization and whitespace are ignored in milestone names.', ResourceId '<WorkloadId>.<milestoneNumber>', ResourceType 'MILESTONE'. In that message the fixed text is "[Conflict] Milestone with name ", " already exists under workload ", and ". Capitalization and whitespace are ignored in milestone names."; the variable parts are the MilestoneName from the request and the WorkloadId from the request, and ResourceId is composed from the workload id and the emulator's milestone counter. The recorded run of this step carries no error at all, so the entire error — status, code and message — is the divergence.
Why: a client upgrading a workload's lens review to a new lens version is blocked: the upgrade never happens, and the 409 it gets back advertises a milestone collision rather than anything it can act on, so a retry (or an idempotent re-issue with the same ClientRequestToken) stays stuck.
Fix: the UpgradeLensReview handler — the milestone it records as part of the upgrade must not collide with the milestone state an earlier step of the same workflow created, and a repeated upgrade must be answered 200 with an empty body rather than raised as a milestone-name conflict.
Traces: wellarchitected-lens-review-upgrade-to-new-version#task#10.

## Evidence
Replay of simparity-wire-aws-v1, fixture wellarchitected-lens-review-upgrade-to-new-version step task#10, PUT /workloads/{WorkloadId}/lensReviews/{LensAlias}/upgrade: status expected 200, got 409; body expected {} (Unit), got {'__type': 'ConflictException', 'Message': '[Conflict] Milestone with name sim2real-probe-wa-ms-eeea3690 already exists under workload aefa50df6ccb184bc5add2edbc7d3b55. Capitalization and whitespace are ignored in milestone names.', 'ResourceId': 'aefa50df6ccb184bc5add2edbc7d3b55.1', 'ResourceType': 'MILESTONE'}. The milestone name, workload id and ResourceId quoted are this run's values filling the message template, not requirements. Model consulted: Smithy UpgradeLensReview operation (output Unit, code 200; MilestoneName @required @length 3..100; ClientRequestToken) and the ConflictException shape (httpError 409).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Replay fixture wellarchitected-lens-review-upgrade-to-new-version through step task#10 (the earlier steps create the workload, its lens review and a milestone).
3. Observe PUT .../lensReviews/{LensAlias}/upgrade returning 409 ConflictException instead of 200 with an empty body.
