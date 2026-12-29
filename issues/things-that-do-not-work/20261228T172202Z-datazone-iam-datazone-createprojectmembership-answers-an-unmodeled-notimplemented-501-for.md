Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone__iam.custom-designation-outside-permission-set-rejected
Issue-Key: datazone|CreateProjectMembership|NotImplemented
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.datazone#DataZone com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 52c15b92ccaa9636a45a8b31f29775b430d8a46c

# datazone CreateProjectMembership answers an unmodeled NotImplemented (501) for designation USER_CREATED_DESIGNATION instead of storing the membership

> _Note: this issue was identified against the code base at commit `52c15b92ccaa9636a45a8b31f29775b430d8a46c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProjectMembership

## Description
1 net-new cause.

Cause 1 of 1: a project membership that assigns a user-created (custom) designation is refused with the scaffold's unmodeled `NotImplemented` error instead of being created, so a custom designation can be created but never assigned to anybody.

AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) models `CreateProjectMembership` as POST /v2/domains/{domainIdentifier}/projects/{projectIdentifier}/createMembership with success status 201 and an EMPTY output shape (`CreateProjectMembershipOutput` declares no members). Its required input member `designation` targets the enum `UserDesignation`, whose declared values are PROJECT_OWNER | PROJECT_CONTRIBUTOR | PROJECT_CATALOG_VIEWER | PROJECT_CATALOG_CONSUMER | PROJECT_CATALOG_STEWARD | **USER_CREATED_DESIGNATION**; the optional member `userCreatedDesignationId` (DesignationId, pattern ^[a-zA-Z0-9_-]{1,36}$) is documented "The ID of the user-created designation to assign to the project member. Required when designation is USER_CREATED_DESIGNATION; must not be provided otherwise." So USER_CREATED_DESIGNATION together with a `userCreatedDesignationId` naming a designation the domain holds is the one request shape the model declares for assigning a custom designation, and the modeled error set is exactly AccessDeniedException (403), UnauthorizedException (401), ResourceNotFoundException (404), ValidationException (400), ThrottlingException (429) and InternalServerException (500) — there is no `NotImplemented` error and no 501 anywhere in the closure. Recorded behavior for the rest: the behavioral check creates a designation with CreateDesignation (which the emulator serves — the check gets an id back with designationType USER_CREATED), creates an IAM_ROLE user profile, and then assigns that designation to the profile in a project; AWS answers 201 and the designated role's subsequent `UpdateProject` is then admitted by the actions the designation's Cedar policy permits.

Emulator: the same call is refused with HTTP code `NotImplemented` (the scaffold's 501 channel, `crate::scaffolded::Scaffolded::not_implemented`) and the message "operation CreateProjectMembership with designation USER_CREATED_DESIGNATION, which names a designation resource (CreateDesignation) is scaffolded but not implemented in this emulator". The refusal is deliberate and unconditional: `crate::state::membership_from_request` (services/service-com-amazonaws-datazone-datazone/src/state.rs, the `(true, Some(_))` arm of the designation/userCreatedDesignationId match) returns `MembershipRefusal::Unserved("designation USER_CREATED_DESIGNATION, which names a designation resource (CreateDesignation)")` for EVERY well-formed custom-designation membership, and services/service-com-amazonaws-datazone-datazone/src/ops/create_project_membership.rs maps `MembershipRefusal::Unserved` onto `Scaffolded::not_implemented`. The operation itself is implemented (the five managed designations are stored), so this is one branch of a served operation, not an unimplemented operation stub. Note the handler shares `membership_from_request` with `CreateProject`'s `membershipAssignments`, so a project create that assigns a custom designation is refused the same way.

Why: a client that uses DataZone's custom designations gets a 501 with an error code that is not in the operation's modeled error set — an SDK surfaces it as an unknown/unretryable failure rather than one of the six modeled exceptions it can branch on — and the membership is never stored, so `ListProjectMemberships` never reports it and `DeleteProjectMembership` has nothing to remove. Because nothing evaluates the designation, the whole point of a user-created designation is unreachable: a role granted project actions only through a custom designation (e.g. a Cedar policy permitting Project::Action group actions) is denied on every call that designation was meant to admit, so a caller that AWS lets run `UpdateProject` gets AccessDeniedException forever. CreateDesignation/UpdateDesignation/ListDesignations are therefore write-only features on this emulator.

Fix: the CreateProjectMembership handler and the shared membership validation it calls — `crate::state::membership_from_request` must accept designation USER_CREATED_DESIGNATION with a `userCreatedDesignationId` that names a designation the domain holds (answering the modeled ResourceNotFoundException when it does not, and keeping the existing ValidationException for the id-missing and id-not-allowed combinations) and store the membership against that designation id; the project-membership state must carry the custom designation id so ListProjectMemberships reports it and DeleteProjectMembership removes it; and the store's project-authorization view must evaluate the actions the named designation's policy permits rather than only the five managed designations. No path of a served operation may answer the scaffold's `NotImplemented`, which is not in this operation's modeled error set. `CreateProject`'s `membershipAssignments` path shares the same validator and must be fixed with it.

Related but NOT covering this: 20261225T185415Z-datazone-over-strict-validation-refuses-two-requests-aws.md owns CreateDesignation's over-strict policy validation (a 201 flipped to 400), and 20261227T125547Z-datazone-associateenvironmentrole-stub.md is a different operation's stub; neither names CreateProjectMembership.

Traces: behavioral check datazone__iam.custom-designation-outside-permission-set-rejected (verdict: error).

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout (branch issues/finder-wi-04c271191e784a4a980cb0e330e54900-1798476467912): 1445/1614 passed, 131 mismatched, 38 errored. Service section `### datazone__iam`.

#### [error] datazone__iam.custom-designation-outside-permission-set-rejected
Error: File "context.py", line 123, in wrapper
  return func(*args, **kwargs)
File "client.py", line 1100, in _make_api_call
  raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the CreateProjectMembership operation: operation CreateProjectMembership with designation USER_CREATED_DESIGNATION, which names a designation resource (CreateDesignation) is scaffolded but not implemented in this emulator

Expected (AWS): HTTP 201 with an empty body for
  POST /v2/domains/{domainIdentifier}/projects/{projectIdentifier}/createMembership
  {"member": {"userIdentifier": "<user profile id>"}, "designation": "USER_CREATED_DESIGNATION", "userCreatedDesignationId": "<designation id from CreateDesignation>"}
and, afterwards, the designated principal admitted on the project actions that designation's policy permits (the check then calls UpdateProject as an assumed role and reads the new description back with GetProject).

Actual (emulator): error code `NotImplemented` (scaffold 501), message "operation CreateProjectMembership with designation USER_CREATED_DESIGNATION, which names a designation resource (CreateDesignation) is scaffolded but not implemented in this emulator". Message breakdown: everything is fixed text authored by the emulator except the interpolated operation name ("CreateProjectMembership") and the designation token — none of it is AWS wording, and `NotImplemented` is not one of this operation's modeled errors (AccessDeniedException 403, UnauthorizedException 401, ResourceNotFoundException 404, ValidationException 400, ThrottlingException 429, InternalServerException 500).

Source of the refusal in this checkout:
- services/service-com-amazonaws-datazone-datazone/src/state.rs — `membership_from_request`, the `(true, Some(_))` arm: `return Err(MembershipRefusal::Unserved(format!("designation {DESIGNATION_USER_CREATED}, which names a designation resource (CreateDesignation)")))`, with the comment stating that what holding a designation grants "is not something this emulator serves yet".
- services/service-com-amazonaws-datazone-datazone/src/ops/create_project_membership.rs:224-226 — `MembershipRefusal::Unserved(what) => crate::scaffolded::Scaffolded::not_implemented(&format!("CreateProjectMembership with {what}"))`.
- services/service-com-amazonaws-datazone-datazone/src/ops/create_project_membership.rs:59-70 — the handler's own doc comment repeats the modeled contract, including that `userCreatedDesignationId` is "Required when designation is USER_CREATED_DESIGNATION".

Everything earlier in the check is served correctly: CreateDomain (V2, AVAILABLE), CreateProjectProfile/CreateProject (deployment SUCCESSFUL), CreateDesignation (returns an id with designationType USER_CREATED), the refusal of the out-of-group designation policy, ListDesignations/GetDesignation, and CreateUserProfile for the IAM role. The run stops at the membership assignment.

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from that checkout.
2. Replay the behavioral suite (run_behavioral_suite) and look under `### datazone__iam` for check `custom-designation-outside-permission-set-rejected`.
3. Manually, against the emulator:
   a. CreateDomain with domainVersion V2, a domainExecutionRole and a serviceRole, singleSignOn type DISABLED; poll GetDomain until status AVAILABLE.
   b. CreateProjectProfile (status ENABLED) and CreateProject on it; poll GetProject until environmentDeploymentDetails.overallDeploymentStatus is SUCCESSFUL.
   c. CreateDesignation in that domain with deletionProtection false and a Cedar policy permitting permission groups, e.g. 'permit(principal, action in [Project::Action::"AllActions"], resource);\npermit(principal, action in [DataAgent::Action::"AllActions"], resource);'. Note the returned id (designationType USER_CREATED).
   d. CreateUserProfile for an IAM role ARN with userType IAM_ROLE; note the returned profile id.
   e. POST /v2/domains/{domainId}/projects/{projectId}/createMembership with member {"userIdentifier": "<profile id>"}, designation "USER_CREATED_DESIGNATION" and userCreatedDesignationId "<designation id from (c)>".
4. Observed: error code `NotImplemented` with message "operation CreateProjectMembership with designation USER_CREATED_DESIGNATION, which names a designation resource (CreateDesignation) is scaffolded but not implemented in this emulator".
   Expected: HTTP 201 with an empty body; ListProjectMemberships then reports that member under the custom designation, DeleteProjectMembership removes it, and a session of the designated role is admitted on the project actions the designation's policy permits (e.g. UpdateProject, readable back via GetProject).
5. Also check the shared path: CreateProject with a membershipAssignments entry carrying designation USER_CREATED_DESIGNATION and a userCreatedDesignationId — it goes through the same `membership_from_request` validator and must stop answering NotImplemented too.
6. Re-replay to confirm the fix: datazone__iam.custom-designation-outside-permission-set-rejected.
