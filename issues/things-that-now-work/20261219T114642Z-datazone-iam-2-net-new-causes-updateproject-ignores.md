Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone__iam.iam-allowed-role-without-project-designation-update-rejected datazone__iam.list-data-sources-owner-without-iam-allow-rejected datazone__iam.explicit-iam-deny-overrides-project-owner-designation-rejected
Issue-Key: datazone__iam.iam-allowed-role-without-project-designation-update-rejected|_err#10|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded with {got!r}")
Issue-Key: datazone__iam.list-data-sources-owner-without-iam-allow-rejected|_err#22|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded with {got!r}")
Issue-Key: datazone__iam.explicit-iam-deny-overrides-project-owner-designation-rejected|_err#18|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded with {got!r}")
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 07c13c5943612b24c69b3be7b6932560e3f4fb1a

# datazone__iam: 2 net-new causes — UpdateProject ignores the project designation layer and ignores an explicit IAM Deny, answering 200 where AWS answers AccessDeniedException

> _Note: this issue was identified against the code base at commit `07c13c5943612b24c69b3be7b6932560e3f4fb1a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProject

## Description
UpdateProject performs no authorization at all: it mutates the project and answers HTTP 200 for every caller, whatever the caller's project designation and whatever the caller's IAM identity-based policy says. Two independent authorization layers are missing. Both are net-new: the three datazone__iam checks below previously died in their setup wait on GetProject.environmentDeploymentDetails (open issue 20261216T214714Z-datazone-iam-getproject-never-reports-environmentdeploymentdetails-so-every.md, whose replay keys are that timeout); they now get past setup and fail on the authorization assertion they were written for, so neither that issue nor any other open issue carries these keys. Related but distinct: 20261216T210048Z-datazone-iam-sts-datazone-createproject-is-not-authorized-a-session-whose.md reports the same class of gap on CreateProject only.

Cause 1 of 2: UpdateProject does not enforce the project membership/designation layer. Failing checks: datazone__iam.iam-allowed-role-without-project-designation-update-rejected, datazone__iam.list-data-sources-owner-without-iam-allow-rejected.
AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) models UpdateProject as PATCH /v2/domains/{domainIdentifier}/projects/{identifier} with success 200 and the error AccessDeniedException (client, httpError 403). Project-scoped mutations in DataZone are authorized by the caller's designation in the project in addition to IAM: a principal that holds an identity-based allow for datazone:UpdateProject but holds NO designation in the target project is still refused. Recorded behavior: the refusal is AccessDeniedException, HTTP 403, with the message "User is not permitted to perform operation: UpdateProject" — that whole string is fixed text apart from the operation name, which is the operation the caller invoked (UpdateProject here); it names no principal, resource or project. The refused call must leave the project exactly as it was (description unchanged).
Emulator: the call is admitted. The role whose domain user profile exists but which is not a member of the project receives HTTP 200 and a full UpdateProjectOutput, and the project's description is set to the submitted value. The checks' _err() helper reports 'AssertionError: expected a refusal, the call succeeded with {... "HTTPStatusCode": 200 ... "description": "member edit" ...}' / '... "description": "outsider edit" ...'. Granting the same role PROJECT_OWNER afterwards changes nothing, because nothing was being checked.
Why: a client relying on DataZone's project membership model sees no isolation — any principal that can reach the domain can rewrite any project in it, and code that handles AccessDeniedException as the signal that a caller needs a designation never sees it. Audits of "who can edit this project" built on the emulator are wrong in the unsafe direction.
Fix: the UpdateProject handler's authorization step (and the shared project-authorization predicate it should call) in services/service-com-amazonaws-datazone-datazone, resolving the caller's user profile to its membership row in the project state before applying the mutation, and returning the modeled AccessDeniedException with the message above instead of mutating.

Cause 2 of 2: an explicit Deny in the caller's identity-based policy is not evaluated for UpdateProject. Failing check: datazone__iam.explicit-iam-deny-overrides-project-owner-designation-rejected.
AWS: same operation and same modeled AccessDeniedException (403). IAM policy evaluation is explicit-deny-wins: a principal that is a PROJECT_OWNER of the project and whose policy allows datazone:GetProject but contains an explicit Deny for datazone:UpdateProject is refused UpdateProject regardless of its designation. Recorded behavior: AccessDeniedException with the message "User: <caller-arn> is not authorized to perform: datazone:UpdateProject on resource: <domain-arn> with an explicit deny in an identity-based policy". Fixed text: "User: ", " is not authorized to perform: ", " on resource: ", " with an explicit deny in an identity-based policy". Variable parts taken from the request/credentials and state: <caller-arn> is the caller's assumed-role ARN arn:<partition>:sts::<account>:assumed-role/<role-name>/<session-name>, the action is the IAM action name of the invoked operation (datazone:UpdateProject), and <domain-arn> is arn:<partition>:datazone:<region>:<account>:domain/<domainIdentifier> from the request path. The refused call must leave the project unchanged, and the identically-policied role WITHOUT the Deny must still succeed.
Emulator: the Deny is ignored. The denied owner's UpdateProject answers HTTP 200 with the mutated project ('AssertionError: expected a refusal, the call succeeded with {... "HTTPStatusCode": 200 ... "description": "owner edit two" ...}'), so the emulator cannot distinguish a policy that allows an action from one that explicitly denies it. The sibling GetProject in the same policy is admitted, which is correct and shows the policy is in force for reads.
Why: explicit Deny is the primary guardrail clients use to carve capabilities out of a role; an emulator that ignores it reports a policy as safe when the real account refuses, or lets tests certify a role that AWS blocks. Combined with Cause 1, no UpdateProject call is ever refused for any reason.
Fix: the request-authorization path the UpdateProject handler runs before its designation check — the emulator's IAM policy evaluation for datazone actions must consult Deny statements of the caller's role policy (explicit deny beats any allow and beats the project designation), and the AccessDeniedException serializer must emit the explicit-deny message form distinct from the no-allow form ("because no identity-based policy allows the <action> action").

Not asserted here: datazone__iam.list-data-sources-owner-without-iam-allow-rejected also expects ListDataSources to be refused for a project owner holding no IAM allow (AccessDeniedException, "... because no identity-based policy allows the datazone:ListDataSources action"); the check aborted at the UpdateProject assertion of Cause 1 and never reached it, so that behavior is unverified rather than diverging.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: datazone__iam 0/4 (0%).

Cause 1:
- [mismatch] datazone__iam.iam-allowed-role-without-project-designation-update-rejected
  check_datazone__iam_iam_allowed_role_without_project_designation_update_rejected.py:37 -> _err(lambda: caller.update_project(domainIdentifier=domain_id, identifier=project_id, description="member edit"))
  line 90: AssertionError: expected a refusal, the call succeeded with {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'domainId': 'dzd_0mxuco2ly00001', 'id': '0mxuco2mp00007', 'name': 'sim2real-xsvc-proj-68d854f4ecfb', 'description': 'member edit', 'projectStatus': 'ACTIVE', ...}
  Expected: ('AccessDeniedException', 'User is not permitted to perform operation: UpdateProject') and get_project(...).get('description') is None afterwards.
- [mismatch] datazone__iam.list-data-sources-owner-without-iam-allow-rejected
  check_datazone__iam_list_data_sources_owner_without_iam_allow_rejected.py:64 -> _err(lambda: outsider.update_project(..., description="outsider edit"))
  line 118: AssertionError: expected a refusal, the call succeeded with {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'id': '0mxucl5n000007', 'description': 'outsider edit', ...}
  The check first asserts via list_project_memberships that this role is NOT a project member, and that its sibling GetProject (same inline policy) is admitted.
  Expected: ('AccessDeniedException', 'User is not permitted to perform operation: UpdateProject').

Cause 2:
- [mismatch] datazone__iam.explicit-iam-deny-overrides-project-owner-designation-rejected
  check_datazone__iam_explicit_iam_deny_overrides_project_owner_designation_rejected.py:64 -> _err(lambda: denied.update_project(..., description="owner edit two"))
  line 117: AssertionError: expected a refusal, the call succeeded with {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'domainId': 'dzd_0mxucm73a00001', 'id': '0mxucm74000007', 'description': 'owner edit two', ...}
  The check first asserts both roles are PROJECT_OWNER via list_project_memberships, that the twin (Deny-free) owner's UpdateProject succeeds, and that the denied owner's GetProject succeeds.
  Expected: ('AccessDeniedException', 'User: arn:<partition>:sts::<account>:assumed-role/<denied-role-name>/project-owner is not authorized to perform: datazone:UpdateProject on resource: arn:<partition>:datazone:<region>:<account>:domain/<domainId> with an explicit deny in an identity-based policy'), and the project's description still 'owner edit one'.

Smithy cited: UpdateProject — PATCH /v2/domains/{domainIdentifier}/projects/{identifier}, success 200, errors include AccessDeniedException (client, httpError 403), UnauthorizedException (401); ListDataSources — GET /v2/domains/{domainIdentifier}/data-sources, errors include AccessDeniedException (403).

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from that checkout.
2. Replay the simparity-behavioral-aws-v1 behavioral suite (run_behavioral_suite) and look at the datazone__iam section.

Cause 1 (no project designation):
3. CreateDomain domainVersion=V2, wait AVAILABLE; CreateProjectProfile (ENABLED); CreateProject with that projectProfileId; wait for environmentDeploymentDetails.overallDeploymentStatus == SUCCESSFUL.
4. Create an IAM role with an inline policy allowing only datazone:GetProject and datazone:UpdateProject, and CreateUserProfile for its ARN with userType=IAM_ROLE (do NOT create a project membership).
5. Assume that role and call GetProject — admitted (shows the IAM allow is in force).
6. With the same session call PATCH /v2/domains/{domainId}/projects/{projectId} (UpdateProject) with description="member edit". Observed: HTTP 200 and the description is changed. Expected: HTTP 403 AccessDeniedException, message "User is not permitted to perform operation: UpdateProject", project unchanged.
7. Then CreateProjectMembership for that profile with designation=PROJECT_OWNER and repeat the identical update — it must now succeed.

Cause 2 (explicit IAM Deny):
8. In the same domain/project, create two IAM roles with identical inline policies allowing datazone:GetProject and datazone:UpdateProject, except that the second also carries an explicit Deny for datazone:UpdateProject. CreateUserProfile for both ARNs and CreateProjectMembership both with designation=PROJECT_OWNER (verify via ListProjectMemberships).
9. Assume the Deny-free role and UpdateProject with description="owner edit one" — succeeds.
10. Assume the Deny-carrying role, call GetProject — admitted; then call UpdateProject with description="owner edit two". Observed: HTTP 200 and the description becomes "owner edit two". Expected: HTTP 403 AccessDeniedException with the message "User: arn:<partition>:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: datazone:UpdateProject on resource: arn:<partition>:datazone:<region>:<account>:domain/<domainId> with an explicit deny in an identity-based policy", and the description still "owner edit one".
11. Re-replay the three checks in trace_ids to confirm the fix.
