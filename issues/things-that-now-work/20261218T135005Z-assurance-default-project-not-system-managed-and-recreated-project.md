Issue-Source: trace-sweep-divergence
Issue-Trace: assurance-project-scope-lifecycle-in-own-environment
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: assurance-project-scope-lifecycle-in-own-environment assurance-project-create-get-list-delete-lifecycle
Issue-Shape-Id: com.amazonaws.assurance#Assurance
Issue-Key: assurance|CreateProject|4xx->2xx|$.__type
Issue-Key: assurance|CreateProject|4xx->2xx|$.message
Issue-Key: assurance|CreateProject|4xx->2xx|status
Issue-Key: assurance|ListProjects|2xx->2xx|$.projects[*]
Issue-Key: assurance|CreateProject|2xx->4xx|$.project
Issue-Key: assurance|CreateProject|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.assurance#Assurance
Issue-Trace-Services: com.amazonaws.assurance#Assurance
Issue-Commit: 45ac5e5342598784795728d1d9b3dc3cfe169110

# DEFAULT project not system-managed and recreated project names conflict

> _Note: this issue was identified against the code base at commit `45ac5e5342598784795728d1d9b3dc3cfe169110`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProject

## Description
This emulator treats the reserved DEFAULT project as an ordinary one and leaves deleted project names occupied. 3 causes.

Cause 1 of 3 — CreateProject/UpdateProject/DeleteProject on the DEFAULT project are accepted instead of refused.
AWS: Smithy: CreateProject errors include ValidationException (httpError 400). Recorded: operating on the DEFAULT project returns 400 with __type `com.amazon.truenorthfrontendservice#ValidationException` and message `The DEFAULT project is system-managed and cannot be created, updated, or deleted.` — entirely fixed text, no variable parts. The refusal is name-based and, per the recording, applies to the exact name DEFAULT only.
Emulator: 200 with a success body, no error at all, and the project is created in state.
Why: a client gets a second, writable 'DEFAULT' project that AWS would never let it create, and code that relies on DEFAULT being immutable corrupts the environment's project set.
Fix: CreateProject's validation (plus the update and delete handlers' reserved-name guard).
Traces: assurance-project-scope-lifecycle-in-own-environment#task#9, #task#10, #task#11, #task#12.

Cause 2 of 3 — ListProjects returns the projects created by cause 1. AWS: ListProjects returns ProjectSummary entries for the environment's projects; after AWS has refused the DEFAULT-name creates the listing contains none of them. Emulator: the listing contains {'project': 'DEFAULT'}, {'project': 'Default'}, {'project': 'default'} and the environment's other project as extra entries where the recording expects none. Note this cluster is a consequence of cause 1 for the exact name DEFAULT, but the 'Default'/'default' entries show the emulator also accepts case variants the recording's listing does not contain. Fix: same reserved-name guard; ListProjects itself is faithful. Traces: assurance-project-scope-lifecycle-in-own-environment#task#16.

Cause 3 of 3 — CreateProject returns 409 for a project name that was deleted. AWS: Smithy: CreateProject errors include ConflictException (409) for an existing project; a name freed by DeleteProject is reusable, and the recording shows the re-create returning 200 with $.project = <projectName>. Emulator: 409 ConflictException and no $.project — the delete left the name registered (same stale-state family as the deleted-resource reads filed separately). Why: a create/delete/create cycle, which AWS allows, fails permanently. Fix: DeleteProject's state mutation must free the name in the project store. Traces: assurance-project-create-get-list-delete-lifecycle#task#7; assurance-project-scope-lifecycle-in-own-environment#task#4.

## Evidence
Representative (cause 1), fixture assurance-project-scope-lifecycle-in-own-environment step task#9, CreateProject: status expected 400, got 200; $.__type missing (expected 'com.amazon.truenorthfrontendservice#ValidationException'); $.message missing (expected 'The DEFAULT project is system-managed and cannot be created, updated, or deleted.'); 4 affected steps.
Cause 2, same fixture task#16, ListProjects 200/200: $.projects[0..3] extra — {'project': 'DEFAULT'}, {'project': 'Default'}, {'project': 'default'}, {'project': '<other project>'} where none were expected.
Cause 3, assurance-project-create-get-list-delete-lifecycle#task#7, CreateProject: status expected 200, got 409; $.project missing (expected the project name).

## Steps to Reproduce
1. Replay fixture assurance-project-scope-lifecycle-in-own-environment to task#9: CreateProject with project='DEFAULT'. Observe 200 instead of a 400 ValidationException.
2. Continue to task#16: ListProjects shows DEFAULT/Default/default entries the recording does not contain.
3. assurance-project-create-get-list-delete-lifecycle#task#7: create a project, DeleteProject it, create it again with the same name — the emulator answers 409 where AWS answers 200.
