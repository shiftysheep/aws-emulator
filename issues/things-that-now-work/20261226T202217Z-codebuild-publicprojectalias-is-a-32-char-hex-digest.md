Issue-Source: trace-sweep-divergence
Issue-Trace: codebuild-project-visibility-empty-and-unassumable-role
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codebuild-project-visibility-empty-and-unassumable-role
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild|UpdateProjectVisibility|2xx->2xx|$.publicProjectAlias
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: 3a1d182d83ab625a15a73ea907d1cd5e173c6c3e

# CodeBuild publicProjectAlias is a 32-char hex digest, not an alias of AWS's shape

> _Note: this issue was identified against the code base at commit `3a1d182d83ab625a15a73ea907d1cd5e173c6c3e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProjectVisibility

## Description
Cause 1 of 1: UpdateProjectVisibility answers HTTP 200 with a publicProjectAlias whose SHAPE is not the shape AWS's alias has, so the step's shape assertion on that member fails even though its literal value is deliberately not asserted.

AWS: recorded behavior only for the FORMAT. Smithy: UpdateProjectVisibility.publicProjectAlias targets NonEmptyString (@length min 1) and is documented only as "Contains the project identifier used with the public build APIs" (same member on the Project shape, returned by BatchGetProjects), so the model puts no pattern on it. The corpus therefore asserts the member's shape rather than its value ('<shaped-not-asserted>'), and the recorded AWS alias is a hyphenated UUID-form identifier - 36 characters, lowercase hex in 8-4-4-4-12 groups, as AWS's own update-project-visibility response examples show (e.g. "a1b2c3d4-5678-90ab-cdef-EXAMPLE11111") - which is the token that goes into the public build URL https://<region>.codebuild.aws/project/<publicProjectAlias>. Fixed part of the contract: status 200, the member present on every successful visibility update (both PUBLIC_READ and PRIVATE), stable for a given project across later reads; variable part: the identifier itself, which is per-project and never comparable across runs.

Emulator: returns a 32-character unhyphenated hex string - the first 16 bytes of SHA-256(projectArn), hex-encoded (replay saw '5089fb9dcbc7422b03380d5b321bfc3a' where the recording's alias has the grouped-UUID shape). The value is stable per project, which is right, but its form is a bare digest with no hyphen groups and the wrong length, so it belongs to a different shape class than any alias AWS mints.

Why: a client takes publicProjectAlias and composes the public build endpoint/URL from it, or round-trips it into tooling that validates it as a UUID-form identifier. Against the emulator it gets a 32-char digest: URL construction yields an address of a form AWS never issues, and any client-side or SDK-adjacent validation of the identifier's form rejects it. Any test that pins the alias's shape (not its value) fails against the emulator while passing against AWS.

Fix: the alias minting helper used by this operation's state layer - make the derived identifier carry AWS's alias shape (a 36-character hyphenated 8-4-4-4-12 lowercase-hex identifier) while keeping it a deterministic function of the project's ARN, so it stays stable across reads and distinct per project. The same helper feeds Project.publicProjectAlias for BatchGetProjects, so one change covers both the update response and every later read.

Traces: codebuild-project-visibility-empty-and-unassumable-role#task#6 (UpdateProjectVisibility, 200 -> 200, $.publicProjectAlias value/shape mismatch).

## Evidence
Replay cluster divergence_key=service=codebuild|UpdateProjectVisibility|status=200->200|keys=$.publicProjectAlias, verdict=mismatch.
expected_status=200, actual_status=200.
detail: "$.publicProjectAlias: value_mismatch (expected '<shaped-not-asserted>', got '5089fb9dcbc7422b03380d5b321bfc3a')".
Expected: a publicProjectAlias of AWS's alias shape (36-char hyphenated 8-4-4-4-12 lowercase hex, per AWS's documented update-project-visibility response), value itself not asserted.
Actual: '5089fb9dcbc7422b03380d5b321bfc3a' - 32 hex chars, no hyphens; produced by services/service-com-amazonaws-codebuild-codebuild-20161006/src/state.rs:3661 public_project_alias() = hex(SHA-256(projectArn)[..16]), called from src/ops/update_project_visibility.rs:323 and stored on the project at line 324.
Model: smithy_query(operation="UpdateProjectVisibility") -> output publicProjectAlias: NonEmptyString, @length min 1, no pattern; doc "Contains the project identifier used with the public build APIs."

## Steps to Reproduce
1. Replay fixture codebuild-project-visibility-empty-and-unassumable-role against the emulator and stop at step task#6.
2. That step calls UpdateProjectVisibility with the project's ARN (the project was created earlier in the fixture) and a valid projectVisibility.
3. Inspect $.publicProjectAlias in the 200 response: the emulator returns a 32-character unhyphenated hex digest instead of an identifier of AWS's alias shape (36-char hyphenated 8-4-4-4-12 lowercase hex), so the step's shape assertion on that member fails.
4. BatchGetProjects on the same project reports the same malformed alias, since both read the one derived value.
