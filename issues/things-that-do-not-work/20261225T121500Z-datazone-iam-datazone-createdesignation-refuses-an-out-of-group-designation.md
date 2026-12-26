Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone__iam.custom-designation-outside-permission-set-rejected
Issue-Key: datazone__iam.custom-designation-outside-permission-set-rejected|run#13|AssertionError|assert got == ("ValidationException",
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: fedabbe55bfbf7c84357f6fdbf7a5dc590a4fa53

# datazone CreateDesignation refuses an out-of-group designation policy with a self-authored ValidationException message instead of AWS's "Invalid designation policy: ..." wording

> _Note: this issue was identified against the code base at commit `fedabbe55bfbf7c84357f6fdbf7a5dc590a4fa53`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDesignation

## Description
Cause 1 of 1: CreateDesignation rejects a Cedar designation policy that permits an action outside the predefined permission groups with the right error type but the wrong message text; the message is authored by the emulator instead of reproducing AWS's designation-policy validation message.

AWS: Smithy: CreateDesignation (POST /v2/domains/{domainIdentifier}/designations, success 201) models ValidationException (httpError 400) — "The input fails to satisfy the constraints specified by the Amazon Web Services service". The model constrains `policy` (CedarDesignationPolicy) only by @length 1..10000 and documents it as "The Cedar permit policy that defines what actions holders of this designation are allowed to perform"; it says nothing further about which actions are admissible, so the message text is recorded behavior only. The recording shows AWS refusing a policy whose `permit` names a single operation action (e.g. `Project::Action::"DeleteEnvironmentProfile"`) rather than a permission group's group-wide `AllActions` action, with Code=ValidationException and the message `Invalid designation policy: Designation policy validation error: the specified action is not a valid action group`. That message is entirely FIXED text for this error class: it interpolates nothing from the request — no policy text, no action id, no designation name — so the same sentence is expected for any action outside the permission groups.

Emulator: the same request is refused with Code=ValidationException (correct) but message `policy must permit only permission groups, but it permits Project::Action::"DeleteEnvironmentProfile"` — a self-authored sentence that additionally interpolates the offending action uid, which AWS's message does not contain. The neighbouring branches of the same helper are self-authored the same way (`policy must permit only permission groups, but it permits every action`, `policy must permit, but it forbids`, `policy must be a Cedar policy text: ...`, `policy must permit something, but it is empty`), so every designation-policy refusal of CreateDesignation and UpdateDesignation carries emulator wording rather than AWS's.

Why: a client that matches, logs or surfaces the refusal reason — a console/CLI showing the service's validation sentence, or a test asserting on it — sees a message AWS never emits. Error code and HTTP status are right, so the failure is silent until the text is read; anything keyed on AWS's `Invalid designation policy: ...` prefix (the only stable marker that the policy document, rather than another input member, was rejected) never matches.

Fix: the designation-policy validation layer shared by the CreateDesignation and UpdateDesignation handlers — the refusal-message producer, which should emit AWS's fixed designation-policy validation sentence for an action outside the permission groups rather than describing the emulator's own check. Note this is NOT a reopen of the fixed issue 20261219T114642Z-datazone-createdesignation-stub.md: CreateDesignation is implemented and correctly refuses this policy (AWS refuses it too) — only the message text diverges. It is the same family as the open issue 20261222T011017Z-datazone-associategovernedterms-refuses-with-a-self-authored-validationexception.md (self-authored refusal text), but a different operation and a different message, so that issue does not cover it.

Traces: datazone__iam.custom-designation-outside-permission-set-rejected (check asserts the (code, message) pair of the second CreateDesignation; the first CreateDesignation with the group-only policy succeeds, so the divergence is isolated to the refusal wording). Message produced by `designation_policy_refusal` in services/service-com-amazonaws-datazone-datazone/src/state/designations.rs:162-202 (the out-of-group branch is lines 193-199); raised by services/service-com-amazonaws-datazone-datazone/src/ops/create_designation.rs:198-205.

## Evidence
Check datazone__iam.custom-designation-outside-permission-set-rejected, mismatch.

Request: CreateDesignation(domainIdentifier=<V2 domain>, name=<unique>, deletionProtection=false, policy=
  permit(principal, action in [Project::Action::"AllActions"], resource);
  permit(principal, action in [DataAgent::Action::"AllActions"], resource);
  permit(principal, action in [Project::Action::"DeleteEnvironmentProfile"], resource);
)

Expected (AWS, recorded): HTTP 400, Code=ValidationException, Message="Invalid designation policy: Designation policy validation error: the specified action is not a valid action group"  — all fixed text, no request-derived values.

Actual (emulator): Code=ValidationException, Message='policy must permit only permission groups, but it permits Project::Action::"DeleteEnvironmentProfile"' — self-authored text, with the action uid taken from the request interpolated into it.

Assertion: AssertionError: the designation with an action outside the permission groups answered ('ValidationException', 'policy must permit only permission groups, but it permits Project::Action::"DeleteEnvironmentProfile"')

## Steps to Reproduce
1. Create a V2 DataZone domain (singleSignOn DISABLED) with its execution and service roles, wait for status AVAILABLE.
2. CreateDesignation with a policy permitting only permission-group actions, e.g. 'permit(principal, action in [Project::Action::"AllActions"], resource);\npermit(principal, action in [DataAgent::Action::"AllActions"], resource);' — this succeeds (designationType USER_CREATED).
3. CreateDesignation again with that same policy plus one further statement naming a single operation action: 'permit(principal, action in [Project::Action::"DeleteEnvironmentProfile"], resource);'.
4. Observe the refusal: the code is ValidationException as AWS answers, but the message is the emulator's own sentence instead of AWS's 'Invalid designation policy: Designation policy validation error: the specified action is not a valid action group'.
