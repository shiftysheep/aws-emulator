Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: grafana.create-workspace-client-token-reuse-with-changed-name-rejected grafana.create-workspace-request-tag-condition-denies-untagged-request-rejected grafana.disassociate-license-unassigned-workspace-rejected grafana.empty-network-allow-lists-refuse-workspace-http-api grafana.network-access-control-prefix-list-gates-workspace-endpoint-rejected grafana.list-versions-answers-whole-list-whatever-max-results grafana.list-versions-for-workspace-needs-describe-workspace-rejected grafana.tag-resource-unassigned-workspace-arn-rejected grafana.tag-resource-unknown-workspace-arn-stores-no-tags-rejected grafana.update-workspace-customer-managed-without-role-rejected grafana.update-workspace-organization-role-name-kept-on-service-managed-workspace
Issue-Shape-Id: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Key: grafana.create-workspace-client-token-reuse-with-changed-name-rejected|_refusal#18|AssertionError|raise AssertionError(
Issue-Key: grafana.create-workspace-request-tag-condition-denies-untagged-request-rejected|run#20|AssertionError|assert untagged == expected, f"the untagged request answered {untagged!r}, expected {expected!r}"
Issue-Key: grafana.disassociate-license-unassigned-workspace-rejected|run#6|AssertionError|assert message == want, f"enum refusal message was {message!r}, expected {want!r}"
Issue-Key: grafana.empty-network-allow-lists-refuse-workspace-http-api|run#9|AssertionError|assert host.split(".")[:3] == [workspace_id, "grafana-workspace", ctx.region], (
Issue-Key: grafana.network-access-control-prefix-list-gates-workspace-endpoint-rejected|run#14|AssertionError|assert re.fullmatch(under, host), (
Issue-Key: grafana.list-versions-answers-whole-list-whatever-max-results|_one_page#7|AssertionError|assert token is None, f"ListVersions {query!r} returned a nextToken of {len(token)} characters"
Issue-Key: grafana.list-versions-for-workspace-needs-describe-workspace-rejected|run#13|AssertionError|assert denied == expected_denied, (
Issue-Key: grafana.tag-resource-unassigned-workspace-arn-rejected|run#8|AssertionError|assert code == "NotFoundException", f"TagResource gave {code!r}: {message!r}"
Issue-Key: grafana.tag-resource-unknown-workspace-arn-stores-no-tags-rejected|run#6|AssertionError|assert before == missing, f"listing tags of an unknown workspace ARN answered {before!r}, expected {missing!r}"
Issue-Key: grafana.update-workspace-customer-managed-without-role-rejected|_refused#9|AssertionError|raise AssertionError(f"expected a refusal, the call returned {out!r}")
Issue-Key: grafana|UpdateWorkspace|ValidationException
Issue-Finder-Service: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Trace-Services: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Commit: fc6038e2c4846de9d58d6b5e6f77bcb1d9c30365

# grafana: nine control-plane fidelity defects — clientToken conflict, aws:RequestTag authorization, ListVersions paging and authorization, tag not-found class, licenseType message, workspace endpoint host, and two UpdateWorkspace permissionType rules

> _Note: this issue was identified against the code base at commit `fc6038e2c4846de9d58d6b5e6f77bcb1d9c30365`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkspace

## Description
Nine distinct root causes found by replaying the behavioral suite against the grafana emulator. They are independent and each needs its own fix; close all nine before submitting.

--- Cause 1 of 9: CreateWorkspace accepts a clientToken replay whose parameters differ, instead of refusing it with ConflictException. Failing check: grafana.create-workspace-client-token-reuse-with-changed-name-rejected.
AWS: Smithy — CreateWorkspace is @idempotent, clientToken is @idempotencyToken with pattern ^[!-~]{1,64}$, and ConflictException (httpError 409) is a modeled error of the operation. Recorded behavior: while the first workspace is still CREATING, a second CreateWorkspace that reuses the same clientToken but names a different workspaceName is refused with HTTP 409, error code ConflictException and message 'Duplicate request for workspace' (that message is fixed text, with no variable part), and no second workspace is created; an identical replay of the request still returns the FIRST workspace's description.
Emulator: the differing-parameter replay is accepted — HTTP 202 with a workspace whose status is 'CREATING' and whose name is the new (renamed) one. No ConflictException is ever raised; the clientToken is apparently only used to short-circuit a byte-identical replay, or not compared at all against the stored request.
Why: idempotent retry is the whole contract of clientToken. A client that retries a create after a timeout, with any parameter changed by its own re-rendering, silently gets a SECOND workspace instead of a 409 telling it the token is already bound to a different request — duplicate billable resources and a name the caller never expects to exist.
Fix: CreateWorkspace's handler/idempotency path must persist the request fingerprint alongside the clientToken and, on reuse with a different fingerprint, return 409 ConflictException 'Duplicate request for workspace' without mutating state.
Traces: grafana.create-workspace-client-token-reuse-with-changed-name-rejected.

--- Cause 2 of 9: the aws:RequestTag condition key is not populated from CreateWorkspace's tags, so a condition-scoped allow matches a request that carries no tags. Failing check: grafana.create-workspace-request-tag-condition-denies-untagged-request-rejected.
AWS: recorded behavior only (the Smithy model says nothing about IAM condition keys). With a role whose only allow is grafana:CreateWorkspace + grafana:TagResource on Resource '*' under Condition StringEquals aws:RequestTag/team = <team>, AWS refuses a CreateWorkspace that carries NO tags with HTTP 403, code AccessDeniedException and the standard denial sentence: fixed text 'User: ' / ' is not authorized to perform: ' / ' on resource: ' / ' because no identity-based policy allows the ' / ' action', with the variable parts taken from the request — the caller's assumed-role session ARN, the action grafana:CreateWorkspace, and the workspaces-collection resource ARN arn:aws:grafana:<region>:<account>:/workspaces. A request that DOES carry the matching tag passes IAM and is then refused by the service's own body validation; one carrying a wrong tag value is refused on grafana:TagResource the same way.
Emulator: the untagged request answered ('BadRequestException', 'Invalid request body') — i.e. the condition-scoped allow matched despite the absent request tag, the call passed authorization, and only the clientToken body validation stopped it. The authorization decision never saw aws:RequestTag.
Why: a tag-on-create guardrail is a standard way accounts force attribution/ownership tags. A principal that AWS refuses can create untagged (or wrongly tagged) workspaces here, and any test of such a guardrail passes against the emulator while failing in production. Clients also get BadRequestException where AWS gives AccessDeniedException, so retry/alarm logic keyed on 403 does not fire.
Fix: the request-context builder feeding the authorization engine must populate aws:RequestTag/<key> (and aws:TagKeys) from CreateWorkspace's tags member before evaluating identity-based policy in CreateWorkspace's handler, and must authorize grafana:TagResource for a create that carries tags.
Traces: grafana.create-workspace-request-tag-condition-denies-untagged-request-rejected.

--- Cause 3 of 9: DisassociateLicense returns the generic Smithy enum-validation sentence for a bad licenseType instead of the service's own message. Failing check: grafana.disassociate-license-unassigned-workspace-rejected.
AWS: Smithy — DisassociateLicense.licenseType targets LicenseType (httpLabel, required) and ValidationException (httpError 400) is modeled. Recorded behavior: a licenseType outside the enum is refused with code ValidationException whose message is 'License type requested is invalid. Requested license type: <licenseType>' — fixed text 'License type requested is invalid. Requested license type: ' followed by the licenseType value taken verbatim from the request path.
Emulator: the message is the generic constraint sentence "1 validation error detected: Value '<value>' at 'licenseType' failed to satisfy constraint: Member must satisfy enum value set: [ENTERPRISE, ENTERPRISE_FREE_TRIAL]". The code (ValidationException) is right; the message is a different error class's wording.
Why: callers and operators match on this message to distinguish an unsupported license tier from a malformed request; the generic sentence also leaks a member-level framework template where AWS speaks about the license.
Fix: DisassociateLicense's handler/validation must emit the service-specific ValidationException message for an out-of-enum licenseType rather than falling through to the generic enum validator.
Traces: grafana.disassociate-license-unassigned-workspace-rejected.

--- Cause 4 of 9: the workspace `endpoint` is reported as a bare host:port instead of the workspace's DNS name. Failing checks: grafana.empty-network-allow-lists-refuse-workspace-http-api, grafana.network-access-control-prefix-list-gates-workspace-endpoint-rejected.
AWS: recorded behavior only for the exact suffix. CreateWorkspace/DescribeWorkspace report WorkspaceDescription.endpoint as the workspace's DNS host name, whose first three labels are the workspace id, the literal 'grafana-workspace' and the region: <workspace-id>.grafana-workspace.<region>.<dns-suffix>. The id and region are variable parts taken from the resource and the request's region; 'grafana-workspace' is fixed text.
Emulator: endpoint is a host:port literal with no labels at all (observed shape '<host>:<port>', 15 characters in one replay), so splitting it on '.' never yields [workspace-id, 'grafana-workspace', region]. The emulator is announcing its own listening address in a field AWS fills with a structured DNS name; the harness resolves the DNS-form host to the reachable endpoint itself, so serving the real form is not in conflict with being reachable. The literal host and port of any one run are environment values and are NOT the requirement — the label structure is.
Why: clients parse this field to derive the workspace id or region, pin certificates against the hostname, or build dashboards/links from it; a host:port breaks every one of those, and any data-plane check cannot even locate the workspace API.
Fix: the serializer/state that fills WorkspaceDescription.endpoint must compose the DNS form from the workspace id and the request's region (keeping whatever address mapping makes it reachable out of the field's value).
Traces: grafana.empty-network-allow-lists-refuse-workspace-http-api, grafana.network-access-control-prefix-list-gates-workspace-endpoint-rejected.

--- Cause 5 of 9: ListVersions paginates on maxResults and returns a nextToken. Failing check: grafana.list-versions-answers-whole-list-whatever-max-results.
AWS: Smithy — ListVersions is @paginated (inputToken/outputToken nextToken, pageSize maxResults, items grafanaVersions) and maxResults has @range min 1 max 100. Recorded behavior: the version catalogue is small and AWS answers the WHOLE grafanaVersions list in one page with NO nextToken whatever maxResults is given — including maxResults 1, and 0 and 101 which sit outside the modeled range.
Emulator: ListVersions with maxResults 1 returned a nextToken (4 characters) and a truncated page, i.e. it applies maxResults as a page size.
Why: a client that reads only the first page (the common pattern for a short, uncached catalogue) sees one version instead of all of them, and version-selection logic for CreateWorkspace.grafanaVersion silently narrows to a single value.
Fix: ListVersions' handler must answer the full catalogue and omit nextToken regardless of maxResults.
Traces: grafana.list-versions-answers-whole-list-whatever-max-results.

--- Cause 6 of 9: ListVersions naming a workspaceId does not authorize grafana:DescribeWorkspace. Failing check: grafana.list-versions-for-workspace-needs-describe-workspace-rejected.
AWS: recorded behavior only. ListVersions with a workspaceId additionally authorizes grafana:DescribeWorkspace on that workspace: a principal allowed only grafana:ListVersions is refused with HTTP 403 AccessDeniedException whose message is the standard denial sentence — fixed text 'User: ' / ' is not authorized to perform: ' / ' on resource: ' / ' because no identity-based policy allows the ' / ' action' — with the variable parts being the caller's assumed-role session ARN, the action grafana:DescribeWorkspace and the resource arn:aws:grafana:<region>:<account>:/workspaces/<workspace-id>. Only a principal ALSO allowed grafana:DescribeWorkspace passes IAM and reaches ResourceNotFoundException 'Workspace with id=<id> of account=<account> does not exist.' for an unknown workspace.
Emulator: the narrow principal is let through authorization entirely and answered ('ResourceNotFoundException', 'Workspace with id=<id> of account=<account> does not exist.') — the existence check runs where the DescribeWorkspace authorization should be, so the refusal is 404 instead of 403.
Why: the workspace-scoped form of ListVersions becomes an unauthorized existence oracle — a principal with no DescribeWorkspace grant can probe which workspace ids exist in the account, and callers relying on a 403 to detect a missing grant see a 404 instead.
Fix: ListVersions' handler must authorize grafana:DescribeWorkspace against the named workspace's canonical ARN before resolving the workspace, when workspaceId is present.
Traces: grafana.list-versions-for-workspace-needs-describe-workspace-rejected.

--- Cause 7 of 9: the tagging operations answer the wrong not-found error class for a workspace ARN that names no workspace. Failing checks: grafana.tag-resource-unassigned-workspace-arn-rejected, grafana.tag-resource-unknown-workspace-arn-stores-no-tags-rejected.
AWS: recorded behavior only — the Smithy model lists ResourceNotFoundException (404) on TagResource/UntagResource/ListTagsForResource, but the recording shows the tag APIs answer a DIFFERENT class for a well-formed workspace ARN whose id was never issued: error code NotFoundException with message 'Resource was not found' (entirely fixed text, no variable part — it names neither the id nor the account). The same code and message come back from TagResource, UntagResource and ListTagsForResource, before and after a refused tag. The neighbouring cases in the same recordings confirm this is about the resource and not the ARN's form: a value that is not an ARN gives BadRequestException 'Invalid input resource arn: bad syntax', and an ARN of a non-workspace resource type gives BadRequestException 'Invalid input resource arn'.
Emulator: all three tag operations answer ('ResourceNotFoundException', 'Workspace with id=<id> of account=<account> does not exist.') — the workspace-operation not-found class and its id/account-bearing message, reused for the tag surface.
Why: a client branching on error code gets a code AWS never sends on this surface, and a message that discloses the id and account where AWS deliberately says nothing. Retry/skip logic keyed on NotFoundException does not fire.
Fix: the not-found path of the tag handlers (TagResource / UntagResource / ListTagsForResource) must raise the tag surface's NotFoundException 'Resource was not found' rather than the workspace ResourceNotFoundException. (Distinct from the open issue 20261127T172942Z-grafana-tagresource-wrong-behavior, which is about WHICH workspace a tag ARN resolves to, not the error class returned when none does.)
Traces: grafana.tag-resource-unassigned-workspace-arn-rejected, grafana.tag-resource-unknown-workspace-arn-stores-no-tags-rejected.

--- Cause 8 of 9: UpdateWorkspace accepts a switch to CUSTOMER_MANAGED that names no workspaceRoleArn. Failing check: grafana.update-workspace-customer-managed-without-role-rejected.
AWS: Smithy — UpdateWorkspace takes permissionType and workspaceRoleArn as optional members and models ValidationException (httpError 400). Recorded behavior: an UpdateWorkspace that sets permissionType CUSTOMER_MANAGED without naming workspaceRoleArn IN THAT REQUEST is refused with ValidationException and the message 'When the permissionType is CUSTOMER_MANAGED a Workspace Role ARN should be provided.' (fixed text, no variable part); the workspace stays SERVICE_MANAGED. The same switch naming the role is applied.
Emulator: the role-less switch is accepted — HTTP 202 with permissionType 'CUSTOMER_MANAGED' and status 'UPDATING', the handler silently reusing the workspaceRoleArn stored at create time instead of requiring one in the request.
Why: the request is a partial update, so a caller that means to switch permission mode and genuinely has no role to offer is told nothing and ends up with a CUSTOMER_MANAGED workspace bound to a role it did not name in that call — AWS refuses precisely so the role is stated explicitly.
Fix: UpdateWorkspace's validation must require workspaceRoleArn in the same request whenever permissionType is being set to CUSTOMER_MANAGED, and refuse with that ValidationException leaving the workspace untouched.
Traces: grafana.update-workspace-customer-managed-without-role-rejected.

--- Cause 9 of 9: UpdateWorkspace rejects organizationRoleName on a SERVICE_MANAGED workspace, which AWS accepts and stores. Failing check: grafana.update-workspace-organization-role-name-kept-on-service-managed-workspace.
AWS: Smithy — UpdateWorkspace.organizationRoleName targets OrganizationRoleName (@length 1..2048, @sensitive) with no stated dependency on permissionType; ValidationException is modeled but the model ties no such rule to it. Recorded behavior: UpdateWorkspace stores organizationRoleName on a SERVICE_MANAGED workspace without changing its permissionType or accountAccessType, DescribeWorkspace then reports the stored name, and the name survives a later switch to CUSTOMER_MANAGED.
Emulator: the call is refused with HTTP 400 ValidationException 'organizationRoleName can only be used with a workspace whose permissionType is CUSTOMER_MANAGED' — a cross-member rule AWS does not enforce. Hypothesis: the handler conflates organizationRoleName with the CUSTOMER_MANAGED workspaceRoleArn requirement.
Why: a caller setting the org-level role ahead of a permission switch (the documented order) is blocked outright, and no sequence of calls reaches the state AWS reaches.
Fix: remove that cross-member precondition from UpdateWorkspace's validation and have the handler persist organizationRoleName on a SERVICE_MANAGED workspace, leaving permissionType and accountAccessType unchanged.
Traces: grafana.update-workspace-organization-role-name-kept-on-service-managed-workspace.

## Evidence
Behavioral suite: 27/41 passed; grafana 25/36 (11 failed). All eleven grafana failures are reproduced below as expected-vs-actual.

Cause 1 — grafana.create-workspace-client-token-reuse-with-changed-name-rejected:
  expected: ('ConflictException', 'Duplicate request for workspace'), HTTP 409, no workspace created
  actual:   AssertionError: CreateWorkspace was accepted with status 'CREATING' and name '<renamed workspace name>'

Cause 2 — grafana.create-workspace-request-tag-condition-denies-untagged-request-rejected:
  expected: ('AccessDeniedException', 'User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: grafana:CreateWorkspace on resource: arn:aws:grafana:<region>:<account>:/workspaces because no identity-based policy allows the grafana:CreateWorkspace action')
  actual:   ('BadRequestException', 'Invalid request body')
  (control, which passed: the request carrying the matching aws:RequestTag/team value reaches the service's own ('BadRequestException', 'Invalid request body') for the 65-character clientToken)

Cause 3 — grafana.disassociate-license-unassigned-workspace-rejected:
  expected message: 'License type requested is invalid. Requested license type: STANDARD'
  actual message:   "1 validation error detected: Value 'STANDARD' at 'licenseType' failed to satisfy constraint: Member must satisfy enum value set: [ENTERPRISE, ENTERPRISE_FREE_TRIAL]"
  (code ValidationException matched in both)

Cause 4 — grafana.empty-network-allow-lists-refuse-workspace-http-api:
  assertion: host.split('.')[:3] == [workspace_id, 'grafana-workspace', region]
  actual:    AssertionError: workspace endpoint '127.0.0.1:40219'   (the literal host/port is this run's environment; the missing label structure is the defect)
  grafana.network-access-control-prefix-list-gates-workspace-endpoint-rejected:
  assertion: re.fullmatch(r'<workspace-id>\.grafana-workspace\.<region>\.[a-z0-9.-]+', host)
  actual:    AssertionError: DescribeWorkspace endpoint has 15 characters, not a host under grafana-workspace

Cause 5 — grafana.list-versions-answers-whole-list-whatever-max-results:
  expected: every maxResults (1, 0, 101) answers the full grafanaVersions list with nextToken absent
  actual:   AssertionError: ListVersions {'maxResults': 1} returned a nextToken of 4 characters

Cause 6 — grafana.list-versions-for-workspace-needs-describe-workspace-rejected:
  expected: ('AccessDeniedException', 'User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: grafana:DescribeWorkspace on resource: arn:aws:grafana:<region>:<account>:/workspaces/<workspace-id> because no identity-based policy allows the grafana:DescribeWorkspace action')
  actual:   ('ResourceNotFoundException', 'Workspace with id=<workspace-id> of account=<account> does not exist.')

Cause 7 — grafana.tag-resource-unassigned-workspace-arn-rejected:
  expected: ('NotFoundException', 'Resource was not found')
  actual:   TagResource gave 'ResourceNotFoundException': 'Workspace with id=<id> of account=<account> does not exist.'
  grafana.tag-resource-unknown-workspace-arn-stores-no-tags-rejected:
  expected: ('NotFoundException', 'Resource was not found') from ListTagsForResource / TagResource / UntagResource
  actual:   ('ResourceNotFoundException', 'Workspace with id=<id> of account=<account> does not exist.')

Cause 8 — grafana.update-workspace-customer-managed-without-role-rejected:
  expected: ('ValidationException', 'When the permissionType is CUSTOMER_MANAGED a Workspace Role ARN should be provided.') and permissionType left SERVICE_MANAGED
  actual:   AssertionError: expected a refusal, the call returned HTTPStatusCode 202 with workspace permissionType 'CUSTOMER_MANAGED', status 'UPDATING', workspaceRoleArn carried over from create

Cause 9 — grafana.update-workspace-organization-role-name-kept-on-service-managed-workspace:
  expected: 202, organizationRoleName stored, permissionType still SERVICE_MANAGED
  actual:   botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the UpdateWorkspace operation: organizationRoleName can only be used with a workspace whose permissionType is CUSTOMER_MANAGED

## Steps to Reproduce
Boot the emulator with grafana, iam, sts (and, for cause 4, ec2) registered, then:

Cause 1: CreateWorkspace{accountAccessType=CURRENT_ACCOUNT, permissionType=CUSTOMER_MANAGED, authenticationProviders=[SAML], workspaceRoleArn=<role>, workspaceName=<N>, clientToken=<T>}. Replay it byte-identically — the first workspace comes back. Now replay it with workspaceName=<N>-renamed and the same clientToken <T> while the first is still CREATING: expect 409 ConflictException 'Duplicate request for workspace'; the emulator returns 202 with a new CREATING workspace named <N>-renamed.

Cause 2: create a role trusted by the account with the inline policy Allow [grafana:CreateWorkspace, grafana:TagResource] on '*' under Condition StringEquals aws:RequestTag/team=<team>; AssumeRole it and call CreateWorkspace with NO tags (any clientToken). Expect 403 AccessDeniedException naming grafana:CreateWorkspace on arn:aws:grafana:<region>:<account>:/workspaces; the emulator answers BadRequestException 'Invalid request body'.

Cause 3: DisassociateLicense{workspaceId=g-<10 hex, never created>, licenseType=STANDARD}. Expect ValidationException 'License type requested is invalid. Requested license type: STANDARD'; the emulator returns the generic enum-constraint sentence.

Cause 4: CreateWorkspace a SERVICE_MANAGED workspace, wait for ACTIVE, then DescribeWorkspace and read workspace.endpoint. Expect a host whose first three dot-labels are <workspace-id>, 'grafana-workspace', <region>; the emulator returns a bare host:port.

Cause 5: ListVersions with maxResults=1 (and 0 and 101 with client parameter validation off). Expect the whole grafanaVersions list and no nextToken in every case; the emulator returns a truncated page plus a nextToken for maxResults=1.

Cause 6: create a role allowed ONLY grafana:ListVersions, assume it, and call ListVersions{workspaceId=g-<10 hex, never created>}. Expect 403 AccessDeniedException naming grafana:DescribeWorkspace on the workspace ARN; the emulator answers 404 ResourceNotFoundException. (A twin role also allowed grafana:DescribeWorkspace correctly reaches that ResourceNotFoundException.)

Cause 7: with arn = arn:aws:grafana:<region>:<account>:/workspaces/g-<10 hex, never created>, call ListTagsForResource{resourceArn=arn}, TagResource{resourceArn=arn, tags={k:v}}, UntagResource{resourceArn=arn, tagKeys=[k]}. Expect NotFoundException 'Resource was not found' from each; the emulator answers ResourceNotFoundException 'Workspace with id=... of account=... does not exist.'

Cause 8: CreateWorkspace SERVICE_MANAGED with a workspaceRoleArn, wait for ACTIVE, then UpdateWorkspace{workspaceId, permissionType=CUSTOMER_MANAGED} with NO workspaceRoleArn. Expect ValidationException 'When the permissionType is CUSTOMER_MANAGED a Workspace Role ARN should be provided.' and permissionType still SERVICE_MANAGED; the emulator returns 202 and flips to CUSTOMER_MANAGED.

Cause 9: CreateWorkspace SERVICE_MANAGED, wait for ACTIVE, then UpdateWorkspace{workspaceId, organizationRoleName=<an IAM role name>}. Expect 202 with the name stored and permissionType unchanged; the emulator refuses with ValidationException 'organizationRoleName can only be used with a workspace whose permissionType is CUSTOMER_MANAGED'.
