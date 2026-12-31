Issue-Source: trace-sweep-divergence
Issue-Trace: amplify-create-branch-backend-stack-arn-grammar
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplify-create-branch-backend-stack-arn-grammar amplify-create-branch-free-text-member-validation
Issue-Shape-Id: com.amazonaws.amplify#Amplify
Issue-Key: amplify|CreateBranch|4xx->4xx|$.message
Issue-Key: amplify|CreateBranch|4xx->2xx|$.message
Issue-Key: amplify|CreateBranch|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: amplify|CreateBranch|4xx->2xx|status
Issue-Key: amplify|GetBranch|4xx->2xx|$.message
Issue-Key: amplify|GetBranch|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: amplify|GetBranch|4xx->2xx|status
Issue-Key: amplify|CreateBranch|2xx->4xx|$.branch
Issue-Key: amplify|CreateBranch|2xx->4xx|status
Issue-Key: amplify|GetBranch|2xx->2xx|$.branch.backend.stackArn
Issue-Key: amplify|CreateBranch|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: amplify|CreateBranch|4xx->4xx|status
Issue-Key: amplify|GetBranch|2xx->2xx|$.branch.backendEnvironmentArn
Issue-Key: amplify|GetBranch|2xx->2xx|$.branch.displayName
Issue-Key: amplify|GetBranch|2xx->2xx|$.branch.pullRequestEnvironmentName
Issue-Finder-Service: com.amazonaws.amplify#Amplify
Issue-Trace-Services: com.amazonaws.amplify#Amplify
Issue-Commit: 9bed58119196917d53d39273fbe5d8c50694abad

# amplify CreateBranch admits backend requests AWS refuses: missing cross-member validation corrupts branch state and reads

> _Note: this issue was identified against the code base at commit `9bed58119196917d53d39273fbe5d8c50694abad`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBranch

## Description
This bundle carries SEVEN distinct causes in the amplify CreateBranch/GetBranch surface. They share one fault: CreateBranch validates only the per-member boundary constraints and never the cross-member / referential rules AWS applies to `backend.stackArn` and `backendEnvironmentArn`, so a request AWS refuses is accepted, stored, and then answered to every later reader — while the one recorded request AWS accepts is refused as a duplicate. A fixer must close all seven before submitting.

None of the open amplify issues cover these: 20261109T035650Z (ListJobs/StartDeployment/UntagResource), 20261111T130904Z and 20261121T032742Z (App.defaultDomain / branch hosting host), 20261109T143214Z and 20261227T083512Z (amplify__s3 deployment lifecycle) all concern other operations.

Cause 1 of 7: the constraint-violation message drops the pattern's anchors.
  AWS: Smithy: Backend$stackArn targets StackArn with @pattern ^arn:aws:cloudformation:[a-z0-9-]+:\d{12}:stack/.+/.+$ (@length 20..2048); CreateBranch models BadRequestException (HTTP 400). The recorded refusal is 400 with the standard constraint message whose fixed text is "1 validation error detected: Value '<value>' at '<memberPath>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" — <value> is the rejected value from the request, <memberPath> the member's path in the input (here 'backend.stackArn'), and <pattern> the modelled pattern REPRODUCED VERBATIM, anchors included: ^arn:aws:cloudformation:[a-z0-9-]+:\d{12}:stack/.+/.+$ .
  Emulator: same status 400 and same message except the pattern is emitted with the leading ^ and trailing $ stripped: "... Member must satisfy regular expression pattern: arn:aws:cloudformation:[a-z0-9-]+:\d{12}:stack/.+/.+".
  Why: clients and test harnesses substring-match or re-compile the pattern out of the message to report or re-validate input; an unanchored pattern is a different (strictly weaker) regex, so a client that re-checks its own value against the reported pattern accepts values the service rejects.
  Fix: the boundary/constraint validator's message formatter for @pattern violations — it must print the modelled pattern string unmodified rather than a normalized/stripped form.
  Traces: amplify-create-branch-backend-stack-arn-grammar#task#2 (also amplify-create-branch-free-text-member-validation#task#9).

Cause 2 of 7: a backend.stackArn whose stack name disagrees with branchName is accepted instead of refused 400.
  AWS: recorded behavior only (the model states the ARN grammar but not this cross-member rule). The recording shows CreateBranch answering HTTP 400 BadRequestException with the message "The branchName in the request does not match the branchName in the stackArn" — this message is entirely fixed text, with no values drawn from the request. Smithy: CreateBranch errors include BadRequestException @httpError 400; the modelled error type is announced in the x-amzn-errortype header.
  Emulator: HTTP 200 with a created branch; no message, no x-amzn-errortype header.
  Why: the Gen 2 branch/stack binding is never enforced, so a caller can attach one branch's CloudFormation stack to another branch and the emulator reports the association as valid. The branch that AWS would not have created now exists, which is what causes 3-5 below.
  Fix: CreateBranch's handler validation (services/service-com-amazonaws-amplify-amplify/src/ops/create_branch.rs) — add the branchName/stackArn consistency check alongside the existing name and duplicate checks, before the branch record is built.
  Traces: amplify-create-branch-backend-stack-arn-grammar#task#4 (also amplify-create-branch-free-text-member-validation#task#5).

Cause 3 of 7: GetBranch answers 200 for a branch AWS never created.
  AWS: Smithy: GetBranch errors include NotFoundException @httpError 404. For a branch name that does not exist under the app, the recording shows 404 with the message "Branch <branchName> not found." — fixed text "Branch " ... " not found." around the branchName taken from the request's URI label — plus the shaped x-amzn-errortype header.
  Emulator: HTTP 200 with a full branch projection; no message, no x-amzn-errortype.
  Why: a client probing for a branch's existence (the normal create-if-absent flow) concludes the branch exists. The read only succeeds because the create in cause 2 was wrongly admitted, so this is the same root cause observed on the read path.
  Fix: follows from cause 2 — once the invalid create is refused, GetBranch's existing not-found path returns 404; verify GetBranch's lookup keys strictly on (appId, branchName).
  Traces: amplify-create-branch-backend-stack-arn-grammar#task#5 (also amplify-create-branch-free-text-member-validation#task#6, #task#8, #task#10).

Cause 4 of 7: the one CreateBranch AWS accepts is refused 400 as a duplicate.
  AWS: Smithy: CreateBranch returns 200 with the @required `branch` member (Branch) for a well-formed request whose stackArn matches branchName and whose branch does not yet exist. The recording shows 200 and a Branch whose backend.stackArn echoes the request's ARN.
  Emulator: HTTP 400 and no `branch` member; the duplicate-name refusal ("Failed to create branch. The branch <branchName> already exists for the app <appId>") fires because the request AWS refused in cause 2 already inserted a branch under that name.
  Why: the caller's legitimate create fails outright, so the Gen 2 branch is never provisioned and every downstream step runs against the wrong record.
  Fix: same component as cause 2 — refusing the invalid create leaves the app unchanged, so the valid create reaches the insert path in create_branch.rs (the duplicate check at the top of `handle` is correct; it is being reached with corrupt state).
  Traces: amplify-create-branch-backend-stack-arn-grammar#task#6 (also amplify-create-branch-free-text-member-validation#task#11).

Cause 5 of 7: GetBranch reports a backend.stackArn that belongs to a different branch.
  AWS: Smithy: Branch$backend targets Backend{stackArn}. A branch's backend.stackArn is the value the accepted CreateBranch supplied for THAT branch; the recording shows GetBranch echoing the requested branch's own stack ARN, whose stack-name segment carries that branch's name.
  Emulator: HTTP 200 but backend.stackArn names another branch's stack — the stack-name segment carries a different branch name than the branch being read (expected stack name segment ...-<requestedBranch>-branch-..., got ...-<otherBranch>-branch-...).
  Why: a Gen 2 client resolves the branch's CloudFormation stack from this ARN; pointing it at another branch's stack sends stack reads and updates to the wrong resource.
  Fix: CreateBranch's state write plus the read projection — the backend recorded for a branch must be the one its own accepted request carried (create_branch.rs ~line 322 stores `input.backend`), not one carried over from another create.
  Traces: amplify-create-branch-backend-stack-arn-grammar#task#7.

Cause 6 of 7: an unknown backendEnvironmentArn is not refused 404.
  AWS: Smithy: CreateBranch errors include NotFoundException @httpError 404; backendEnvironmentArn is BackendEnvironmentArn (@length 0..1000, @pattern ^(?s) — i.e. free text at the boundary, so the referential check is the service's). The recording shows 404 with the message "Backend environment <backendEnvironmentArn> not found." — fixed text "Backend environment " ... " not found." around the ARN exactly as the request supplied it.
  Emulator: HTTP 400 with x-amzn-errortype BadRequestException and the duplicate-name message "Failed to create branch. The branch <branchName> already exists for the app <appId>" — the wrong status, the wrong error shape and a message about a different condition.
  Why: a client that creates a branch against a mistyped or deleted backend environment gets a conflict it cannot act on instead of the not-found it must handle, and (where state is not already corrupt) the branch is created bound to a backend environment that does not exist.
  Fix: CreateBranch's handler validation in create_branch.rs — resolve backendEnvironmentArn against the app's backend environments and return the modelled NotFoundException before the duplicate-name and insert paths.
  Traces: amplify-create-branch-free-text-member-validation#task#7.

Cause 7 of 7: GetBranch reports the refused request's free-text members instead of the accepted request's values.
  AWS: Smithy: Branch$backendEnvironmentArn, Branch$displayName (@required, @length 0..255) and Branch$pullRequestEnvironmentName (@length 0..20) are each reported as the accepted CreateBranch set them. The recording shows the branch reporting the backend environment ARN, the displayName the accepted request supplied, and the pullRequestEnvironmentName it supplied.
  Emulator: HTTP 200 but backendEnvironmentArn is the raw free-text value of the earlier refused request (a non-ARN string containing a tab), displayName is the branch-name-derived default rather than the supplied display name, and pullRequestEnvironmentName is null where a value was supplied.
  Why: every read of the branch returns members from a request AWS never accepted — a client reading back what it just configured sees different values, and the non-ARN backendEnvironmentArn breaks any consumer that parses it.
  Fix: same root as causes 2 and 6 (create_branch.rs validation) plus the branch projection: the stored record must come from the accepted request, and displayName/pullRequestEnvironmentName must be carried from it rather than defaulted (create_branch.rs ~lines 277-279 and ~line 314).
  Traces: amplify-create-branch-free-text-member-validation#task#12.

## Evidence
Replay of trace set simparity-wire-aws-v1 (22 fixtures, 182 steps, 160 passed, 22 mismatched, score 87.9%). All seven clusters are service=amplify, with empty stub_path and empty owned_by.

1) amplify-create-branch-backend-stack-arn-grammar#task#2 CreateBranch — status 400 expected, 400 got; $.message value_mismatch: expected "... Member must satisfy regular expression pattern: ^arn:aws:cloudformation:[a-z0-9-]+:\\d{12}:stack/.+/.+$", got "... Member must satisfy regular expression pattern: arn:aws:cloudformation:[a-z0-9-]+:\\d{12}:stack/.+/.+" (affected 2).
2) amplify-create-branch-backend-stack-arn-grammar#task#4 CreateBranch — status: expected 400, got 200; $.message missing (expected 'The branchName in the request does not match the branchName in the stackArn'); $headers.x-amzn-errortype missing (affected 2).
3) amplify-create-branch-backend-stack-arn-grammar#task#5 GetBranch — status: expected 404, got 200; $.message missing (expected 'Branch sim2realstk069fe61a not found.'); $headers.x-amzn-errortype missing (affected 4).
4) amplify-create-branch-backend-stack-arn-grammar#task#6 CreateBranch — status: expected 200, got 400; $.branch missing (expected the full Branch with backend.stackArn '...stack/amplify-<appId>-<branchName>-branch-<suffix>/<uuid>') (affected 2).
5) amplify-create-branch-backend-stack-arn-grammar#task#7 GetBranch — 200/200; $.branch.backend.stackArn value_mismatch: expected the requested branch's stack (…-sim2realstk069fe61a-branch-…), got another branch's stack (…-sim2realothbfc5f23c-branch-…).
6) amplify-create-branch-free-text-member-validation#task#7 CreateBranch — status: expected 404, got 400; $.message value_mismatch: expected 'Backend environment arn:aws:amplify:<region>:<account>:apps/<appId>/backendenvironments/<name> not found.', got 'Failed to create branch. The branch <branchName> already exists for the app <appId>'; $headers.x-amzn-errortype shape_mismatch (got 'BadRequestException').
7) amplify-create-branch-free-text-member-validation#task#12 GetBranch — 200/200; $.branch.backendEnvironmentArn value_mismatch (expected the backend-environment ARN, got the refused request's free text 'not an arn\twith tab'); $.branch.displayName value_mismatch (expected the supplied display name, got the branch-name default); $.branch.pullRequestEnvironmentName type_mismatch (expected the supplied value, got None).

Model evidence: smithy_query(operation="CreateBranch,GetBranch") — CreateBranch POST /apps/{appId}/branches, errors BadRequestException(400)/NotFoundException(404)/LimitExceededException(429); GetBranch GET /apps/{appId}/branches/{branchName}, errors BadRequestException(400)/NotFoundException(404). smithy_query(shape="Backend,Branch,StackArn") — StackArn @length 20..2048 @pattern ^arn:aws:cloudformation:[a-z0-9-]+:\\d{12}:stack/.+/.+$ ; Branch$displayName @required; Branch$pullRequestEnvironmentName @length 0..20.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire corpus simparity-wire-aws-v1.
3. Cause 1: replay amplify-create-branch-backend-stack-arn-grammar step task#2 — CreateBranch with a backend.stackArn lacking the trailing /<stack-id> segment; compare the pattern text in $.message against the modelled @pattern (anchors must be present).
4. Cause 2: replay the same fixture step task#4 — CreateBranch whose backend.stackArn names a stack for a DIFFERENT branch than branchName; expect 400 BadRequestException 'The branchName in the request does not match the branchName in the stackArn'.
5. Cause 3: replay step task#5 — GetBranch for that branch name; expect 404 NotFoundException 'Branch <branchName> not found.'
6. Cause 4: replay step task#6 — the well-formed CreateBranch whose stackArn matches branchName; expect 200 and a Branch echoing that stackArn.
7. Cause 5: replay step task#7 — GetBranch for that branch; expect backend.stackArn to be the branch's own stack.
8. Cause 6: replay amplify-create-branch-free-text-member-validation step task#7 — CreateBranch with a backendEnvironmentArn naming a backend environment that does not exist; expect 404 NotFoundException 'Backend environment <arn> not found.'
9. Cause 7: replay the same fixture step task#12 — GetBranch and compare backendEnvironmentArn, displayName and pullRequestEnvironmentName with the values the ACCEPTED CreateBranch supplied.
