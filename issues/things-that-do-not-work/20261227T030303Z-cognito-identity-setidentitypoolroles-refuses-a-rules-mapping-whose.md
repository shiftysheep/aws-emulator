Issue-Source: trace-sweep-divergence
Issue-Trace: cogid-role-mapping-rule-value-length-edges
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cogid-role-mapping-rule-value-length-edges cogid-set-identity-pool-roles-rule-role-arn-length-bounds
Issue-Shape-Id: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Key: cognito-identity|SetIdentityPoolRoles|2xx->4xx|$
Issue-Key: cognito-identity|SetIdentityPoolRoles|2xx->4xx|status
Issue-Key: cognito-identity|GetIdentityPoolRoles|2xx->2xx|$.RoleMappings
Issue-Finder-Service: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Commit: b639d2334a77ad6cb36cc586da541c6b0b07d0e3

# cognito-identity: SetIdentityPoolRoles refuses a Rules mapping whose RoleARN carries no account id, so the role mapping is never stored and GetIdentityPoolRoles omits it

> _Note: this issue was identified against the code base at commit `b639d2334a77ad6cb36cc586da541c6b0b07d0e3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetIdentityPoolRoles

## Description
ONE root cause in the cognito-identity SetIdentityPoolRoles write path, observed as TWO divergence clusters in this replay (the write that is wrongly refused, and the read that consequently reports no mappings). BOTH clusters must be re-replayed to confirm a fix — they are named in Issue-Trace-Ids. Neither cluster was marked ALREADY FILED, blocked by a stub, or OWNED by an open issue in the replay report.

=== Cause 1 of 2 (the root cause): SetIdentityPoolRoles rejects a RoleMappings rule whose RoleARN names no account, with NotAuthorizedException, where AWS accepts the call ===
AWS: Smithy (com.amazonaws.cognitoidentity) — SetIdentityPoolRoles input RoleMappings (RoleMappingMap, @length 0..10) -> RoleMapping{Type, AmbiguousRoleResolution, RulesConfiguration} -> RulesConfigurationType.Rules (MappingRulesList, @length 1..400) -> MappingRule{Claim (ClaimName, @length 1..64, @pattern ^[\p{L}\p{M}\p{S}\p{N}\p{P}]+$), MatchType, Value (ClaimValue, @length 1..128), RoleARN (ARNString, @length 20..2048)}. ARNString declares a LENGTH BOUND AND NOTHING ELSE — no @pattern, no account-id requirement, and the model states no existence or assumability requirement for a rule's RoleARN. Beyond that the behavior is recorded behavior only: both recordings exercise the edges of those bounds (a 128-character Claim Value; a RoleARN at the low end of the 20..2048 bound, which can only be spelled with an empty account field, e.g. arn:aws:iam:::role/<role-name>), and AWS answers the SetIdentityPoolRoles call HTTP 200 with an empty body {} — i.e. a rule RoleARN that satisfies ARNString's @length is stored even though it names no account and no existing IAM role. The requirement is therefore: a RoleMappings rule whose RoleARN satisfies the modeled @length 20..2048 is ACCEPTED and STORED; validation of a rule's RoleARN is length validation, not role resolution.
Emulator: the call is refused with HTTP 400 and body {"__type": "NotAuthorizedException", "message": "Access to Role '<roleArn>' is forbidden."} — the fixed text is "Access to Role '" ... "' is forbidden." and the only variable part is the RoleARN taken verbatim from the request (the recorded run shows arn:aws:iam:::role/sim2real-division-reader, which is one run's value filling that template, not part of it). The refusal comes from crate::ops::set_identity_pool_roles::refused_pass_role, which asks crate::state::passed_role_refusal of EVERY rule's role_arn exactly as it asks it of the two entries of the Roles map, and that helper classifies an IAM ARN with an empty account field as PassedRoleRefusal::NotARole. Secondary defect in the same refusal, visible in the same step: even where this service does raise NotAuthorizedException, the model declares it @httpError 403, but the emulator serialized it with HTTP status 400. So the status, code and message are all wrong for this request: expected 200 / no error, got 400 / NotAuthorizedException / "Access to Role '...' is forbidden."
Why: a client cannot configure Rules-based role mapping with any rule RoleARN that does not spell out an account id — the pool's whole role configuration write is refused, so provisioning fails outright. Because SetIdentityPoolRoles REPLACES a pool's configuration and every refusal is decided before anything is written, the pool is left with its previous configuration and the caller's intended mapping silently does not exist. A client that treats 2xx as "configured" and retries the 400 gets stuck; a client that inspects the status/code sees an authorization failure (403-class, operator must fix a trust policy) for what AWS treats as a perfectly valid parameter.
Fix: the SetIdentityPoolRoles handler's validation component — the per-rule RoleARN check in validated_role_mappings/refused_pass_role must apply the modeled ARNString @length bound to a MappingRule.RoleARN instead of reusing the passed-role (account/assumability) classification that belongs to the Roles map. If any NotAuthorizedException survives in this operation, its serializer must answer the modeled 403, not 400.
Traces: cogid-role-mapping-rule-value-length-edges#task#4, cogid-set-identity-pool-roles-rule-role-arn-length-bounds#task#4. Code read while diagnosing: services/service-com-amazonaws-cognitoidentity-awscognitoidentityservice/src/ops/set_identity_pool_roles.rs lines 472-514 (per-rule refused_pass_role) and 500-514 (the NotARole -> NotAuthorizedException mapping).

=== Cause 2 of 2 (the downstream surface of the same defect): GetIdentityPoolRoles reports no RoleMappings member at all for a pool whose Rules mapping AWS stored ===
AWS: Smithy — GetIdentityPoolRoles output carries IdentityPoolId, Roles (RolesMap, @length 0..2) and RoleMappings (RoleMappingMap, @length 0..10); the operation reports back the configuration the last SetIdentityPoolRoles call stored. The recordings read the pool back immediately after the write and AWS answers HTTP 200 with RoleMappings present, keyed by the provider name (cognito-idp.<region>.amazonaws.com/<userPoolId>:<appClientId>) and carrying {Type: "Rules", AmbiguousRoleResolution: "Deny", RulesConfiguration: {Rules: [{Claim, MatchType, Value, RoleARN}]}} — the key, the claim, the match type, the claim value and the role ARN all taken from the preceding request, never from one recording's literals.
Emulator: the read answers HTTP 200 but the RoleMappings member is ABSENT (null) — no mapping is reported for the pool. This is the read-back of Cause 1: the write was refused before store.identity_pool_roles was updated, so nothing was stored for the provider, and GetIdentityPoolRoles correctly reports what the store holds (services/.../src/ops/get_identity_pool_roles.rs lines 230-243 reports configured.role_mappings as-is, dropping only a genuinely empty map). Fixing Cause 1 is expected to close this cluster; it is listed separately because it is a distinct divergence cluster with its own replay key and MUST be re-replayed, not assumed.
Why: a client that provisions a pool and then verifies its role mapping (a deploy-time read-back, drift detection, or any flow that resolves a role from the mapping) sees a pool with no mapping configured, so Rules-based role selection cannot be verified or relied upon even after a write the client believed succeeded.
Fix: no separate fix expected — the SetIdentityPoolRoles validation component named in Cause 1. Confirm by re-replaying both bindings below.
Traces: cogid-role-mapping-rule-value-length-edges#task#5 (and #task#8), cogid-set-identity-pool-roles-rule-role-arn-length-bounds#task#5 (and #task#7).

Related but NOT covering: open issue 20261028T221339Z-cognito-identity-3-net-new-getcredentialsforidentity-root-causes.md discusses Rules role mapping EVALUATION during GetCredentialsForIdentity (AmbiguousRoleResolution=Deny answering the wrong error). It is a behavioral issue about a different operation, carries none of these fixture/step replay keys, and the replay report marked neither of these clusters OWNED.

## Evidence
Cause 1 — SetIdentityPoolRoles (fixture cogid-role-mapping-rule-value-length-edges, step task#4; also cogid-set-identity-pool-roles-rule-role-arn-length-bounds, step task#4):
  Expected: HTTP 200, body {}
  Actual:   HTTP 400, body {"__type": "NotAuthorizedException", "message": "Access to Role 'arn:aws:iam:::role/sim2real-division-reader' is forbidden."}
  Replay detail: status: expected 200, got 400 / $: value_mismatch (expected {}, got {'__type': 'NotAuthorizedException', 'message': "Access to Role 'arn:aws:iam:::role/sim2real-division-reader' is forbidden."})
  Message anatomy: fixed text "Access to Role '" + "' is forbidden."; variable part = the RoleARN echoed from the request. Modeled status for NotAuthorizedException is 403, and the emulator sent 400 — so even the refusal's status is wrong; the correct answer here is no refusal at all.
  Modeled constraint relied on: MappingRule.RoleARN -> ARNString, @length min 20 max 2048, no @pattern.

Cause 2 — GetIdentityPoolRoles (fixture cogid-role-mapping-rule-value-length-edges, steps task#5 and task#8; cogid-set-identity-pool-roles-rule-role-arn-length-bounds, steps task#5 and task#7):
  Expected: HTTP 200 with $.RoleMappings present, keyed by the provider name the write used, e.g. {'<cognito-idp provider:clientId>': {'AmbiguousRoleResolution': 'Deny', 'RulesConfiguration': {'Rules': [{'Claim': '<claim>', 'MatchType': 'StartsWith', 'RoleARN': '<rule role arn>', 'Value': '<128-char claim value>'}]}, 'Type': 'Rules'}}
  Actual:   HTTP 200 with $.RoleMappings missing (None)
  Replay detail: $.RoleMappings: missing (expected {...}, got None)

## Steps to Reproduce
1. CreateIdentityPool with a CognitoIdentityProvider (ProviderName cognito-idp.<region>.amazonaws.com/<userPoolId>, ClientId <appClientId>).
2. Call SetIdentityPoolRoles for that pool with Roles{authenticated: <role arn>} and RoleMappings keyed by '<providerName>:<clientId>' carrying {Type: 'Rules', AmbiguousRoleResolution: 'Deny', RulesConfiguration: {Rules: [{Claim: 'custom:division', MatchType: 'StartsWith', Value: <a 128-character value, the ClaimValue @length max>, RoleARN: an ARN at the low end of ARNString's @length 20..2048, i.e. one with an empty account field such as arn:aws:iam:::role/<role-name>}]}}.
   Expected: HTTP 200 with an empty body. Observed: HTTP 400 NotAuthorizedException "Access to Role '<roleArn>' is forbidden."
3. Call GetIdentityPoolRoles for the same pool.
   Expected: HTTP 200 whose RoleMappings reports back exactly the mapping sent in step 2. Observed: HTTP 200 with RoleMappings absent.
4. Re-replay both fixtures to confirm a fix: cogid-role-mapping-rule-value-length-edges (task#4, task#5, task#8) and cogid-set-identity-pool-roles-rule-role-arn-length-bounds (task#4, task#5, task#7).
