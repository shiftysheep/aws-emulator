Issue-Source: trace-sweep-divergence
Issue-Trace: grafana-create-workspace-kms-key-id-pattern-rejected
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: grafana-create-workspace-kms-key-id-pattern-rejected grafana-create-workspace-organization-role-name-length-rejected grafana-create-workspace-tag-key-length-rejected grafana-create-workspace-tag-value-length-rejected grafana-disassociate-license-unknown-license-type-rejected
Issue-Shape-Id: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Key: grafana|CreateWorkspace|4xx->2xx|$.message
Issue-Key: grafana|CreateWorkspace|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: grafana|CreateWorkspace|4xx->2xx|status
Issue-Key: grafana|CreateWorkspace|4xx->4xx|$.message
Issue-Key: grafana|CreateWorkspace|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: grafana|DisassociateLicense|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Trace-Services: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Commit: bf92dc84ee211a6b2678c354deb979d100c41c9d

# grafana CreateWorkspace and DisassociateLicense accept or misword refusals of invalid input

> _Note: this issue was identified against the code base at commit `bf92dc84ee211a6b2678c354deb979d100c41c9d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkspace

## Description
Four distinct root causes found by replaying the wire fixture corpus (simparity-wire-aws-v1) against the grafana emulator. They are independent and each needs its own fix; close all four before submitting. The shared fault is that grafana's request validation is not the one AWS applies: a request AWS refuses before touching state is either accepted outright, or refused with a message belonging to a different error class.

--- Cause 1 of 4: CreateWorkspace accepts requests AWS refuses with HTTP 400, creating a workspace instead. Fixture grafana-create-workspace-kms-key-id-pattern-rejected, step task#1 (cluster also covers grafana-create-workspace-organization-role-name-length-rejected#task#1, grafana-create-workspace-tag-key-length-rejected#task#1 and grafana-create-workspace-tag-value-length-rejected#task#1 — the same expected-400 / got-202 transition).
AWS: Smithy — CreateWorkspace has @http code 202, models ValidationException (httpError 400), and constrains kmsKeyId to KmsKeyId (@length 1..2048, @pattern ^[a-zA-Z0-9:/_-]+$), organizationRoleName to OrganizationRoleName (@length 1..2048), and tags to TagMap (@length max 50, key TagKey @length 1..128, value TagValue @length 0..256). Recorded behavior: such a request never reaches 202 — the response is HTTP 400 with a JSON body carrying a `message` member and an `x-amzn-errortype` header naming the error shape, and no workspace is created. For the representative (a kmsKeyId naming a KMS alias that does not exist in the account) the message is 'KMS key <kmsKeyId> not found': the fixed text is 'KMS key ' and ' not found', and the variable part is the kmsKeyId value taken verbatim from the request (in the recording an `alias/<name>` form). The other three cluster members are CreateWorkspace requests whose organizationRoleName, tag key or tag value violates the modeled @length bound, and AWS likewise answers 400 rather than 202.
Emulator: the call is ACCEPTED — HTTP 202, with no `message` member and no `x-amzn-errortype` header at all (replay: 'status: expected 400, got 202; $.message: missing; $headers.x-amzn-errortype: missing'). The kmsKeyId is never resolved against the KMS key/alias store, and the @length constraints on organizationRoleName and on TagMap keys/values are not enforced on this path.
Why: a client that passes an unresolvable CMK or an over-long tag/role name is told its workspace is CREATING. The workspace then either exists un-encrypted by the key the caller asked for or carries data AWS would never have stored, and the caller's error handling — which keys on the 400 to fix the parameter and retry — never runs. On a real account the same code gets a 400; here it gets a billable resource.
Fix: CreateWorkspace's validation (run before the handler mutates state) must resolve kmsKeyId against the account's KMS keys/aliases and enforce the modeled @length bounds on organizationRoleName and on TagMap keys and values, raising the 400 ValidationException with the service's message and the x-amzn-errortype header instead of creating the workspace.
Traces: grafana-create-workspace-kms-key-id-pattern-rejected#task#1, grafana-create-workspace-organization-role-name-length-rejected#task#1, grafana-create-workspace-tag-key-length-rejected#task#1, grafana-create-workspace-tag-value-length-rejected#task#1.

--- Cause 2 of 4: the over-long tag KEY refusal is worded in the emulator's own prose instead of AWS's constraint sentence, and names a different error shape. Fixture grafana-create-workspace-tag-key-length-rejected, step task#2.
AWS: Smithy — TagMap's key targets TagKey with @length min 1 max 128; ValidationException is modeled at httpError 400. Recorded behavior: a tag key longer than 128 characters is refused with HTTP 400 and the framework constraint sentence "1 validation error detected: Value '{<key>=<value>}' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]". The fixed text is '1 validation error detected: Value ' / " at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]", including the member path 'addedTags' and both bounds; the variable part is the rejected map rendered as '{key=value}' from the request's tags.
Emulator: status 400 is right, but the message is the emulator's own sentence 'tag key "<key>" is 129 characters long; a tag key is 1 to 128 characters' and the x-amzn-errortype header is 'ValidationException' where the recording asserts a different shape for this class (replay verdict: shape_mismatch on $headers.x-amzn-errortype, value_mismatch on $.message).
Why: callers and conformance tooling parse this sentence to extract the offending member path ('addedTags') and the violated bound; a bespoke sentence breaks that parsing, and the differing errortype header makes error-shape-based branching in the SDKs pick the wrong error class.
Fix: CreateWorkspace's validation must emit the standard constraint-violation ValidationException for a TagMap key length breach — the 'N validation error detected: ... at <member> failed to satisfy constraint: ...' template with the modeled bounds — and serialize the error shape the recording names, rather than hand-written prose.
Traces: grafana-create-workspace-tag-key-length-rejected#task#2.

--- Cause 3 of 4: the over-long tag VALUE refusal falls through to the generic 'Invalid request body' instead of the constraint sentence. Fixture grafana-create-workspace-tag-value-length-rejected, step task#2.
AWS: Smithy — TagMap's value targets TagValue with @length min 0 max 256; ValidationException is modeled at httpError 400. Recorded behavior: a tag value longer than 256 characters is refused with HTTP 400 and "1 validation error detected: Value '{<key>=<value>}' at 'addedTags' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0]" — fixed text as above with 'Map value must satisfy constraint' and both bounds, variable part the rejected map rendered from the request's tags.
Emulator: status 400, but the message is the catch-all 'Invalid request body' — no member path, no constraint, no bound. The tag-value length is evidently not checked at all; the request is merely failing a generic body parse/validation step.
Why: the caller is told nothing about WHICH member or bound it violated, so it cannot repair the request; and because the same message is used for any malformed body, a client cannot distinguish an over-long tag value from a structurally broken request. Note the emulator checks the tag KEY bound (cause 2) with a bespoke message while not checking the VALUE bound at all, so the two halves of the same constraint diverge differently.
Why it is not cause 2: cause 2 is a wrong message for a check that happens; this is a missing check whose request is caught by a generic fallback.
Fix: CreateWorkspace's validation must enforce TagValue's @length bound and raise the same standard constraint-violation ValidationException template naming 'addedTags' and the 0..256 bounds, instead of letting the request reach the generic 'Invalid request body' path.
Traces: grafana-create-workspace-tag-value-length-rejected#task#2.

--- Cause 4 of 4: DisassociateLicense returns the generic enum-constraint sentence for a licenseType outside the enum instead of the service's own message. Fixture grafana-disassociate-license-unknown-license-type-rejected, step task#2.
AWS: Smithy — DisassociateLicense.licenseType is @required and @httpLabel targeting LicenseType, whose values are exactly [ENTERPRISE, ENTERPRISE_FREE_TRIAL]; ValidationException is modeled at httpError 400. Recorded behavior: a licenseType outside that set is refused with HTTP 400 and the message 'License type requested is invalid. Requested license type: <licenseType>' — the fixed text is 'License type requested is invalid. Requested license type: ' and the variable part is the licenseType value taken verbatim from the request's URI label.
Emulator: status 400 is right, but the message is the generic member-constraint sentence "1 validation error detected: Value '<licenseType>' at 'licenseType' failed to satisfy constraint: Member must satisfy enum value set: [ENTERPRISE, ENTERPRISE_FREE_TRIAL]" — another error class's wording, leaking a framework template where AWS speaks about the license tier.
Why: operators and clients match this message to tell an unsupported license tier apart from a malformed request; the generic sentence breaks that and reveals the modeled enum rather than the service's own vocabulary.
Fix: DisassociateLicense's handler/validation must emit the service-specific ValidationException message for an out-of-enum licenseType rather than falling through to the generic enum validator. (The open behavioral issue 20261230T010600Z-grafana-nine-control-plane-fidelity-defects-clienttoken-conflict describes this same wording defect as its cause 3, but it carries no replay key for this wire fixture, so this cause is filed here with the fixture/step binding a fixer needs to confirm the fix.)
Traces: grafana-disassociate-license-unknown-license-type-rejected#task#2.

## Evidence
Wire replay of simparity-wire-aws-v1 against the emulator: 13 fixtures replayed, 37 steps, 30 passed, 7 mismatched, score 81.1%. All 7 mismatched steps are grafana and cluster into the 4 causes above.

Cause 1 — grafana-create-workspace-kms-key-id-pattern-rejected#task#1 (CreateWorkspace), representative of a 4-member cluster (divergence_key service=grafana|CreateWorkspace|status=400->202|keys=$.message,$headers.x-amzn-errortype,status):
  expected: HTTP 400, body $.message = 'KMS key <kmsKeyId> not found' (recording: 'KMS key alias/sim2real-probe-grafana-nokey-66232db1 not found' — the alias is this run's probe name, not part of the requirement), header x-amzn-errortype present naming the error shape
  actual:   HTTP 202, $.message missing, x-amzn-errortype missing
  other cluster members, same transition: grafana-create-workspace-organization-role-name-length-rejected#task#1, grafana-create-workspace-tag-key-length-rejected#task#1, grafana-create-workspace-tag-value-length-rejected#task#1

Cause 2 — grafana-create-workspace-tag-key-length-rejected#task#2 (CreateWorkspace), status 400 both sides:
  expected $.message: "1 validation error detected: Value '{<tag-key>=<tag-value>}' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"
  actual   $.message: 'tag key "<tag-key>" is 129 characters long; a tag key is 1 to 128 characters'
  expected $headers.x-amzn-errortype: the shape the recording asserts; actual: 'ValidationException' (shape_mismatch)
  (the 129-character 'kkkk...' key is the probe's filler, not a requirement)

Cause 3 — grafana-create-workspace-tag-value-length-rejected#task#2 (CreateWorkspace), status 400 both sides:
  expected $.message: "1 validation error detected: Value '{<tag-key>=<tag-value>}' at 'addedTags' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0]"
  actual   $.message: 'Invalid request body'

Cause 4 — grafana-disassociate-license-unknown-license-type-rejected#task#2 (DisassociateLicense), status 400 both sides:
  expected $.message: 'License type requested is invalid. Requested license type: <licenseType>' (recording: licenseType 'PREMIUM')
  actual   $.message: "1 validation error detected: Value 'PREMIUM' at 'licenseType' failed to satisfy constraint: Member must satisfy enum value set: [ENTERPRISE, ENTERPRISE_FREE_TRIAL]"

## Steps to Reproduce
Boot the emulator with grafana registered and replay the wire corpus (replay_wire_corpus), or by hand:

Cause 1: POST /workspaces (CreateWorkspace) with accountAccessType=CURRENT_ACCOUNT, permissionType=CUSTOMER_MANAGED, authenticationProviders=[SAML], a workspaceRoleArn, and kmsKeyId='alias/<an alias that exists in no KMS key in the account>'. Expect HTTP 400 with $.message 'KMS key alias/<name> not found' and an x-amzn-errortype header; the emulator returns HTTP 202 with a CREATING workspace and no error body. Repeat with organizationRoleName longer than 2048 characters, with a tag key longer than 128 characters, and with a tag value longer than 256 characters — AWS answers 400 in each case, the emulator answers 202.

Cause 2: CreateWorkspace with tags={'<129-character key>': '<any value>'}. Expect 400 with "1 validation error detected: Value '{<key>=<value>}' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]" and the recorded errortype shape; the emulator returns 400 'tag key "..." is 129 characters long; a tag key is 1 to 128 characters' with x-amzn-errortype: ValidationException.

Cause 3: CreateWorkspace with tags={'team': '<257-character value>'}. Expect 400 with the 'Map value must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0]' sentence naming 'addedTags'; the emulator returns 400 'Invalid request body'.

Cause 4: DELETE /workspaces/{workspaceId}/licenses/PREMIUM (DisassociateLicense) with any workspaceId matching ^g-[0-9a-f]{10}$. Expect 400 'License type requested is invalid. Requested license type: PREMIUM'; the emulator returns 400 with the generic enum-constraint sentence.
