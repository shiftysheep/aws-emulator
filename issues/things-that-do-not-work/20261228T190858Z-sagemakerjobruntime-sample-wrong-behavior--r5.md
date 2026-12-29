Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Commit: 76820772104f88d191c24f11fb6729f3203bf421

# The trajectory map's own field doc misdescribes both its key and its writers: "served a turn for, keyed by (JobArn, TrajectoryId)"

_Filed: 2026-12-28T19:08:58Z_
_Operation: Sample | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `76820772104f88d191c24f11fb6729f3203bf421`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state.rs` documents the store's one collection with a two-clause census that the same file contradicts twice, and that the code under it breaks on both clauses:

1. **The key.** The field doc says the map is "keyed by `(JobArn, TrajectoryId)`". It is not: `trajectory_key` keys it by the JOB IDENTITY the ARN resolves to (`job_identity`, the `<category>/<name>` resource path) and the trajectory id — the very distinction the module header, the `TrajectoryKey` doc and `trajectory_key`'s own body insist on at length, and the distinction a FIXED issue (20261029T010104Z-sagemakerjobruntime-sample-wrong-behavior--r2) introduced when it replaced the raw-ARN key. The field doc is the pre-fix wording left behind: it is now the one sentence in the crate that still says a trajectory is keyed by the ARN string a request spelled, which is exactly the reading the rest of the file exists to rule out (two spellings of one job would be two namespaces).

2. **The writers.** The field doc says the map holds "Every trajectory this emulator has served a turn for", i.e. that a captured turn is what puts a record in it. The crate implements a SECOND creator that writes a record with no turn at all: `CompleteRollout` with `Status: failed` reaches `MissingTrajectory::Create` and inserts a fresh `Trajectory` under a pair nothing ever sampled — which the module header of the same file states as a deliberate rule ("A captured turn is no precondition of marking a rollout FAILED"), and which the crate's tests assert stores a record holding `turns: 0`.

No response changes; this is the store module's own census of what it holds disagreeing with what it holds. It is the kind of stale census that let the raw-ARN keying regress once already, because a reader of the field is told the opposite of what `trajectory_key` does.

## Evidence

The field doc, in the store this crate writes — services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/state.rs:476-478:
```
    /// Every trajectory this emulator has served a turn for, keyed by
    /// `(JobArn, TrajectoryId)`.
    pub trajectories: HashMap<TrajectoryKey, Trajectory>,
```

The same file's module header, about the same map — src/state.rs:5-7:
```
//! The service's primary resource is a **trajectory**: the ordered turns of one
//! rollout inside a SageMaker job, keyed by the JOB the `JobArn` of a call
//! resolves to and the `TrajectoryId` it carries ([`trajectory_key`]).
```

The key type's own doc — src/state.rs:404-406:
```
/// The key a trajectory is stored under: the JOB it belongs to — as the shared directory
/// identifies one, NOT the ARN string a request spelled it with — and its id.
pub type TrajectoryKey = (String, String);
```

And the code the field doc sits above — src/state.rs:424-427:
```
pub fn trajectory_key(job_arn: &str, trajectory_id: &str) -> TrajectoryKey {
    (job_identity(job_arn).to_string(), trajectory_id.to_string())
}
```
with `job_identity` reading only the resource path (src/state.rs:456-458: `::service_common::agentic_rft_jobs::job_identity_of_arn(job_arn).unwrap_or(job_arn)`).

The second clause, "served a turn for", broken by the sealing creator — src/state.rs:1267-1280 (`serve_rollout_trajectory`, the `MissingTrajectory::Create` arm):
```
        MissingTrajectory::Create => {
            let key = trajectory_key(job_arn, trajectory_id);
            ...
            guard
                .trajectories
                .entry(key)
                .or_insert_with(|| Trajectory::new(job_arn, trajectory_id, now))
        }
```
reached from `CompleteRollout` for `Status: failed` (src/ops/complete_rollout.rs:326 `crate::state::MissingTrajectory::for_seal(requested)`, over src/state.rs:1094-1099 `CompletionStatus::Failed => Self::Create`), and stated as a rule by the same module header — src/state.rs:26-31:
```
//! A
//! captured turn is no precondition of marking a rollout FAILED: a rollout that failed
//! before it issued any inference call is the normal case of it, so that mark is what
//! establishes the trajectory and its terminal status, under the same lock that applies
//! the transition ([`MissingTrajectory::for_seal`])
```

Test coverage of both facts the field doc denies (so the fix is doc-only and leaves every test unchanged):
* src/state.rs:2067-2123 `the_rollout_path_keys_the_store_by_the_job_identity_with_no_job_resolved` asserts `keys == vec![trajectory_key(&first, "traj-1")]` and that a later ARN spelling differing only in account reaches the SAME record — i.e. the key is the identity, not the ARN.
* tests/all/rollout_resolution_is_one_path.rs:419-439 asserts a served seal stores `Stored { status: "ready", turns: sealed_turns, .. }` where `sealed_turns` is `0` for a pair nothing sampled — a stored trajectory the emulator served no turn for.

## Steps to Reproduce

1. Open services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/state.rs and read the `trajectories` field doc at lines 476-478: "Every trajectory this emulator has served a turn for, keyed by `(JobArn, TrajectoryId)`".
2. Read `trajectory_key` at lines 424-427 in the same file: the first half of the key is `job_identity(job_arn)` — the `<category>/<name>` resource path — not the `JobArn`; the module header (lines 5-7) and the `TrajectoryKey` doc (lines 404-406) both say so explicitly.
3. Read `serve_rollout_trajectory`'s `MissingTrajectory::Create` arm at lines 1267-1280: it inserts a trajectory for a pair this store holds nothing under, reached by `CompleteRollout` with `Status: failed` (src/ops/complete_rollout.rs:326), so the map also holds trajectories no turn was ever served for — as the module header at lines 26-31 states and tests/all/rollout_resolution_is_one_path.rs:419-439 asserts (`turns: 0`).
4. Conclude that the field doc states two rules the file's other statements and its code both contradict.
