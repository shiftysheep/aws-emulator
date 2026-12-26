Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-workload-profile-version-upgrade
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-workload-profile-version-upgrade wellarchitected-organizational-report-unknown-id-refusals wellarchitected-pagination-and-limit-validation
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|UpgradeProfileVersion|4xx->2xx|$
Issue-Key: wellarchitected|UpgradeProfileVersion|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: wellarchitected|UpgradeProfileVersion|4xx->2xx|status
Issue-Key: wellarchitected|GetAgentOrganizationalReportData|4xx->4xx|$.Message
Issue-Key: wellarchitected|ListAnswers|2xx->2xx|$.NextToken
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: 65f9840d127f127052b583d54e90442f09c744a6

# wellarchitected: UpgradeProfileVersion skips the milestone-name conflict, and AccessDenied text plus NextToken form diverge

> _Note: this issue was identified against the code base at commit `65f9840d127f127052b583d54e90442f09c744a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpgradeProfileVersion

## Description
Three net-new divergences of the wellarchitected emulator against the recorded AWS wire behavior. They are bundled because they belong to one service; each is an independent cause and ALL THREE must be closed.

=== Cause 1 of 3: UpgradeProfileVersion does not meter MilestoneName for uniqueness when the upgrade moves nothing, so a name already taken is accepted with HTTP 200 instead of the modelled 409 ConflictException. (fixture wellarchitected-workload-profile-version-upgrade, step task#11) ===

AWS: Smithy (services/service-com-amazonaws-wellarchitected-wellarchitectedapiservicelambda/smithy-model/com-amazonaws-wellarchitected-wellarchitectedapiservicelambda.json): UpgradeProfileVersion is PUT /workloads/{WorkloadId}/profiles/{ProfileArn}/upgrade with success code 200 and input members WorkloadId (@httpLabel, required), ProfileArn (@httpLabel, required), MilestoneName (MilestoneName, @length min 3 max 100) and ClientRequestToken (@idempotencyToken); it models ConflictException at HTTP 409. MilestoneName is documented as "The name of the milestone in a workload. Milestone names must be unique within a workload." For the wording this is recorded behavior only: the recorded AWS response for this step is HTTP 409 with body {"Message": "[Conflict] Milestone with name <MilestoneName> already exists under workload <WorkloadId>. Capitalization and whitespace are ignored in milestone names."} and an x-amzn-errortype header naming the error. In that message the FIXED text is "[Conflict] Milestone with name ", " already exists under workload ", and ". Capitalization and whitespace are ignored in milestone names."; the VARIABLE parts are the MilestoneName exactly as the request sent it and the WorkloadId from the request (the recording's sim2real-probe-waupgms-7ca8d030 / b55ac5d94b277abbbb0c6d75ae686ac2 are that run's values filling the template, not part of it). So AWS decides milestone-name uniqueness for this operation whenever a MilestoneName is supplied, independently of whether the profile association actually has a newer version to move to.

Emulator: answers HTTP 200 with an empty body and no x-amzn-errortype header for the same request. The uniqueness check is gated on the upgrade being a real move: src/ops/upgrade_profile_version.rs line 315 reads `if let Some(milestone_name) = input.milestone_name.clone().filter(|_| upgrades_profile)`, where `upgrades_profile` (lines 290-297) is true only when the workload's association is pinned at some version other than the profile's latest. When the association is already at the latest version the request names, state::record_milestone is never called, so MilestoneRefusal::NameTaken -> ConflictException (lines 318-328) is never reached and a name already held by a milestone of that workload is silently accepted as success.

Why: a client cannot tell a rejected duplicate milestone name from an accepted one. On AWS the call fails with 409 and the caller retries with a fresh name or treats the upgrade as not performed; against the emulator the very same call reports success, so retry/idempotency logic, provisioning scripts and tests that assert the conflict all take the wrong branch, and a caller believes a milestone was recorded under that name when none was.

Fix: the handler's control flow in src/ops/upgrade_profile_version.rs — the MilestoneName refusal must be decided whenever the request carries a MilestoneName, not only when `upgrades_profile` holds, so the name is metered against the workload's milestones (the loose comparison state::normalize_unique_name already implements) before anything is written. The refusal itself and its wording already exist and are correct in state::record_milestone's MilestoneRefusal::NameTaken path; only the gating is wrong. Keep the envelope the model and recording agree on: HTTP 409 ConflictException with the x-amzn-errortype header and the message above.

Traces: wellarchitected-workload-profile-version-upgrade#task#11 (UpgradeProfileVersion, expected 409 / actual 200, body empty where the ConflictException was recorded).

=== Cause 2 of 3: GetAgentOrganizationalReportData refuses an unentitled caller with the model's generic AccessDeniedException documentation sentence instead of AWS's organization-specific diagnostic. (fixture wellarchitected-organizational-report-unknown-id-refusals, step task#5) ===

AWS: Smithy: GetAgentOrganizationalReportData is GET /api/v1/agent-organizational-reports/{reportId}/data with reportId (@httpLabel, required, pattern ^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$) and format (@httpQuery, required, OrganizationalReportFormat enum); it models AccessDeniedException at HTTP 403, whose documentation string is "User does not have sufficient access to perform this action." The model states no message text for a particular refusal, so for the wording this is recorded behavior only: the recorded AWS response for this step is HTTP 403 whose $.Message is "Caller is not authorized for organization {{org_id}}" — fixed text "Caller is not authorized for organization " followed by a variable part, the AWS Organizations organization id of the caller (the corpus parameterizes it as {{org_id}}, so it is substituted per run and is not a literal requirement). The status (403) and the error class (AccessDeniedException) both match; only the diagnostic text diverges.

Emulator: answers HTTP 403 AccessDeniedException with $.Message = "User does not have sufficient access to perform this action." — the model's generic documentation sentence, a CONSTANT that names neither the organization the caller was judged against nor anything else from the request or state. The refusal is raised in src/ops/get_agent_organizational_report_data.rs lines 207-212 from the store's one organizational-entitlement decision (state::...::entitled_organization), which is where that wording is built.

Why: a caller that attributes a 403 from its diagnostic — support tooling, a CLI user, or a test asserting on the refusal of the organizational surface — cannot tell an organization-entitlement refusal from any other access denial, and cannot see which organization the call was evaluated against. Anything written against AWS's message (or any assertion that the message quotes the organization id) passes on AWS and fails here.

Fix: the wording of the entitlement refusal, not the handler's control flow (deciding entitlement before resolving the report id is correct). It belongs in this service's organizational-entitlement refusal — the AccessDeniedException that state::...::entitled_organization builds — which must word the refusal as AWS words it for an unauthorized organization: AWS's fixed text with the caller's organization id substituted from the organization context the handler already reads (state::caller_organization_id). The envelope stays HTTP 403 AccessDeniedException.

Traces: wellarchitected-organizational-report-unknown-id-refusals#task#5 (GetAgentOrganizationalReportData, expected 403 / actual 403, $.Message diverges).

=== Cause 3 of 3: ListAnswers hands back a continuation token whose form does not satisfy the shape the corpus asserts for AWS's NextToken. (fixture wellarchitected-pagination-and-limit-validation, step task#7) ===

AWS: Smithy: ListAnswers is GET /workloads/{WorkloadId}/lensReviews/{LensAlias}/answers, @paginated with inputToken/outputToken NextToken and pageSize MaxResults; ListAnswersOutput$NextToken targets NextToken, @pattern(^[A-Za-z0-9+\/=_-]+$), documented only as "The token to use to retrieve the next set of results". The model fixes nothing beyond that character class, so this is recorded behavior only: the recorded AWS response for this step is HTTP 200 and the corpus asserts $.NextToken by SHAPE rather than literally (expected value reported as '<shaped-not-asserted>'), and the emulator's token does not satisfy that shaped assertion. Hypothesis: AWS mints this service's continuation tokens in the standard base64 alphabet (A-Za-z0-9+/ with '=' padding) and of a different length class, so the recorded shape excludes the URL-safe characters '-' and '_'; the emulator's token contains both.

Emulator: ListAnswers returns HTTP 200 with the modelled page but a NextToken of the form '<base64url of an AES-GCM envelope>' — nonce || sealed cursor || tag, rendered with the URL-safe base64 alphabet and '=' padding (src/state/cursor_token.rs: seal_cursor, cursor_coder, which deliberately chooses URL_SAFE), reached from src/ops/list_answers.rs line 321 via state::question_page. The observed value in the replay was 84 characters containing '-' and '_'. The status (200) and the rest of the page match; only the token's form diverges.

Why: the token is opaque, but its FORM is observable: a client (or a recorded-traffic test, or a proxy/validator) that stores, logs or pattern-checks a Well-Architected NextToken sees a value of a different alphabet and length class than production returns, so assertions and fixtures written against AWS's token form fail against the emulator and vice versa. Nothing about the resume semantics is wrong — a token handed back is opened and resumes correctly.

Fix: the token encoding in src/state/cursor_token.rs (the one place every paginated read of this service mints and opens a NextToken), which must render the sealed cursor in the form AWS's tokens take while keeping the existing properties the module relies on (deterministic per position, opaque, openable only by this encoder). No operation handler needs to change; every paginated read goes through that module.

Traces: wellarchitected-pagination-and-limit-validation#task#7 (ListAnswers, expected 200 / actual 200, $.NextToken diverges).

Not covered by the open issues: 20261120T200450Z-wellarchitected-listanswers-refuses-an-undefined-pillarid-with-a-constant.md owns only the PillarId ValidationException wording at step task#6 of the same fixture (not step task#7's NextToken); 20261217T021345Z (GetProfileTemplate), 20261221T045739Z (ListLenses) and 20261224T114802Z (GetProfile) are about catalog/questionnaire content and carry none of these three replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 336 steps, 324 passed).

Cause 1 — fixture wellarchitected-workload-profile-version-upgrade, step task#11, operation UpgradeProfileVersion, verdict mismatch (expected_status 409, actual_status 200):
  status: expected 409, got 200
  $: empty_body (expected {'Message': '[Conflict] Milestone with name sim2real-probe-waupgms-7ca8d030 already exists under workload b55ac5d94b277abbbb0c6d75ae686ac2. Capitalization and whitespace are ignored in milestone names.'}, got {})
  $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)
Expected (AWS, recorded): HTTP 409 ConflictException naming the already-taken milestone name and the workload it is taken under, with the x-amzn-errortype header.
Actual (emulator): HTTP 200, empty body, no error-type header — the upgrade reports success and the duplicate milestone name is never metered, because src/ops/upgrade_profile_version.rs:315 gates the check on `upgrades_profile` (computed at lines 290-297).

Cause 2 — fixture wellarchitected-organizational-report-unknown-id-refusals, step task#5, operation GetAgentOrganizationalReportData, verdict mismatch (expected_status 403, actual_status 403):
  $.Message: value_mismatch (expected 'Caller is not authorized for organization {{org_id}}', got 'User does not have sufficient access to perform this action.')
Expected (AWS, recorded): HTTP 403 AccessDeniedException whose Message is "Caller is not authorized for organization " + the caller's organization id.
Actual (emulator): HTTP 403 AccessDeniedException whose Message is the model's generic documentation sentence, constant and carrying no organization id (raised at src/ops/get_agent_organizational_report_data.rs:207-212 from state::...::entitled_organization).

Cause 3 — fixture wellarchitected-pagination-and-limit-validation, step task#7, operation ListAnswers, verdict mismatch (expected_status 200, actual_status 200):
  $.NextToken: value_mismatch (expected '<shaped-not-asserted>', got '0-fTQqXNZcwpCb8zNIbwFyZUUtZ6DDfLOISR3LE6ylbm4MirkR8HZnmkyvAz8xT_MdBzJI6_LMfIWObgXTs=')
Expected (AWS, recorded): HTTP 200 whose NextToken conforms to the shape the corpus asserts for an AWS Well-Architected continuation token.
Actual (emulator): HTTP 200 whose NextToken is a URL-safe-base64 AES-GCM envelope containing '-' and '_' (src/state/cursor_token.rs seal_cursor/cursor_coder, reached from src/ops/list_answers.rs:321).

## Steps to Reproduce
Cause 1 (UpgradeProfileVersion conflict not raised):
1. Start the emulator from this checkout and point an AWS client at it.
2. Create a workload, create a profile, and associate the profile with the workload (AssociateProfiles) so the association is pinned at the profile's CURRENT version — do not revise the profile afterwards, so the upgrade has nothing to move.
3. Record a milestone of that workload under some name, e.g. `aws wellarchitected create-milestone --workload-id <id> --milestone-name probe-milestone`.
4. Call `aws wellarchitected upgrade-profile-version --workload-id <id> --profile-arn <arn> --milestone-name probe-milestone` (PUT /workloads/<id>/profiles/<arn>/upgrade).
5. Observe HTTP 200 with an empty body. AWS answers HTTP 409 ConflictException: '[Conflict] Milestone with name probe-milestone already exists under workload <id>. Capitalization and whitespace are ignored in milestone names.' The same holds for a name differing only in case or whitespace.
6. Equivalent replay: replay fixture wellarchitected-workload-profile-version-upgrade and inspect step task#11.

Cause 2 (generic AccessDenied diagnostic):
1. With the emulator running, call GetAgentOrganizationalReportData as a caller whose organization is not entitled to the organizational surface (organization integration not enabled), e.g. GET /api/v1/agent-organizational-reports/<uuid>/data?format=<published format>.
2. Observe HTTP 403 AccessDeniedException with Message 'User does not have sufficient access to perform this action.' instead of AWS's 'Caller is not authorized for organization <org-id>'.
3. Equivalent replay: replay fixture wellarchitected-organizational-report-unknown-id-refusals and inspect step task#5.

Cause 3 (NextToken form):
1. With the emulator running, create a workload with a lens associated so a lens review with more questions than one page exists.
2. Call `aws wellarchitected list-answers --workload-id <id> --lens-alias wellarchitected --max-results 1` (GET /workloads/<id>/lensReviews/wellarchitected/answers?MaxResults=1).
3. Observe HTTP 200 whose NextToken is a URL-safe base64 value containing '-' and '_' (e.g. '0-fTQq...Ts='), which does not conform to the token form the recording asserts for this service.
4. Equivalent replay: replay fixture wellarchitected-pagination-and-limit-validation and inspect step task#7.
