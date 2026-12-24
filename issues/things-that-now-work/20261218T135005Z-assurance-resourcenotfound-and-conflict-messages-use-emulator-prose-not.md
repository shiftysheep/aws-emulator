Issue-Source: trace-sweep-divergence
Issue-Trace: assurance-environment-lookup-and-paging-refusals
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: assurance-environment-lookup-and-paging-refusals assurance-project-addressed-by-bare-environment-id assurance-custom-framework-get-update-and-delete assurance-project-create-get-list-delete-lifecycle assurance-project-scope-lifecycle-in-own-environment assurance-project-update-resource-filters assurance-project-filter-limit-name-pattern-and-paging assurance-custom-framework-draft-create-and-delete
Issue-Shape-Id: com.amazonaws.assurance#Assurance
Issue-Key: assurance|GetEnvironment|4xx->4xx|$.message
Issue-Key: assurance|GetFramework|4xx->4xx|$.message
Issue-Key: assurance|GetProject|4xx->4xx|$.message
Issue-Key: assurance|ListProjects|4xx->4xx|$.message
Issue-Key: assurance|CreateFramework|4xx->4xx|$.message
Issue-Key: assurance|DeleteProject|2xx->2xx|$.message
Issue-Finder-Service: com.amazonaws.assurance#Assurance
Issue-Trace-Services: com.amazonaws.assurance#Assurance
Issue-Commit: 45ac5e5342598784795728d1d9b3dc3cfe169110

# ResourceNotFound and Conflict messages use emulator prose not AWS wording

> _Note: this issue was identified against the code base at commit `45ac5e5342598784795728d1d9b3dc3cfe169110`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEnvironment

## Description
The status codes are right but every not-found / already-exists / deleted message in this emulator is written in its own sentence-style prose (trailing period, environment context appended, identifier re-formatted) instead of AWS Assurance's `<ResourceKind> not found: <identifier>` / `<ResourceKind> already exists: <identifier> version <version>` / `<ResourceKind> deleted: <identifier>` templates. In each template the only variable part is the identifier taken from the request; the rest is fixed text. 6 causes.

Cause 1 of 6 — GetEnvironment not-found message.
AWS: Smithy: GetEnvironment error ResourceNotFoundException (httpError 404), message required. Recorded message: `Environment not found: <environmentId>` — fixed text "Environment not found: " plus the bare environment id, even when the request addressed the environment by ARN (EnvironmentLookup.environmentArn accepts a bare id or an ARN; the message always names the id).
Emulator: 404 with `Environment arn:aws:assurance:us-west-2:<account>:environment/<id> not found.` — it reflects the request's ARN form back and appends a period.
Why: clients that parse the identifier out of the message, or assert on AWS's message, mis-handle a correct 404.
Fix: GetEnvironment's error construction in its handler (shared not-found message builder for environments).
Traces: assurance-environment-lookup-and-paging-refusals#task#1, #task#2; assurance-project-addressed-by-bare-environment-id#task#6.

Cause 2 of 6 — GetFramework not-found message. AWS: `Framework not found: <frameworkName>` (the version is not named). Emulator: `Framework <frameworkName> version <version> not found in environment <environmentId>.` Traces: assurance-custom-framework-get-update-and-delete#task#8.

Cause 3 of 6 — GetProject not-found message. AWS: `Project not found: <projectName>`. Emulator: `Project <projectName> not found in environment <environmentId>.` Traces: assurance-project-addressed-by-bare-environment-id#task#8; assurance-project-create-get-list-delete-lifecycle#task#9, #task#11; assurance-project-scope-lifecycle-in-own-environment#task#15; assurance-project-update-resource-filters#task#9.

Cause 4 of 6 — ListProjects unknown-environment message. AWS: `Environment not found: <identifier>`. Emulator: `Environment <identifier> not found.` Traces: assurance-project-filter-limit-name-pattern-and-paging#task#11.

Cause 5 of 6 — CreateFramework conflict message. AWS: Smithy: CreateFramework error ConflictException (httpError 409, "resource already exists"); recorded message `Framework already exists: <frameworkName> version <frameworkVersion>` — fixed text with the name and version from the request. Emulator: `A framework named <frameworkName> version <frameworkVersion> already exists in environment <environmentId>.` Traces: assurance-custom-framework-draft-create-and-delete#task#6; assurance-custom-framework-get-update-and-delete#task#5.

Cause 6 of 6 — DeleteProject success message. AWS: 200 with `message` = `Project deleted: <projectName>`. Emulator: `Deleted project <projectName>.` Fix: DeleteProject's output serializer/handler. Traces: assurance-project-addressed-by-bare-environment-id#task#7; assurance-project-create-get-list-delete-lifecycle#task#10; assurance-project-filter-limit-name-pattern-and-paging#task#12, #task#13; assurance-project-scope-lifecycle-in-own-environment#task#14; assurance-project-update-resource-filters#task#8.

## Evidence
Representative (cause 1), fixture assurance-environment-lookup-and-paging-refusals step task#1, GetEnvironment, 404 expected and 404 received, $.message:
  expected: 'Environment not found: <environmentId>'
  actual:   'Environment arn:aws:assurance:us-west-2:<account>:environment/<environmentId> not found.'
Cause 2: expected 'Framework not found: <name>' vs actual 'Framework <name> version <version> not found in environment <environmentId>.'
Cause 3: expected 'Project not found: <name>' vs actual 'Project <name> not found in environment <environmentId>.'
Cause 4: expected 'Environment not found: <name>' vs actual 'Environment <name> not found.'
Cause 5: expected 'Framework already exists: <name> version <version>' vs actual 'A framework named <name> version <version> already exists in environment <environmentId>.'
Cause 6: expected 'Project deleted: <name>' vs actual 'Deleted project <name>.'
16 fixture steps across 6 clusters.

## Steps to Reproduce
1. Replay fixture assurance-environment-lookup-and-paging-refusals step task#1: GetEnvironment for an environment that does not exist; compare $.message with AWS's 'Environment not found: <id>'.
2. assurance-custom-framework-get-update-and-delete#task#8: GetFramework for an unknown version.
3. assurance-project-addressed-by-bare-environment-id#task#8: GetProject after delete.
4. assurance-project-filter-limit-name-pattern-and-paging#task#11: ListProjects on an unknown environment.
5. assurance-custom-framework-draft-create-and-delete#task#6: CreateFramework with an existing name+version (409).
6. assurance-project-addressed-by-bare-environment-id#task#7: DeleteProject success body.
