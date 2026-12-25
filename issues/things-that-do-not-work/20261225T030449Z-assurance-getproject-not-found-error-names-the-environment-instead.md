Issue-Source: trace-sweep-divergence
Issue-Trace: assurance-project-scope-lifecycle-in-own-environment
Issue-Step: task#15
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: assurance-project-scope-lifecycle-in-own-environment
Issue-Shape-Id: com.amazonaws.assurance#Assurance
Issue-Key: assurance|GetProject|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.assurance#Assurance
Issue-Trace-Services: com.amazonaws.assurance#Assurance
Issue-Commit: f7bc9870944670251f855f133bb52caedba91477

# GetProject not-found error names the environment instead of the missing project

> _Note: this issue was identified against the code base at commit `f7bc9870944670251f855f133bb52caedba91477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProject

## Description
GetProject's ResourceNotFoundException reports the wrong resource kind: when the requested project cannot be resolved, the emulator answers with an environment-level not-found message naming the environmentArn, instead of a project-level not-found message naming the requested project.

This bundle carries 1 cause.

Cause 1 of 1: GetProject 404 body reports 'Environment not found: <environmentArn>' where AWS reports 'Project not found: <project>'.
AWS: Smithy (services/service-com-amazonaws-assurance-assurance/smithy-model/com-amazonaws-assurance-assurance.json): GetProject is readonly, input members environmentArn (required, EnvironmentArn, @length 3-2048) and project (required, ProjectName, @length 1-256); modeled errors include ResourceNotFoundException with httpError 404. The recorded response for a GetProject of a project that no longer exists under an existing environment is HTTP 404 with body {"__type": "com.amazon.truenorthfrontendservice#ResourceNotFoundException", "message": "Project not found: <project>"} — the fixed text is "Project not found: " and the only variable part is the project name taken verbatim from the request's `project` member. Which resource the error names is the requirement: the environment resolved, the project did not, so the error is about the project.
Emulator: HTTP 404 (status matches) but the body's $.message is "Environment not found: <environmentArn>" — the fixed text "Environment not found: " with the request's environmentArn interpolated. In the replayed step the emulator returned "Environment not found: a0000001-0000-4000-8000-000000000001" where "Project not found: sim2real-probe-asr-scope-c753d176" was recorded; those concrete ids are per-run request values, not part of the requirement.
Why: a client cannot tell which resource is missing. Reconcile and retry logic branches on the error text/resource kind: told the ENVIRONMENT is gone, a client tears down or re-creates the whole environment (and every other project under it) when in reality only the one project it asked for is absent. It also masks the real state — the environment exists and is still serving other calls.
Fix: GetProject's handler, in the lookup/error-mapping path — the project lookup must raise a project-scoped ResourceNotFoundException naming the requested `project`, and the environment-scoped not-found must be raised only when the environment itself cannot be resolved. In this fixture the environment lookup fails first because DeleteEnvironment wrongly removed the environment, but the message template is GetProject's own and is wrong independently of that: a GetProject for an absent project under a live environment must still name the project.
Traces: assurance-project-scope-lifecycle-in-own-environment#task#15.

Not covered by any open issue: 20261222T223343Z-assurance-deletecontrolgroup-deleteframework-and-deleteenvironment-skip-conflictexception-preconditions-and.md covers the DeleteEnvironment precondition and its DeleteProject/ListProjects/teardown cascades (and the replay names it as owner of those clusters), but it does not cover this GetProject cluster — the replay reports no owner for it. 20261222T223343Z-assurance-control-group-resourcenotfound-and-framework-conflictexception-messages-use.md covers ResourceNotFoundException wording for control groups and ConflictException wording for frameworks, not GetProject.

## Evidence
Cause 1 — GetProject, fixture assurance-project-scope-lifecycle-in-own-environment, step task#15 (verdict mismatch, cluster of 1):
  expected HTTP 404 with $.message = "Project not found: sim2real-probe-asr-scope-c753d176" (fixed text "Project not found: " + the request's `project` value)
  actual   HTTP 404 with $.message = "Environment not found: a0000001-0000-4000-8000-000000000001" (fixed text "Environment not found: " + the request's `environmentArn` value)
  divergence_key: service=assurance|GetProject|status=404->404|keys=$.message
Status (404) and error type (ResourceNotFoundException) agree; only the message's fixed text and the interpolated resource differ — the error names the environment where AWS names the project.
Model evidence: GetProject declares ResourceNotFoundException (httpError 404) and takes both environmentArn and project as required inputs, so it distinguishes the two resources.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus() against the emulator built from that checkout.
2. Replay fixture assurance-project-scope-lifecycle-in-own-environment: it creates an environment, creates a project with resource filters in it, then deletes the project.
3. Observe step task#15 — GetProject for the deleted project name under that environment.
4. The emulator answers HTTP 404 with {"__type":"com.amazon.truenorthfrontendservice#ResourceNotFoundException","message":"Environment not found: <environmentArn>"} instead of the recorded {"__type":"com.amazon.truenorthfrontendservice#ResourceNotFoundException","message":"Project not found: <project>"}.
5. Independently: with an environment that exists, call GetProject with a project name that was never created — the error must name the project, not the environment.
