Issue-Source: trace-sweep-divergence
Issue-Trace: codebuild-start-build-missing-project-answered-before-override-checks
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codebuild-start-build-missing-project-answered-before-override-checks start-build-cloudwatch-logs-override-status-outside-enum start-build-environment-type-override-outside-enum start-build-secondary-artifacts-override-over-twelve start-build-service-role-override-empty-refused codebuild-project-visibility-empty-and-unassumable-role
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild|StartBuild|4xx->4xx|$.__type
Issue-Key: codebuild|StartBuild|4xx->4xx|$.message
Issue-Key: codebuild|UpdateProjectVisibility|2xx->2xx|$.publicProjectAlias
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: ab15b848af2e236c1e5a1bc0f6b1ddc452bfca2c

# codebuild: StartBuild override validation precedes project lookup and uses generic messages; UpdateProjectVisibility alias is a bare UUID

> _Note: this issue was identified against the code base at commit `ab15b848af2e236c1e5a1bc0f6b1ddc452bfca2c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
Replay of the simparity-wire-aws-v1 corpus against this emulator surfaced 3 net-new CodeBuild causes (18 mismatched steps overall, 13 of them in these clusters). All three are request-refusal/response-shape faults on the CodeBuild front end; none of them is covered by an open issue (the open CodeBuild issues all concern builds that never leave QUEUED/PROVISIONING, e.g. 20261226T080039Z-codebuild-builds-started-by-startbuild-never-leave..., which is a different fault: here the request is refused, or answered, before any build runs).

Cause 1 of 3: StartBuild answers an override-constraint refusal instead of ResourceNotFoundException when the named project does not exist.
  AWS: Smithy: StartBuild.projectName is @required NonEmptyString and StartBuild models ResourceNotFoundException (client error, HTTP 400). Recorded behavior: AWS resolves the project named by projectName BEFORE it judges any *Override member, so a StartBuild for a project that does not exist is answered 400 with __type "ResourceNotFoundException" and message "Project cannot be found: <projectArn>" even when the same request also carries an override that could not be accepted (here timeoutInMinutesOverride outside BuildTimeOut's @range min 5 / max 2160). Fixed text of that message is "Project cannot be found: "; the variable part is the ARN CodeBuild composes for the requested project from the request's projectName plus the account and region of the call.
  Emulator: the request is refused by the centralized deserialize->validate walk before the handler ever looks the project up, so the reply is 400 with __type "InvalidInputException" and message "Invalid timeout. Should be between 5 minutes and 36 hours". The handler's only project-existence check lives inside the write pass (services/service-com-amazonaws-codebuild-codebuild-20161006/src/ops/start_build.rs:759-768), which is reached only after modeled-constraint validation has already answered.
  Why: a client that distinguishes "this project does not exist" (create/bootstrap it, or fail the deploy) from "this request was malformed" (fix the override) is told the wrong thing, and an SDK/waiter that catches ResourceNotFoundException to branch sees InvalidInputException instead and either retries forever or aborts. The 6 affected steps in this cluster probe the same ordering with different override members, so the ordering — not one member — is the defect.
  Fix: the StartBuild handler's validation order — project resolution (and its ResourceNotFoundException) must run before any override member is judged, which means the override/range/enum checks cannot be left to the pre-handler modeled-constraint walk for this operation.
  Traces: codebuild-start-build-missing-project-answered-before-override-checks#task#3 (representative) and the same fixture's task#4..task#8.

Cause 2 of 3: StartBuild override refusals carry the framework's generic constraint-violation text instead of CodeBuild's own InvalidInputException wording.
  AWS: Smithy: StartBuild models InvalidInputException (client, HTTP 400); logsConfigOverride targets LogsConfig whose cloudWatchLogs.status is the LogsConfigStatusType enum [ENABLED, DISABLED]; environmentTypeOverride targets the EnvironmentType enum; secondaryArtifactsOverride is @length max 12; serviceRoleOverride is NonEmptyString (@length min 1). Recorded behavior: AWS answers each of these 400 InvalidInputException with a CodeBuild-authored, member-specific sentence — for the cloudWatchLogs case "Invalid logsConfig: cloudWatchLogs status must be 'ENABLED' or 'DISABLED'", whose fixed text is the whole sentence and whose only variable parts are the config/member names it is reporting on (the rejected value is NOT echoed).
  Emulator: the status (400) and __type (InvalidInputException) match, but the message is the generic modeled-constraint rendering: "1 validation error detected: Value 'PAUSED' at 'logsConfigOverride.cloudWatchLogs.status' failed to satisfy constraint: Member must satisfy enum value set: [ENABLED, DISABLED]". The other members in this cluster (environmentTypeOverride outside its enum, secondaryArtifactsOverride over twelve entries, an empty serviceRoleOverride) diverge the same way: the wire path (the pre-handler constraint walk) authors the text rather than the operation.
  Why: the error message is part of the contract for these refusals — tests, CI logs and operator tooling match on CodeBuild's sentence, and a client that parses it to name the offending setting gets a different grammar, a different member path spelling and a leaked rejected value.
  Fix: StartBuild's validation/error serialization for the *Override members — these refusals belong to the operation's own validation, emitting CodeBuild's per-member InvalidInputException text, not the shared modeled-constraint message builder.
  Traces: start-build-cloudwatch-logs-override-status-outside-enum#task#3 and #task#4; start-build-environment-type-override-outside-enum#task#3 and #task#4; start-build-secondary-artifacts-override-over-twelve#task#3; start-build-service-role-override-empty-refused#task#1.

Cause 3 of 3: UpdateProjectVisibility returns a bare UUID as publicProjectAlias.
  AWS: Smithy: UpdateProjectVisibility output member publicProjectAlias targets NonEmptyString (@length min 1), documented as "Contains the project identifier used with the public build APIs." Recorded behavior only: the fixture asserts the SHAPE of publicProjectAlias rather than its literal value (expected '<shaped-not-asserted>'), i.e. AWS returns a public-build identifier of a specific, recognisable form, and a value that does not have that form fails the assertion. The call itself succeeds (200) and projectArn/projectVisibility match.
  Emulator: the 200 body carries publicProjectAlias = a bare RFC-4122 UUID (e.g. 'db404ff6-92ec-45be-afe9-6daf65554a8f'), which does not match the recorded alias shape.
  Why: the alias is the handle a client hands to the public build APIs / public build page; an identifier of the wrong form cannot be used there, so a client that stores the alias from this response and then resolves it is broken, and anything validating the alias's form rejects the emulator's value.
  Fix: the UpdateProjectVisibility handler's response construction — the public-alias generator must mint an alias of the form AWS returns for a project made PUBLIC_READ, and persist it with the project so repeat calls and reads agree.
  Traces: codebuild-project-visibility-empty-and-unassumable-role#task#6.

## Evidence
replay_wire_corpus (trace_set simparity-wire-aws-v1, emulator_up=true, 707 steps, 689 passed, 18 mismatched, score 97.5%) reported 3 divergence clusters, all service=codebuild, none carrying stub_path or owned_by:

1) fixture codebuild-start-build-missing-project-answered-before-override-checks, step task#6 [cluster rep task#3], StartBuild, verdict mismatch, expected_status 400 / actual_status 400, affected_count 6 (task#3..task#8):
   $.__type: expected 'ResourceNotFoundException', got 'InvalidInputException'
   $.message: expected 'Project cannot be found: arn:aws:codebuild:us-west-2:000000000000:project/sim2real-probe-cb-noproj-578b587c', got 'Invalid timeout. Should be between 5 minutes and 36 hours'
   (the ARN and project suffix above are that run's values; the requirement is the fixed text 'Project cannot be found: ' plus the ARN of the requested project.)

2) fixture start-build-cloudwatch-logs-override-status-outside-enum, step task#3, StartBuild, verdict mismatch, expected_status 400 / actual_status 400, affected_count 6 (also start-build-cloudwatch-logs-override-status-outside-enum#task#4, start-build-environment-type-override-outside-enum#task#3 and #task#4, start-build-secondary-artifacts-override-over-twelve#task#3, start-build-service-role-override-empty-refused#task#1):
   $.message: expected "Invalid logsConfig: cloudWatchLogs status must be 'ENABLED' or 'DISABLED'", got "1 validation error detected: Value 'PAUSED' at 'logsConfigOverride.cloudWatchLogs.status' failed to satisfy constraint: Member must satisfy enum value set: [ENABLED, DISABLED]"
   ($.__type matched: InvalidInputException. Only the message text diverges.)

3) fixture codebuild-project-visibility-empty-and-unassumable-role, step task#6, UpdateProjectVisibility, verdict mismatch, expected_status 200 / actual_status 200, affected_count 1:
   $.publicProjectAlias: value_mismatch (expected '<shaped-not-asserted>', got 'db404ff6-92ec-45be-afe9-6daf65554a8f')

Model evidence (services/service-com-amazonaws-codebuild-codebuild-20161006/smithy-model/com-amazonaws-codebuild-codebuild-20161006.json): StartBuild errors = AccountLimitExceededException | InvalidInputException | ResourceNotFoundException, all client/HTTP 400; projectName @required NonEmptyString; timeoutInMinutesOverride -> BuildTimeOut @range 5..2160; secondaryArtifactsOverride @length 0..12; serviceRoleOverride NonEmptyString @length min 1; logsConfigOverride -> LogsConfig. UpdateProjectVisibility output publicProjectAlias -> NonEmptyString, doc "Contains the project identifier used with the public build APIs."

Code evidence: services/service-com-amazonaws-codebuild-codebuild-20161006/src/ops/start_build.rs:759-768 is the handler's only project-existence check and it sits inside the write pass, after the framework's deserialize->validate walk has already refused the request.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it; confirm /__admin/health answers 200.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: replay fixture codebuild-start-build-missing-project-answered-before-override-checks, steps task#3..task#8 — each sends StartBuild for a project name that was never created while also carrying an override that cannot be accepted (task#3 uses timeoutInMinutesOverride outside 5..2160). Expect 400 __type ResourceNotFoundException, message 'Project cannot be found: <arn of the requested project>'; observe 400 InvalidInputException 'Invalid timeout. Should be between 5 minutes and 36 hours'.
4. Cause 2: replay start-build-cloudwatch-logs-override-status-outside-enum#task#3 (StartBuild on an existing project with logsConfigOverride.cloudWatchLogs.status = 'PAUSED'). Expect 400 InvalidInputException with message "Invalid logsConfig: cloudWatchLogs status must be 'ENABLED' or 'DISABLED'"; observe the generic "1 validation error detected: ... failed to satisfy constraint: Member must satisfy enum value set: [ENABLED, DISABLED]". Same for start-build-environment-type-override-outside-enum#task#3/#task#4, start-build-secondary-artifacts-override-over-twelve#task#3 and start-build-service-role-override-empty-refused#task#1.
5. Cause 3: replay codebuild-project-visibility-empty-and-unassumable-role#task#6 (UpdateProjectVisibility to PUBLIC_READ) and inspect the 200 body's publicProjectAlias — it is a bare UUID rather than a public-build identifier of the recorded form.
