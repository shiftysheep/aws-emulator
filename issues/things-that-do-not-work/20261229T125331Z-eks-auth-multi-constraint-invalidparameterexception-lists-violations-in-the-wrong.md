Issue-Source: trace-sweep-divergence
Issue-Trace: eksauth-token-length-floor
Issue-Step: task#1
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: eksauth-token-length-floor
Issue-Shape-Id: com.amazonaws.eksauth#EKSAuthFrontend
Issue-Key: eks-auth|AssumeRoleForPodIdentity|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.eksauth#EKSAuthFrontend
Issue-Trace-Services: com.amazonaws.eksauth#EKSAuthFrontend
Issue-Commit: 2f9d51fd77ad9da5d9a60989d650554f85d8ba70

# Multi-constraint InvalidParameterException lists violations in the wrong order

> _Note: this issue was identified against the code base at commit `2f9d51fd77ad9da5d9a60989d650554f85d8ba70`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRoleForPodIdentity

## Description
Cause 1 of 1: when one input member fails SEVERAL modelled constraints at once, the aggregated "N validation errors detected" message emits the per-member violation clauses in the wrong relative order.

AWS: AssumeRoleForPodIdentity's `token` member (Smithy: AssumeRoleForPodIdentityRequest.token -> JwtToken, @required, @length min 1, @pattern "^[A-Za-z0-9-_=]+\\.[A-Za-z0-9-_=]+\\.[A-Za-z0-9-_=]+$", @sensitive; modelled error InvalidParameterException, httpError 400). A value that violates both the pattern and the length floor is refused by the framework's constraint layer, worded by the service as InvalidParameterException with HTTP 400. The ORDER of the clauses is not stated by the model, so: recorded behavior only — the recording shows the PATTERN violation emitted first and the LENGTH violation second. The message is a template: the fixed text is "<N> validation errors detected: ", the clause shell "Value at '<member>' failed to satisfy constraint: ", the phrases "Member must satisfy regular expression pattern: " and "Member must have length greater than or equal to ", and the "; " clause separator. Its variable parts come from the request and the model: <N> is the number of violations detected, <member> is the offending member's wire name (here `token`), the pattern is the member's @pattern source, and the length bound is the member's @length min. No value in the recording (the specific token, the specific count) is itself part of the requirement.

Emulator: returns the same HTTP 400 and the same InvalidParameterException code with the same two clauses, but with the clauses TRANSPOSED — length first, pattern second: "2 validation errors detected: Value at 'token' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'token' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9-_=]+\\.[A-Za-z0-9-_=]+\\.[A-Za-z0-9-_=]+", where AWS words it "2 validation errors detected: Value at 'token' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9-_=]+\\.[A-Za-z0-9-_=]+\\.[A-Za-z0-9-_=]+; Value at 'token' failed to satisfy constraint: Member must have length greater than or equal to 1". Only $.message diverges; status and error shape match.

Why: the aggregated validation message is part of the error contract. A client, test fixture or log assertion that matches on the message — or that reports only the first clause to an operator, which is the common case — surfaces the wrong primary reason for the refusal: it reports a token that is too short when the real defect is a value that is not a three-segment JWT at all. Pod Identity Agent operators debugging a malformed projected token are pointed at the wrong field property.

Fix: the shared constraint-violation aggregation that orders the per-member violation clauses before the service's InvalidParameterException wording serialises them — the ordering of multiple violations on a single member must put the pattern violation ahead of the length violation, not in constraint-evaluation order. Entry point is the framework refusal described in services/service-com-amazonaws-eksauth-eksauthfrontend/src/ops/assume_role_for_pod_identity.rs lines 57-59 ("the framework refuses it first, and `crate::service` words that refusal as this service's own `InvalidParameterException`"), so the fix is in that shared validation layer, not in the handler. The two open eks-auth issues (20261216T021618Z-eks-auth-assumeroleforpodidentity-wrong-behavior--r5, 20261228T061715Z-eks-auth-assumeroleforpodidentity-error-response--r4) concern association re-pointing and a missing-IAM-store error class respectively, and neither covers this message ordering.

Traces: eksauth-token-length-floor#task#1 (AssumeRoleForPodIdentity, verdict mismatch, expected 400 / actual 400, $.message value_mismatch).

## Evidence
Fixture eksauth-token-length-floor, step task#1, operation AssumeRoleForPodIdentity, service eks-auth.

Expected (recorded AWS) — HTTP 400, InvalidParameterException, $.message:
  "2 validation errors detected: Value at 'token' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9-_=]+\\.[A-Za-z0-9-_=]+\\.[A-Za-z0-9-_=]+; Value at 'token' failed to satisfy constraint: Member must have length greater than or equal to 1"

Actual (emulator) — HTTP 400, InvalidParameterException, $.message:
  "2 validation errors detected: Value at 'token' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'token' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9-_=]+\\.[A-Za-z0-9-_=]+\\.[A-Za-z0-9-_=]+"

Replay verdict: mismatch; divergence key service=eks-auth|AssumeRoleForPodIdentity|status=400->400|keys=$.message. Status (400) and error shape agree; the clause order inside the aggregated message does not.

Fixed vs variable parts of the message template: FIXED — "<N> validation errors detected: ", "Value at '<member>' failed to satisfy constraint: ", "Member must satisfy regular expression pattern: ", "Member must have length greater than or equal to ", the "; " separator, and the pattern-before-length ordering. VARIABLE — N (violation count), 'token' (the member name from the request), the regex (the member's @pattern), and 1 (the member's @length min).

Model grounding: smithy_query(operation=AssumeRoleForPodIdentity) on services/service-com-amazonaws-eksauth-eksauthfrontend/smithy-model/com-amazonaws-eksauth-eksauthfrontend.json — token: @required, length {min: 1}, pattern ^[A-Za-z0-9-_=]+\\.[A-Za-z0-9-_=]+\\.[A-Za-z0-9-_=]+$, sensitive; errors include InvalidParameterException (client, httpError 400).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture eksauth-token-length-floor, step task#1: POST /clusters/{clusterName}/assume-role-for-pod-identity with a `token` value that violates BOTH modelled constraints at once — i.e. an empty/zero-length value, which fails @length min 1 and also fails the three-segment JWT @pattern.
3. Observe the HTTP 400 InvalidParameterException body.
4. Compare $.message against the recorded response: the emulator emits the length clause first and the pattern clause second; AWS emits the pattern clause first and the length clause second. Status and error code match, only the clause order inside the aggregated "2 validation errors detected: ..." message differs.
