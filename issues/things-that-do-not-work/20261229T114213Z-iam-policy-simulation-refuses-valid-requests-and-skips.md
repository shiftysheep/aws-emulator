Issue-Source: trace-sweep-divergence
Issue-Trace: iam-simulate-custom-policy-resource-handling-option-length
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-simulate-custom-policy-resource-handling-option-length iam-simulate-custom-policy-scp-document-length simulate-custom-policy-boundary-document-character-range iam-simulate-principal-policy-exclusion-inline-name-pattern
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|SimulateCustomPolicy|2xx->4xx|$.SimulateCustomPolicyResponse
Issue-Key: iam|SimulateCustomPolicy|2xx->4xx|status
Issue-Key: iam|SimulateCustomPolicy|4xx->2xx|$.ErrorResponse
Issue-Key: iam|SimulateCustomPolicy|4xx->2xx|status
Issue-Key: iam|SimulatePrincipalPolicy|2xx->4xx|$.SimulatePrincipalPolicyResponse
Issue-Key: iam|SimulatePrincipalPolicy|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 1153b5df512c3c95c5b10cc883246fcd85e2148a

# IAM policy simulation refuses valid requests and skips the SCP size limit

> _Note: this issue was identified against the code base at commit `1153b5df512c3c95c5b10cc883246fcd85e2148a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SimulateCustomPolicy

## Description
Three net-new causes in the policy simulator's request handling: it refuses simulations AWS evaluates, and it evaluates one AWS refuses. (The open issue 20261224T090000Z-iam-policy-evaluation-causes-still-open covers evaluation SEMANTICS — organization membership and account-root legs — not the request-admission defects below, which it does not name.)

Cause 1 of 3 — SimulateCustomPolicy rejects a ResourceHandlingOption that is within bounds.
AWS: Smithy: SimulateCustomPolicy.ResourceHandlingOption targets ResourceHandlingOptionType, a string with @length min 1 max 64 and no pattern; the operation models InvalidInputException (InvalidInput, 400) only for inputs that violate a constraint. The recording shows AWS evaluating the simulation and returning 200 with SimulateCustomPolicyResult: IsTruncated false and one EvaluationResults member carrying EvalActionName, EvalResourceName, EvalDecision and the MatchedStatements with SourcePolicyId "PolicyInputList.1", SourcePolicyType "IAM Policy" and the Start/End Position line+column of the matching statement.
Emulator: 400 with no SimulateCustomPolicyResponse body.
Why: a legitimate simulation is refused, so the whole purpose of the call — getting an allow/deny decision before granting access — is unavailable for any caller that sets ResourceHandlingOption at all. The caller has no way to know the value was in fact acceptable.
Fix: SimulateCustomPolicy's input validation — the ResourceHandlingOption check must enforce only the 1..64 length bound, not an undeclared value set or a narrower bound.
Traces: iam-simulate-custom-policy-resource-handling-option-length#task#3.

Cause 2 of 3 — SimulateCustomPolicy does not enforce the per-SCP size limit.
AWS: Smithy: OrderedOrganizationPolicyInputList is bounded 0..7 and its service-control-policy documents are additionally capped by the service at 10240 characters. The recording shows AWS refusing an over-size SCP with 400, Error.Type Sender, Error.Code "InvalidInput" and the message "Service control policy at organization <organization index>, policy <policy index> exceeds the maximum size of <limit> characters." — fixed text "Service control policy at organization ", ", policy ", " exceeds the maximum size of ", " characters.", with the 1-based position of the offending document inside OrderedOrganizationPolicyInputList and the service limit as the variable parts.
Emulator: 200 — the simulation runs with an SCP AWS would never evaluate.
Why: the emulator reports an allow/deny decision derived from input AWS rejects, so a caller validating its organization policy set against the service limit is told its oversized policy is fine. Note the contrast with cause 1: the simulator enforces a bound that does not exist and skips one that does.
Fix: SimulateCustomPolicy's validation of OrderedOrganizationPolicyInputList — add the 10240-character per-SCP cap and the positional InvalidInput refusal.
Traces: iam-simulate-custom-policy-scp-document-length#task#3 (also simulate-custom-policy-boundary-document-character-range#task#3).

Cause 3 of 3 — SimulatePrincipalPolicy rejects a request carrying a PolicyExclusionList entry.
AWS: Smithy: SimulatePrincipalPolicy.PolicyExclusionList targets PolicyExclusionsListType with @length 0..256; the operation models InvalidInputException (InvalidInput, 400) and NoSuchEntityException (404). The recording shows AWS accepting the request and returning 200 with SimulatePrincipalPolicyResult: IsTruncated false and an EvaluationResults member carrying OrganizationsDecisionDetail.AllowedByOrganizations, EvalActionName, EvalResourceName, EvalDecision and MatchedStatements whose SourcePolicyId is the "<entity-type>_<entity-name>_<policy-name>" identifier of the matched inline policy.
Emulator: 400 with no SimulatePrincipalPolicyResponse body.
Why: excluding a named inline policy is how a caller asks "what would access look like without this policy"; refusing the request makes that question unanswerable, and because the refusal is a 400 the caller reads it as its own input being malformed.
Fix: SimulatePrincipalPolicy's input validation and exclusion handling — accept PolicyExclusionList entries whose inline-policy name is within the modeled constraints and apply them during evaluation.
Traces: iam-simulate-principal-policy-exclusion-inline-name-pattern#task#4.

## Evidence
Cause 1 — SimulateCustomPolicy: status expected 200, got 400; $.SimulateCustomPolicyResponse expected {SimulateCustomPolicyResult: {IsTruncated: 'false', EvaluationResults: {member: {MatchedStatements: {member: {EndPosition: {Line, Column}, SourcePolicyId: 'PolicyInputList.1', SourcePolicyType: 'IAM Policy', StartPosition: {Line, Column}}}, MissingContextValues: '', EvalResourceName: '*', EvalActionName: <action>, EvalDecision: 'allowed'}}}, ResponseMetadata: {RequestId}}, got None.
Cause 2 — SimulateCustomPolicy: status expected 400, got 200; $.ErrorResponse expected {Error: {Type: 'Sender', Code: 'InvalidInput', Message: 'Service control policy at organization <n>, policy <m> exceeds the maximum size of 10240 characters.'}}, got None.
Cause 3 — SimulatePrincipalPolicy: status expected 200, got 400; $.SimulatePrincipalPolicyResponse expected {SimulatePrincipalPolicyResult: {IsTruncated: 'false', EvaluationResults: {member: {OrganizationsDecisionDetail: {AllowedByOrganizations: 'true'}, MatchedStatements: {member: {EndPosition, SourcePolicyId: '<entity-type>_<entity-name>_<policy-name>', SourcePolicyType: 'IAM Policy', StartPosition}}, MissingContextValues: '', EvalResourceName: '*', EvalActionName: <action>, EvalDecision: 'allowed'}}}, ResponseMetadata: {RequestId}}, got None.

## Steps to Reproduce
1. iam-simulate-custom-policy-resource-handling-option-length step task#3 — SimulateCustomPolicy with a ResourceHandlingOption inside the 1..64 length bound; expect 200 with an evaluation result, observe 400.
2. iam-simulate-custom-policy-scp-document-length step task#3 — SimulateCustomPolicy with an OrderedOrganizationPolicyInputList whose service-control policy exceeds 10240 characters; expect 400 InvalidInput, observe 200.
3. iam-simulate-principal-policy-exclusion-inline-name-pattern step task#4 — SimulatePrincipalPolicy with a PolicyExclusionList naming an inline policy of the principal; expect 200 with an evaluation result, observe 400.
