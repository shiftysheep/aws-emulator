Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone__iam__sts.project-create-denied-by-role-policy-then-creator-listed-as-owner-rejected
Issue-Key: datazone|GetUserProfile|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.datazone#DataZone com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 81c4496c5b7615eddd6635c0ba46e239e1b8f9c2

# datazone: an IAM principal that creates a project has no implicit user profile, so GetUserProfile on its role ARN answers 404 ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `81c4496c5b7615eddd6635c0ba46e239e1b8f9c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetUserProfile

## Description
Cause 1 of 1: DataZone never materialises the implicit IAM user profile for a principal that has acted inside a domain, so GetUserProfile for that principal's role ARN is refused as not found and the project-ownership chain cannot be resolved.

AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) models GetUserProfile as GET /v2/domains/{domainIdentifier}/user-profiles/{userIdentifier}, http code 200, with userIdentifier accepting an IAM ARN (pattern alternative `^arn:aws:iam::\d{12}:.+$`) and an output of {domainId, id (UserProfileId, a UUID-shaped `^([0-9a-f]{10}-|)[A-Fa-f0-9]{8}-...`), type (UserProfileType), status (UserProfileStatus), details (UserProfileDetails)}. CreateProject is modelled with a required `createdBy` in its output, i.e. the service attributes the project to the calling principal. Recorded behaviour: after an assumed-role session whose identity-based policy allows datazone:CreateProject successfully creates a project in the domain, AWS resolves that principal to a user profile — GetUserProfile(domainIdentifier=<domain>, userIdentifier=<role ARN>) answers 200 with type "IAM", details.iam.arn equal to the role ARN, and the same profile id appears as the single PROJECT_OWNER member returned by ListProjectMemberships for the new project. The IAM user profile is implicit: it is created by the service when the principal first acts in the domain, not by an explicit CreateUserProfile call.

Emulator: the same GetUserProfile call, issued right after the role's CreateProject returned a project id that ListProjects then lists, is refused with HTTP 404 ResourceNotFoundException and the message "User profile not found" (fixed text is the whole message as the emulator authors it; no request/state values appear in it). No profile is stored for the role ARN at all, so the subsequent ListProjectMemberships ownership assertion is never reachable. Everything earlier in the check passes: the execution role, domain (id matching `dzd[-_]...`), caller role, assumed-role session ARN, the AccessDeniedException refusal of the unauthorised CreateProject, and the allowed CreateProject plus its ListProjects echo.

Why: a client that follows AWS's documented authorization/ownership model — create a project as a role, then resolve that role to its DataZone user profile and check it is the project's PROJECT_OWNER — gets a hard 404 instead of the profile. Any tooling that maps IAM principals to DataZone profiles (membership grants, owner lookups, designation checks, CreateProjectMembership with a USER member) breaks on the emulator, and the 404 is indistinguishable from a genuinely absent profile, so clients cannot retry or fall back.

Fix: belongs in the datazone domain/user-profile state and the GetUserProfile handler — the principal-acting path (CreateProject and the other domain mutations that record `createdBy`) must register an implicit IAM user profile keyed by the caller's ARN in that domain, with a UUID-shaped id, type IAM, an ACTIVATED status and details.iam.arn set to the principal ARN; GetUserProfile must resolve a userIdentifier given as an IAM ARN against that registry, and the project-membership state must record that profile id as the created project's PROJECT_OWNER.

Traces: datazone__iam__sts.project-create-denied-by-role-policy-then-creator-listed-as-owner-rejected (errored at the GetUserProfile call).

Note: no open datazone issue covers this — the nearest ones (20261219T114642Z-datazone-iam-2-net-new-causes-updateproject-ignores.md, 20261220T102850Z-datazone-project-domain-and-validation-responses-carry-wrong.md) concern UpdateProject authorization and project/domain response field values, not the existence of implicit IAM user profiles.

## Evidence
Expected (AWS): GET /v2/domains/<domainId>/user-profiles/<url-encoded role ARN> -> 200 with {"domainId": <domainId>, "id": <UUID-shaped profile id>, "type": "IAM", "status": "ACTIVATED", "details": {"iam": {"arn": "<role ARN>"}}}; and ListProjectMemberships for the just-created project returns exactly one member with designation PROJECT_OWNER whose memberDetails.user.userId equals that profile id.

Actual (emulator): botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the GetUserProfile operation: User profile not found — HTTP 404, error code ResourceNotFoundException, message "User profile not found". The role ARN used is the one whose session had just created the project successfully (CreateProject returned an id matching ^[a-zA-Z0-9_-]{1,36}$ and ListProjects(name=...) listed exactly that id), so the principal demonstrably acted in the domain.

Value conventions: domain id, project id, role name/ARN, profile id and timestamps are per-run values and are not part of the requirement; the requirement is that the profile exists, is type IAM, points at the acting principal's ARN, and owns the project it created.

## Steps to Reproduce
1. iam:CreateRole a DataZone execution role trusted by datazone.amazonaws.com, then datazone:CreateDomain with that domainExecutionRole and wait for status AVAILABLE.
2. iam:CreateRole a caller role assumable by the account root and put an inline policy allowing datazone:GetDomain, datazone:ListProjects, datazone:ListProjectMemberships, datazone:CreateProject, datazone:DeleteProject.
3. sts:AssumeRole that caller role and build a datazone client from the session credentials.
4. As that session, call CreateProject(domainIdentifier=<domain>, name=<name>) and confirm ListProjects(domainIdentifier=<domain>, name=<name>) returns the new project id.
5. Call GetUserProfile(domainIdentifier=<domain>, userIdentifier=<caller role ARN>).
   Expected: 200 with type IAM and details.iam.arn == the role ARN. Actual: 404 ResourceNotFoundException "User profile not found".
6. (Blocked by step 5) ListProjectMemberships(domainIdentifier=<domain>, projectIdentifier=<project id>) should return that profile id as the single PROJECT_OWNER.
