Issue-Source: trace-sweep-divergence
Issue-Trace: iam-workload-identity-template-path-pattern-rules
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-workload-identity-template-path-pattern-rules iam-workload-identity-template-attestation-policy-get-and-delete iam-workload-identity-template-lifecycle
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|CreateWorkloadIdentityTemplate|4xx->2xx|$.ErrorResponse
Issue-Key: iam|CreateWorkloadIdentityTemplate|4xx->2xx|status
Issue-Key: iam|GetWorkloadIdentityTemplate|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|CreateWorkloadIdentityTemplate|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|DeleteWorkloadIdentityTemplate|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|DeleteWorkloadIdentityProvider|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 2969dd04faac61fbdc4bea065059f5a01782433e

# iam workload identity template surface diverges: pathPattern never validated, refusal wording emulator-authored, provider deletion blocked

> _Note: this issue was identified against the code base at commit `2969dd04faac61fbdc4bea065059f5a01782433e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkloadIdentityTemplate

## Description
The emulator's Workload Identity Template operations diverge from AWS on both their validation and their refusal wording: PathPattern is not validated at all (an input AWS refuses with 400 ValidationError is accepted 200), and the NoSuchEntity / EntityAlreadyExists messages for templates are emulator-authored sentences rather than AWS's. Accepting the invalid template then poisons teardown, so deleting the provider that template points at is refused 409 where AWS answers 200. Five causes, all in the workload-identity-template handler family. This is ONE issue with FIVE causes; all five must be closed before submitting.

--- Cause 1 of 5: CreateWorkloadIdentityTemplate accepts a PathPattern AWS rejects (fixture iam-workload-identity-template-path-pattern-rules, step task#2; cluster also at task#3) ---
AWS: CreateWorkloadIdentityTemplate validates PathPattern and refuses a malformed one with HTTP 400. Smithy (services/service-com-amazonaws-iam-awsidentitymanagementv20100508): CreateWorkloadIdentityTemplate input member PathPattern -> WorkloadIdentityTemplatePathPatternType, @length 3..16384, @pattern ^(?=.*\{)(?:\{[A-Za-z0-9:/._-]+\}|(?!\.{1,2}(?:/|$))[A-Za-z0-9._-]+)(?:/(?:\{[A-Za-z0-9:/._-]+\}|(?!\.{1,2}(?:/|$))[A-Za-z0-9._-]+))*$ - i.e. a relative pattern, no leading or trailing slash, no empty segment, at least one brace-enclosed placeholder, and every segment either one whole placeholder or a literal of alphanumerics/period/underscore/hyphen that is not '.' or '..'. Modelled errors include InvalidInputException (awsQueryError code 'InvalidInput', HTTP 400) and MalformedPolicyDocumentException (400). The recorded response shows AWS answering HTTP 400 with ErrorResponse.Error.Type 'Sender', Error.Code 'ValidationError', and Error.Message "The specified value for pathPattern is invalid. It must be a relative pattern with no leading or trailing slash and no empty segment. It must contain at least one condition-key placeholder enclosed in braces, and each segment must be either one whole placeholder or a literal containing only alphanumeric characters, periods (.), underscores (_), or hyphens (-). Literal segments must not be '.' or '..'." That whole sentence is fixed text for this error class - it names the member ('pathPattern') and otherwise interpolates nothing from the request.
Emulator: answers HTTP 200 and creates the template; no ErrorResponse is produced at all.
Why: the template is the thing that maps an attested workload onto a session path, so an unvalidated PathPattern means the emulator will mint role paths AWS would never have allowed. A client that relies on the API to reject bad patterns (a provisioning tool, a CDK/CloudFormation path, a test that asserts the refusal) sees success and carries a template AWS would not have created - and, per Cause 5, that phantom template then blocks the provider's deletion. Severity is driven by this cause: a write AWS refuses is accepted.
Fix: the CreateWorkloadIdentityTemplate handler's input validation - PathPattern must be checked against the modelled pattern and length before the template is stored, and the refusal must be serialized as a 400 ErrorResponse with Error.Type 'Sender', Error.Code 'ValidationError' and AWS's pathPattern sentence verbatim.
Traces: iam-workload-identity-template-path-pattern-rules#task#2 (cluster also covers task#3).

--- Cause 2 of 5: GetWorkloadIdentityTemplate's not-found message is emulator-authored and names an ARN instead of the template name (fixture iam-workload-identity-template-attestation-policy-get-and-delete, step task#15; cluster also at iam-workload-identity-template-lifecycle#task#8 and iam-workload-identity-template-path-pattern-rules#task#9) ---
AWS: GetWorkloadIdentityTemplate input WorkloadIdentityTemplateArn -> arnType (required, @length 20..2048); errors InvalidInputException (400), NoSuchEntityException (awsQueryError code 'NoSuchEntity', HTTP 404), ServiceFailureException (500). The recorded 404 carries Error.Message of the form "The Workload Identity Template with name <name> cannot be found." - fixed text "The Workload Identity Template with name " + the template's NAME taken from the requested ARN's resource part + " cannot be found."; in this recording the variable part is the probe template name.
Emulator: answers 404 (status is right) but with Error.Message "WorkloadIdentityTemplate not found for arn arn:aws:iam::<account>:workload-identity-template/<name>" - different fixed text, the unspaced type token 'WorkloadIdentityTemplate', the whole ARN instead of the name, and no terminating period.
Why: an error message is part of the contract. Clients and operators match on AWS's sentence to distinguish a missing template from an invalid ARN or an authorization failure; a differently worded message breaks that matching and leaks the emulator's internal identifier form into the client's logs. The ARN's account id is also environment-specific, so the emulator's message is not even stable across environments while AWS's name-based sentence is.
Fix: the GetWorkloadIdentityTemplate handler's NoSuchEntity error path - it must word the message as AWS does, with the template name (derived from the request's ARN) as the only interpolated value.
Traces: iam-workload-identity-template-attestation-policy-get-and-delete#task#15 (cluster also covers iam-workload-identity-template-lifecycle#task#8 and iam-workload-identity-template-path-pattern-rules#task#9).

--- Cause 3 of 5: CreateWorkloadIdentityTemplate's duplicate-name refusal uses the emulator's type token instead of AWS's phrase (fixture iam-workload-identity-template-lifecycle, step task#6) ---
AWS: CreateWorkloadIdentityTemplate error EntityAlreadyExistsException (awsQueryError code 'EntityAlreadyExists', HTTP 409). The recorded 409 carries Error.Message of the form "Workload Identity Template with name <name> already exists." - fixed text "Workload Identity Template with name " + the Name from the request + " already exists."
Emulator: answers 409 with "WorkloadIdentityTemplate with name <name> already exists." - the resource is spelled as the unspaced API type token rather than AWS's three-word phrase.
Why: same as Cause 2 - the message text is a requirement, and a client or operator matching AWS's wording to recognise a name collision does not match. It is also the same wording defect already filed for the PROVIDER side of this surface (20261220T162013Z-iam-createworkloadidentityprovider-duplicate-trust-domain-refusal-says-provider.md and 20261221T052246Z-iam-workload-identity-provider-refusals-carry-emulator-wording.md); neither of those covers the TEMPLATE operations, and this cluster reports owned_by [].
Fix: the CreateWorkloadIdentityTemplate handler's EntityAlreadyExists error path - AWS's fixed text with the requested Name as the only interpolated value.
Traces: iam-workload-identity-template-lifecycle#task#6.

--- Cause 4 of 5: DeleteWorkloadIdentityTemplate's not-found message is emulator-authored and names an ARN instead of the template name (fixture iam-workload-identity-template-lifecycle, step task#10) ---
AWS: DeleteWorkloadIdentityTemplate input WorkloadIdentityTemplateArn -> arnType (required); errors ConcurrentModificationException (409), InvalidInputException (400), NoSuchEntityException ('NoSuchEntity', 404), ServiceFailureException (500). The recorded 404 carries the same sentence form as Cause 2: "The Workload Identity Template with name <name> cannot be found."
Emulator: answers 404 with "WorkloadIdentityTemplate not found for arn arn:aws:iam::<account>:workload-identity-template/<name>".
Why: as Cause 2. This is a separate handler from GetWorkloadIdentityTemplate (separate operation, separate error path) and diverges identically, so fixing only the Get path leaves the Delete path wrong - a client that deletes idempotently and matches AWS's sentence to treat an already-deleted template as success still fails here.
Fix: the DeleteWorkloadIdentityTemplate handler's NoSuchEntity error path.
Traces: iam-workload-identity-template-lifecycle#task#10.

--- Cause 5 of 5: DeleteWorkloadIdentityProvider is refused 409 where AWS answers 200 (fixture iam-workload-identity-template-path-pattern-rules, step teardown#11) ---
AWS: DeleteWorkloadIdentityProvider input WorkloadIdentityProviderArn -> arnType (required); output DeletionTaskId -> DeletionTaskIdType (@length 1..1000). It answers 200 with a DeletionTaskId when the provider can be deleted, and DeleteConflictException (awsQueryError code 'DeleteConflict', HTTP 409) only when the provider still has dependents. The recording shows AWS answering 200 for this teardown delete.
Emulator: answers HTTP 409 and the provider is not deleted.
Why: teardown cannot complete, so the fixture leaves a provider behind and any subsequent run that reuses the name collides. Hypothesis: this is the downstream consequence of Cause 1 - the emulator accepted the two templates AWS refused at task#2/task#3, those phantom templates still reference the provider, and the delete-conflict check therefore fires. A client whose provisioning tool tears down a provider after removing its templates is told the provider is still in use when AWS deletes it, and has no way to find the blocking dependent because AWS never created it. Verify this cause by replaying teardown#11 after Cause 1 is fixed; if 409 persists with no dependents present, the DeleteWorkloadIdentityProvider dependency check itself is wrong.
Fix: primarily the CreateWorkloadIdentityTemplate validation of Cause 1 (stop creating the dependents AWS refuses); secondarily the DeleteWorkloadIdentityProvider handler's dependency/DeleteConflict check, which must only refuse when a dependent AWS would also see exists.
Traces: iam-workload-identity-template-path-pattern-rules#teardown#11.

All five clusters report owned_by [] and stub_path "". The open workload-identity issues on file (20261221T045001Z-iam-workload-identity-provider-reads-diverge-createworkloadidentityprovider-omits.md, 20261221T052246Z-iam-workload-identity-provider-refusals-carry-emulator-wording.md, 20261221T052246Z-iam-workload-identity-provider-representation-diverges-tags-description.md, 20261221T000250Z-iam-getworkloadidentityprovider-s-nosuchentity-message-for-a-deleted.md, 20261220T162013Z-iam-createworkloadidentityprovider-duplicate-trust-domain-refusal-says-provider.md) all concern the PROVIDER operations and carry the provider fixtures' replay keys; none covers CreateWorkloadIdentityTemplate / GetWorkloadIdentityTemplate / DeleteWorkloadIdentityTemplate or the teardown provider delete reported here.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout. Service iam. All five clusters: verdict mismatch, stub_path "", owned_by [].

Cause 1 - fixture iam-workload-identity-template-path-pattern-rules, step task#2 (affected_count 2: task#2, task#3), CreateWorkloadIdentityTemplate, expected 400 / actual 200:
  status: expected 400, got 200
  $.ErrorResponse: missing. Expected {'Error': {'Type': 'Sender', 'Code': 'ValidationError', 'Message': "The specified value for pathPattern is invalid. It must be a relative pattern with no leading or trailing slash and no empty segment. It must contain at least one condition-key placeholder enclosed in braces, and each segment must be either one whole placeholder or a literal containing only alphanumeric characters, periods (.), underscores (_), or hyphens (-). Literal segments must not be '.' or '..'."}, 'RequestId': '<shaped-not-asserted>'}; got None.
  (RequestId is explicitly shaped-not-asserted, so no per-run value is being compared.)

Cause 2 - fixture iam-workload-identity-template-attestation-policy-get-and-delete, step task#15 (affected_count 3: also iam-workload-identity-template-lifecycle#task#8, iam-workload-identity-template-path-pattern-rules#task#9), GetWorkloadIdentityTemplate, expected 404 / actual 404:
  $.ErrorResponse.Error.Message: expected 'The Workload Identity Template with name sim2real-probe-iam-wita-e4ddbc13 cannot be found.', got 'WorkloadIdentityTemplate not found for arn arn:aws:iam::000000000000:workload-identity-template/sim2real-probe-iam-wita-e4ddbc13'
  Fixed text: 'The Workload Identity Template with name ' ... ' cannot be found.' Variable part: the template name from the requested ARN (here the probe name).

Cause 3 - fixture iam-workload-identity-template-lifecycle, step task#6, CreateWorkloadIdentityTemplate, expected 409 / actual 409:
  $.ErrorResponse.Error.Message: expected 'Workload Identity Template with name sim2real-probe-iam-wit-fd3a0842 already exists.', got 'WorkloadIdentityTemplate with name sim2real-probe-iam-wit-fd3a0842 already exists.'
  Fixed text: 'Workload Identity Template with name ' ... ' already exists.' Variable part: the request's Name.

Cause 4 - fixture iam-workload-identity-template-lifecycle, step task#10, DeleteWorkloadIdentityTemplate, expected 404 / actual 404:
  $.ErrorResponse.Error.Message: expected 'The Workload Identity Template with name sim2real-probe-iam-wit-fd3a0842 cannot be found.', got 'WorkloadIdentityTemplate not found for arn arn:aws:iam::000000000000:workload-identity-template/sim2real-probe-iam-wit-fd3a0842'

Cause 5 - fixture iam-workload-identity-template-path-pattern-rules, step teardown#11, DeleteWorkloadIdentityProvider, expected 200 / actual 409:
  status: expected 200, got 409 (divergence key: service=iam|DeleteWorkloadIdentityProvider|status=200->409|keys=status)

The probe names (sim2real-probe-iam-wit*/wita*) are the names the fixture itself sent, so they are request values that fill the message template, not requirements; the requirement is the surrounding fixed text and the use of the NAME rather than the ARN. The account id 000000000000 in the emulator's messages is environment-specific, which is a further reason AWS's name-based sentence is the contract.

## Steps to Reproduce
1. Clone the repository and boot the emulator built from this checkout.
2. Replay the wire corpus for trace set simparity-wire-aws-v1.
3. Cause 1: replay fixture iam-workload-identity-template-path-pattern-rules to step task#2 (and task#3). Each sends CreateWorkloadIdentityTemplate with a PathPattern that violates the modelled pattern (leading/trailing slash, empty segment, no brace placeholder, or a '.'/'..' literal segment). AWS answers 400 with Error.Code 'ValidationError' and the pathPattern sentence; the emulator answers 200 and creates the template.
4. Cause 2: replay fixture iam-workload-identity-template-attestation-policy-get-and-delete to step task#15 (or iam-workload-identity-template-lifecycle#task#8, or iam-workload-identity-template-path-pattern-rules#task#9) - GetWorkloadIdentityTemplate on a deleted/absent template ARN. The status is 404 as expected; compare $.ErrorResponse.Error.Message against AWS's 'The Workload Identity Template with name <name> cannot be found.'
5. Cause 3: replay fixture iam-workload-identity-template-lifecycle to step task#6 - CreateWorkloadIdentityTemplate with a name that already exists. Status 409 as expected; compare Error.Message against AWS's 'Workload Identity Template with name <name> already exists.'
6. Cause 4: same fixture, step task#10 - DeleteWorkloadIdentityTemplate on an already-deleted template. Status 404 as expected; compare Error.Message against the same sentence as step 4.
7. Cause 5: replay fixture iam-workload-identity-template-path-pattern-rules through to teardown#11 - DeleteWorkloadIdentityProvider answers HTTP 409 instead of AWS's 200 with a DeletionTaskId, leaving the provider undeleted. Re-check this step after Cause 1 is fixed, since the templates accepted at task#2/task#3 are the likely blocking dependents.
