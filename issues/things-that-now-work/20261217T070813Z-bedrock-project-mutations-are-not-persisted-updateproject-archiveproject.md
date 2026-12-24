Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-archived-project-data-retention-storage-delete
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-archived-project-data-retention-storage-delete bedrock-project-lifecycle-update-and-archive bedrock-trusted-access-project-application-unknown-program
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|GetProject|2xx->2xx|$.archivedAt
Issue-Key: bedrock|GetProject|2xx->2xx|$.createdAt
Issue-Key: bedrock|GetProject|2xx->2xx|$.status
Issue-Key: bedrock|GetProject|2xx->2xx|$.name
Issue-Key: bedrock|GetProject|2xx->2xx|$.dataRetention.mode
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: dcc86ac5b4f0f047b5c7f206e5fd34c895da70c6

# bedrock project mutations are not persisted: UpdateProject, ArchiveProject and retention never change GetProject

> _Note: this issue was identified against the code base at commit `dcc86ac5b4f0f047b5c7f206e5fd34c895da70c6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProject

## Description
A project's stored state does not change when a mutation succeeds: after ArchiveProject the project still reads back status "active" with no archivedAt, after UpdateProject it still reads back its creation-time name, and after a data-retention change it still reads back the inherited mode. All five causes surface as 200 GetProject bodies whose members contradict the accepted mutation. Smithy: GetProject/UpdateProject/ArchiveProject all return status (ProjectStatus, required, values "active"|"archived"), archivedAt (Timestamp, date-time, set once archived), name (ProjectName, required) and dataRetention (ProjectDataRetention, required); ProjectStatus's own documentation states "archive is the terminal state" and that an archived project rejects new mutations. 5 net-new causes.

Cause 1 of 5: ArchiveProject does not archive (data-retention/storage-delete flow)
AWS: after a successful ArchiveProject, GetProject answers 200 with status "archived" and archivedAt set to the archive time; createdAt keeps the project's original creation time.
Emulator: 200 with status "active", archivedAt absent, and a createdAt that is not the one the project was created with.
Why: a client polling for the terminal archived state never sees it, and every subsequent mutation that AWS would reject is accepted.
Fix: ArchiveProject's handler and the project state record it writes.
Traces: bedrock-archived-project-data-retention-storage-delete#task#8.

Cause 2 of 5: UpdateProject does not persist name
AWS: after UpdateProject with a new name, GetProject answers 200 with that name.
Emulator: 200 with the name the project was created with.
Why: the rename is silently lost although the call succeeded.
Fix: UpdateProject's handler — write name into project state.
Traces: bedrock-project-lifecycle-update-and-archive#task#5 (cluster of 3 steps: task#5, task#7, task#11).

Cause 3 of 5: UpdateProject does not persist dataRetention.mode (nor name)
AWS: after UpdateProject sets dataRetention to the "none" mode, GetProject reports dataRetention.mode "none".
Emulator: reports "inherit" (plus the stale name of cause 2).
Why: a client that configures project-level retention reads back the account default and cannot tell the change was dropped.
Fix: UpdateProject's dataRetention write path.
Traces: bedrock-project-lifecycle-update-and-archive#task#9.

Cause 4 of 5: ArchiveProject does not archive (lifecycle flow)
AWS: GetProject after archive reports status "archived" with archivedAt set.
Emulator: status "active", archivedAt absent (plus the stale name).
Why / Fix: as cause 1.
Traces: bedrock-project-lifecycle-update-and-archive#task#13 (cluster of 2 steps: task#13, task#16).

Cause 5 of 5: ArchiveProject does not archive (trusted-access flow)
AWS: GetProject reports status "archived" with archivedAt set.
Emulator: status "active", archivedAt absent.
Why / Fix: as cause 1 — same state defect reached from another fixture, confirming it is the project record rather than one call site.
Traces: bedrock-trusted-access-project-application-unknown-program#task#6.

## Evidence
Replay of simparity-wire-aws-v1, 5 mismatch clusters, all GetProject 200 -> 200. bedrock-archived-project-data-retention-storage-delete#task#8: $.status expected 'archived', got 'active'; $.archivedAt expected set, got None; $.createdAt value_mismatch. bedrock-project-lifecycle-update-and-archive#task#5 (and task#7, task#11): $.name expected the renamed value, got the original created name. #task#9: $.dataRetention.mode expected 'none', got 'inherit'. #task#13 (and task#16): $.status expected 'archived', got 'active', $.archivedAt missing. bedrock-trusted-access-project-application-unknown-program#task#6: $.status expected 'archived', got 'active', $.archivedAt missing.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay bedrock-project-lifecycle-update-and-archive: CreateProject, UpdateProject (new name), GetProject (task#5), UpdateProject (dataRetention mode none), GetProject (task#9), ArchiveProject, GetProject (task#13). 3. Each GetProject body still reports the pre-mutation name, retention mode and status 'active' with no archivedAt.
