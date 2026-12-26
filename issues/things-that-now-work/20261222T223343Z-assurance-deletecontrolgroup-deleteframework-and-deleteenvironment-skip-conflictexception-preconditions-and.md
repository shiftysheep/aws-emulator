Issue-Source: trace-sweep-divergence
Issue-Trace: assurance-control-group-delete-requires-empty-group
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: assurance-control-group-delete-requires-empty-group assurance-custom-framework-control-tree-edits assurance-draft-control-edit-and-delete assurance-draft-framework-delete-order assurance-control-group-lifecycle-in-draft-framework assurance-custom-framework-publish-enable-disable assurance-framework-enablement-in-project assurance-project-scope-lifecycle-in-own-environment
Issue-Shape-Id: com.amazonaws.assurance#Assurance
Issue-Key: assurance|DeleteControlGroup|4xx->2xx|$
Issue-Key: assurance|DeleteControlGroup|4xx->2xx|status
Issue-Key: assurance|GetControlGroup|2xx->4xx|$.controlGroup
Issue-Key: assurance|GetControlGroup|2xx->4xx|status
Issue-Key: assurance|DeleteControlGroup|2xx->4xx|$
Issue-Key: assurance|DeleteControlGroup|2xx->4xx|status
Issue-Key: assurance|DeleteFramework|4xx->2xx|$
Issue-Key: assurance|DeleteFramework|4xx->2xx|status
Issue-Key: assurance|DeleteFramework|2xx->4xx|$
Issue-Key: assurance|DeleteFramework|2xx->4xx|status
Issue-Key: assurance|DeleteEnvironment|4xx->2xx|$
Issue-Key: assurance|DeleteEnvironment|4xx->2xx|status
Issue-Key: assurance|DeleteProject|2xx->4xx|$.message
Issue-Key: assurance|DeleteProject|2xx->4xx|status
Issue-Key: assurance|ListProjects|2xx->4xx|$.projects
Issue-Key: assurance|ListProjects|2xx->4xx|status
Issue-Key: assurance|DeleteEnvironment|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.assurance#Assurance
Issue-Trace-Services: com.amazonaws.assurance#Assurance
Issue-Commit: 8c121e74b5b9bf1a261458e3e919e1f795cca938

# DeleteControlGroup DeleteFramework and DeleteEnvironment skip ConflictException preconditions and delete anyway

> _Note: this issue was identified against the code base at commit `8c121e74b5b9bf1a261458e3e919e1f795cca938`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteControlGroup

## Description
The three container-delete operations of assurance (DeleteControlGroup, DeleteFramework, DeleteEnvironment) do not evaluate their documented pre-delete preconditions. Each one returns 200 and REMOVES the container even though the container is non-empty or still enabled, where AWS refuses with ConflictException (409) and leaves the container intact. Because the container is gone, every later step that addresses it or its children then fails with a spurious 404, so one missing guard corrupts the whole remainder of the fixture. This bundle carries 10 causes: 3 missing guards and the 7 cascade divergences they produce. All 10 must be closed before submitting.

Cause 1 of 10: DeleteControlGroup does not refuse a non-empty control group.
AWS: Smithy: DeleteControlGroup documentation - "Deletes a control group. The group must be empty (no child controls) before you delete it."; modeled error ConflictException, httpError 409. The recorded response is HTTP 409 with body {"__type": "com.amazon.truenorthfrontendservice#ConflictException", "message": "Control group contains controls. Delete all controls in the group first."} - that message is entirely fixed text with no variable parts.
Emulator: returns HTTP 200 with an empty body {} and deletes the group together with its controls.
Why: a client that relies on the 409 to detect "you still have controls under this group" gets a success instead, and its controls are silently destroyed - a data-loss difference, not a cosmetic one.
Fix: DeleteControlGroup's handler, in the precondition check that must count the group's child controls before mutating state.
Traces: assurance-control-group-delete-requires-empty-group#task#6 (representative); also assurance-custom-framework-control-tree-edits#task#15, assurance-draft-control-edit-and-delete#task#12, assurance-draft-framework-delete-order#task#6.

Cause 2 of 10: GetControlGroup cannot read back a control group the refused delete should have preserved.
AWS: Smithy: GetControlGroup, output member controlGroup required, readonly; ResourceNotFoundException httpError 404. Because the preceding delete is refused with 409, the group still exists, so AWS answers HTTP 200 with the controlGroup object (controlId, framework, frameworkVersion, title, type).
Emulator: HTTP 404 and no controlGroup member, because cause 1 already removed the group.
Why: a client reading back a resource it was told it could not delete sees it as gone; any reconcile loop concludes the resource was deleted.
Fix: follows from cause 1 - GetControlGroup's handler needs no change once the delete stops mutating state on a refused precondition.
Traces: assurance-control-group-delete-requires-empty-group#task#7.

Cause 3 of 10: DeleteControlGroup of a now-empty group 404s because the group was already wrongly removed.
AWS: Smithy: DeleteControlGroup, idempotent, output shape empty; after the child controls are deleted the group is empty and the delete succeeds with HTTP 200 and an empty body.
Emulator: HTTP 404 with {"__type": "com.amazon.truenorthfrontendservice#ResourceNotFoundException", "message": "Control group not found: <controlGroupId>"} - the id is a request value; the fixed text is "Control group not found: ".
Why: the legitimate cleanup step fails, so a client's teardown reports an error for a resource it created successfully.
Fix: follows from cause 1, in DeleteControlGroup's handler/state interaction.
Traces: assurance-control-group-delete-requires-empty-group#task#11; also assurance-control-group-lifecycle-in-draft-framework#task#14, assurance-custom-framework-control-tree-edits#task#18, assurance-draft-control-edit-and-delete#task#14, assurance-draft-framework-delete-order#task#11.

Cause 4 of 10: DeleteFramework does not refuse a framework that is still enabled in a project.
AWS: Smithy: DeleteFramework documentation - "Before you delete a framework, you must disable it in every project where it is enabled. Otherwise, you receive a ConflictException."; modeled error ConflictException, httpError 409. Recorded response: HTTP 409, {"__type": "com.amazon.truenorthfrontendservice#ConflictException", "message": "Framework <framework> version <frameworkVersion> is currently enabled and must be disabled before deletion"} - fixed text "Framework ", " version ", " is currently enabled and must be disabled before deletion", with the framework name and version taken from the request.
Emulator: HTTP 200 with empty body {}, and the framework is deleted while still enabled.
Why: a client that enables a framework in a project and relies on the 409 as a safety interlock loses the framework and every enablement that referenced it.
Fix: DeleteFramework's handler, in the precondition check for project enablements.
Traces: assurance-custom-framework-publish-enable-disable#task#11; also assurance-framework-enablement-in-project#task#12.

Cause 5 of 10: DeleteFramework of the disabled framework then 404s because cause 4 already removed it.
AWS: Smithy: DeleteFramework, idempotent, empty output. Once the framework is disabled the delete succeeds: HTTP 200, empty body.
Emulator: HTTP 404 with {"__type": "com.amazon.truenorthfrontendservice#ResourceNotFoundException", "message": "Framework not found: <framework>"} - fixed text "Framework not found: " plus the requested framework name.
Why: the disable-then-delete sequence AWS documents cannot complete against the emulator.
Fix: follows from cause 4, in DeleteFramework's handler/state interaction.
Traces: assurance-custom-framework-publish-enable-disable#task#14.

Cause 6 of 10: teardown DeleteFramework 404s after the framework was removed by an earlier unrefused delete.
AWS: Smithy: DeleteFramework, idempotent, empty output; the framework still exists at teardown because the earlier non-empty delete was refused, so AWS answers HTTP 200.
Emulator: HTTP 404.
Why: fixture teardown fails and the emulator's state is left inconsistent with what the client believes it owns.
Fix: follows from causes 1 and 4 - DeleteFramework must not remove state when a precondition fails.
Traces: assurance-draft-framework-delete-order#teardown#17.

Cause 7 of 10: DeleteEnvironment does not refuse an environment that still has projects.
AWS: Smithy: DeleteEnvironment, modeled error ConflictException httpError 409 (documentation: "Deletes a governance environment."; the precondition is recorded behavior only). Recorded response: HTTP 409, {"__type": "com.amazon.truenorthfrontendservice#ConflictException", "message": "The environment has projects. Delete the environment's projects, then delete the environment"} - entirely fixed text, no variable parts.
Emulator: HTTP 200 with empty body {}, and the environment plus its projects are deleted.
Why: the highest-level container is destroyed with all its projects when AWS would have refused; a client loses every project under the environment.
Fix: DeleteEnvironment's handler, in the precondition check that must count the environment's projects.
Traces: assurance-project-scope-lifecycle-in-own-environment#task#13.

Cause 8 of 10: DeleteProject 404s with an environment-level not-found after cause 7 removed the environment.
AWS: Smithy: DeleteProject, idempotent, output member message (String); with the environment intact the project delete succeeds: HTTP 200 with a message naming the deleted project.
Emulator: HTTP 404 with message "Environment not found: <environmentArn>" - the environment id is a request value.
Why: the client is told its environment does not exist while deleting a project it just created there; the error names the wrong resource kind entirely.
Fix: follows from cause 7, in DeleteEnvironment's handler/state interaction.
Traces: assurance-project-scope-lifecycle-in-own-environment#task#14.

Cause 9 of 10: ListProjects 404s on the environment instead of returning an empty project list.
AWS: Smithy: ListProjects, readonly, paginated, output member projects (ProjectSummaryList); with the environment intact and its projects deleted, AWS answers HTTP 200 with projects: [].
Emulator: HTTP 404 and no projects member, because the environment no longer exists.
Why: an empty collection and a missing parent are different states; a client paging projects cannot distinguish "no projects" from "environment gone".
Fix: follows from cause 7, in DeleteEnvironment's handler/state interaction.
Traces: assurance-project-scope-lifecycle-in-own-environment#task#16.

Cause 10 of 10: teardown DeleteEnvironment 404s because the environment was already removed by the unrefused delete.
AWS: Smithy: DeleteEnvironment, idempotent, empty output; the environment still exists at teardown because the earlier delete was refused with 409, so AWS answers HTTP 200.
Emulator: HTTP 404.
Why: teardown of the resource the fixture created fails.
Fix: follows from cause 7, in DeleteEnvironment's handler/state interaction.
Traces: assurance-project-scope-lifecycle-in-own-environment#teardown#20.

Not covered by any open issue: the open issues 20261220T102308Z-assurance-control-group-reads-validation-and-updates-diverge-stale.md and 20261218T135005Z-assurance-default-project-not-system-managed-and-recreated-project.md touch control groups and projects but cover stale reads, id-length validation and the DEFAULT project, not these delete preconditions; the replay reports no owner for any of the 10 clusters here.

## Evidence
Cause 1 - DeleteControlGroup, assurance-control-group-delete-requires-empty-group#task#6: expected 409 with {"__type":"com.amazon.truenorthfrontendservice#ConflictException","message":"Control group contains controls. Delete all controls in the group first."}; got 200 with {} (cluster of 4 steps).
Cause 2 - GetControlGroup, same fixture task#7: expected 200 with $.controlGroup present; got 404 and $.controlGroup missing.
Cause 3 - DeleteControlGroup, same fixture task#11: expected 200 with {}; got 404 with {"__type":"...#ResourceNotFoundException","message":"Control group not found: GRP-B"} (cluster of 5 steps).
Cause 4 - DeleteFramework, assurance-custom-framework-publish-enable-disable#task#11: expected 409 with message "Framework <name> version <version> is currently enabled and must be disabled before deletion"; got 200 with {} (cluster of 2 steps).
Cause 5 - DeleteFramework, same fixture task#14: expected 200 with {}; got 404 with {"__type":"...#ResourceNotFoundException","message":"Framework not found: <name>"}.
Cause 6 - DeleteFramework, assurance-draft-framework-delete-order#teardown#17: expected status 200, got 404.
Cause 7 - DeleteEnvironment, assurance-project-scope-lifecycle-in-own-environment#task#13: expected 409 with {"__type":"...#ConflictException","message":"The environment has projects. Delete the environment's projects, then delete the environment"}; got 200 with {}.
Cause 8 - DeleteProject, same fixture task#14: expected 200 with $.message "Project deleted: <project>"; got 404 with $.message "Environment not found: <environmentArn>".
Cause 9 - ListProjects, same fixture task#16: expected 200 with $.projects = []; got 404 with $.projects missing.
Cause 10 - DeleteEnvironment, same fixture teardown#20: expected status 200, got 404.
Model evidence: Smithy DeleteControlGroup/DeleteFramework/DeleteEnvironment each declare ConflictException with httpError 409 and an empty output shape; GetControlGroup declares a required controlGroup output member; ListProjects declares a projects output list.

## Steps to Reproduce
1. git_clone, then replay_wire_corpus against the built emulator.
2. Cause 1-3: replay fixture assurance-control-group-delete-requires-empty-group. Create a custom framework, create control group GRP-B, create a control inside it, then call DeleteControlGroup for GRP-B (step task#6) - the emulator answers 200 and removes the group instead of 409 ConflictException. GetControlGroup GRP-B (task#7) then 404s, and the later DeleteControlGroup of the emptied group (task#11) 404s.
3. Cause 4-6: replay assurance-custom-framework-publish-enable-disable. Publish a custom framework, enable it in a project, then DeleteFramework (task#11) - the emulator answers 200 instead of 409; the disable-then-delete at task#14 then 404s. assurance-draft-framework-delete-order#teardown#17 shows the same cascade from the non-empty-framework path.
4. Cause 7-10: replay assurance-project-scope-lifecycle-in-own-environment. With a project present in the environment, call DeleteEnvironment (task#13) - the emulator answers 200 and removes the environment instead of 409; DeleteProject (task#14), ListProjects (task#16) and the teardown DeleteEnvironment (teardown#20) then all 404 with "Environment not found".
