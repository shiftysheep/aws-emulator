Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-delete-domain-pattern-edges
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-delete-domain-pattern-edges cognito-idp-user-pool-domain-delete-notfound-error cognito-idp-user-pool-domain-errors cognito-idp-osc-dashboards-client-callback-diagnosis cognito-idp-session-tracking-requires-managed-login-domain cognito-idp-user-pool-domain-prefix-length-bound delete-user-pool-domain-prefix-character-set user-pool-domain-requires-managed-login-under-session-tracking
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|DeleteUserPoolDomain|4xx->4xx|$.message
Issue-Key: cognito-idp|DescribeUserPoolDomain|2xx->2xx|$.DomainDescription.CloudFrontDistribution
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 26f2be077f2ce40098b4adabb0d64c656f9d3cee

# cognito-idp: 2 net-new causes — the absent-domain DeleteUserPoolDomain refusal reuses the cross-pool sentence, and DescribeUserPoolDomain publishes an unserved CloudFrontDistribution host

> _Note: this issue was identified against the code base at commit `26f2be077f2ce40098b4adabb0d64c656f9d3cee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteUserPoolDomain

## Description
Two net-new root causes in the cognito-idp user-pool-domain surface, both grounded in divergence clusters of the simparity-wire-aws-v1 replay (score 97.3%, emulator up and serving: 3875/3982 steps passed). Neither cluster is marked stub-blocked or OWNED by an open issue in the replay report. A fixer must close BOTH causes before submitting; each cause names its own fixture and step.

=== Cause 1 of 2: DeleteUserPoolDomain refuses a (Domain, UserPoolId) pair that names no live domain with the cross-pool sentence instead of the absent-domain one ===

AWS: Smithy — DeleteUserPoolDomain{Domain: DomainType @required @length 1..63 @pattern ^[a-z0-9](?:[a-z0-9\-]{0,61}[a-z0-9])?$, UserPoolId: UserPoolIdType @required @length 1..55 @pattern ^[\w-]+_[0-9a-zA-Z]+$} -> {} (empty output); modeled errors ConcurrentModificationException(400), InvalidParameterException(400), NotAuthorizedException(403), OperationNotEnabledException(400), ResourceNotFoundException(404), InternalErrorException(500). The message text is recorded behavior only — the model gives InvalidParameterException a free-form `message` member and says nothing about its wording. The recording distinguishes TWO refusals of this operation that share HTTP 400 and the error code `InvalidParameterException`, by their message alone:
  * the pair resolves to NO live domain — the domain was already deleted, or the prefix never named a domain, or the prefix is well-formed but unallocated -> message `No such domain or user pool exists.`
  * the domain is live but attached to a DIFFERENT pool than the UserPoolId named -> message `The domain is not configured for this user pool.`
Both sentences are entirely FIXED text for their error class: neither interpolates the domain prefix, the pool id or the Region, so there is no variable part to fill from the request or from state. AWS does not answer ResourceNotFoundException for either case.

Emulator: for the absent-domain case the status (400) and the error code (`InvalidParameterException`) are right, but the body carries the cross-pool sentence: `$.message: value_mismatch (expected 'No such domain or user pool exists.', got 'The domain is not configured for this user pool.')`. The same divergence key recurs on three independent fixtures covering a prefix at the pattern edges, a delete of a never-created domain, and a delete after the domain was already removed — so the absent-domain branch is never reachable from this operation whatever shape the dead identifier has.

Why: these two sentences are the only signal AWS gives a client about WHICH refusal it hit, because one code (InvalidParameterException) and one status (400) are shared by every parameter refusal of this operation. Idempotent teardown code keyed on `No such domain or user pool exists.` (delete, then delete again and treat a gone domain as success) instead reads the emulator's answer as a genuine cross-pool misconfiguration and aborts, and a caller can no longer tell a dead identifier from a misattributed one.

Fix: the DeleteUserPoolDomain handler's refusal selection in the cognito-idp crate (the branch that chooses between the no-such-domain and not-configured-for-pool messages) — a pair that resolves to no LIVE domain must answer the absent-domain sentence, whether the prefix was deleted, never allocated, or merely well-formed; the cross-pool sentence must stay reserved for a live domain held by another pool, which the replay shows already works.

Note: the behavioral issue 20261224T181533Z-cognito-idp-5-net-new-causes-the-user.md describes this same root cause as its Cause 2, grounded in behavioral check ids. That issue carries no wire replay key, and the replay report leaves this cluster unowned, so the wire evidence is filed here and a fixer should close both together.

Traces: cognito-idp-delete-domain-pattern-edges#task#7 (representative); also cognito-idp-user-pool-domain-delete-notfound-error#task#2 and cognito-idp-user-pool-domain-errors#task#7.

=== Cause 2 of 2: DescribeUserPoolDomain publishes a DomainDescription.CloudFrontDistribution host that is not an address serving the pool's hosted UI ===

AWS: Smithy — DescribeUserPoolDomain{Domain @required} -> {DomainDescription: DomainDescriptionType}; the member `CloudFrontDistribution` is a plain string with no constraint trait, so its required form is recorded behavior only. Recorded behavior: for a prefix (managed-login) domain, CloudFrontDistribution names the CloudFront distribution host that actually serves that pool's hosted-UI and managed-login assets, and it is the SAME authority the pool's hosted-UI asset URLs are rooted at (the recording's SetUICustomization/GetUICustomization CSSUrl is `https://<that same host>/<poolId>/<clientId>/{{css_version}}/assets/CSS/custom-css.css`). The requirement is the relationship, not a label: the host published here must be an address a client can actually reach for this pool's hosted UI in the deployment under test, and the same one the pool's own asset URLs use. The concrete distribution label in any single recording is that environment's generated id and is NOT part of the requirement.

Emulator: the replay classifies the published value as `host_not_own` — the emulator announces a fabricated `*.cloudfront.net` authority that is not an address it serves (`$.DomainDescription.CloudFrontDistribution: host_not_own (expected '<recorded distribution host>', got a different, emulator-authored *.cloudfront.net host)`). It is also internally inconsistent with the same pool's hosted-UI asset URLs, which the emulator roots at its bare listener authority `https://127.0.0.1:<port>/...` instead (the separate, already-owned CSSUrl divergence, open issue 20261224T014722Z-cognito-idp-ui-customization-cssurl-is-rooted-at.md): no single host is both announced here and served there. The cluster spans 9 steps over 6 fixtures (prefix-length bounds, prefix character set, managed-login/session-tracking and client-callback diagnosis), so every read of a prefix domain is affected.

Why: CloudFrontDistribution is what a client, a CNAME/alias configuration step or a hosted-UI diagnosis uses to locate and reach the pool's managed-login assets. Announcing a host that nothing resolves to or serves means every such client is pointed at a dead address, and because the pool's own CSSUrl is rooted elsewhere, a caller cannot even recover by deriving one from the other.

Fix: the DescribeUserPoolDomain response builder / the domain record in the cognito-idp crate's state — the CloudFrontDistribution it publishes for a prefix domain must be an address the emulator actually serves that pool's hosted UI on, and the hosted-UI asset URLs (CSSUrl) must be rooted at that same authority rather than at the bare listener.

Traces: cognito-idp-osc-dashboards-client-callback-diagnosis#task#7 (representative); also cognito-idp-session-tracking-requires-managed-login-domain#task#3/#task#7/#task#11, cognito-idp-user-pool-domain-prefix-length-bound#task#5, delete-user-pool-domain-prefix-character-set#task#3/#task#5, user-pool-domain-requires-managed-login-under-session-tracking#task#7/#task#10.

## Evidence
Both clusters come from one replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, bootstrap_signal=false; steps_total 3982, steps_passed 3875, steps_mismatched 100, score_pct 97.3). Each cluster reports stub_path="" and owned_by=[], i.e. net-new.

Cause 1 — DeleteUserPoolDomain absent-domain refusal (divergence_key service=cognito-idp|DeleteUserPoolDomain|status=400->400|keys=$.message, 3 affected steps):
```
fixture cognito-idp-delete-domain-pattern-edges  step task#7
  expected_status 400 / actual_status 400
  $.message: value_mismatch
    expected 'No such domain or user pool exists.'
    got      'The domain is not configured for this user pool.'
```
Expected: HTTP 400, error code InvalidParameterException, message `No such domain or user pool exists.` — the whole sentence is fixed text for the absent-domain class; nothing in it is taken from the request or from state.
Actual: HTTP 400, error code InvalidParameterException (both correct), message `The domain is not configured for this user pool.` — the fixed sentence belonging to the live-domain/other-pool class.
The same key also fires on cognito-idp-user-pool-domain-delete-notfound-error#task#2 and cognito-idp-user-pool-domain-errors#task#7. The cross-pool refusal itself is NOT diverging anywhere in the corpus, so only the absent-domain branch is wrong.

Cause 2 — DescribeUserPoolDomain CloudFrontDistribution (divergence_key service=cognito-idp|DescribeUserPoolDomain|status=200->200|keys=$.DomainDescription.CloudFrontDistribution, 9 affected steps):
```
fixture cognito-idp-osc-dashboards-client-callback-diagnosis  step task#7
  expected_status 200 / actual_status 200
  $.DomainDescription.CloudFrontDistribution: host_not_own
    (the emulator publishes an *.cloudfront.net authority it does not serve,
     differing from the recorded distribution host for the same prefix domain)
```
Expected: a CloudFrontDistribution that is an address actually serving the pool's hosted UI in the environment under test, and the same authority the pool's hosted-UI asset URLs are rooted at. The particular distribution label in the recording is that environment's generated id and is not itself a requirement.
Actual: an emulator-authored *.cloudfront.net host classified host_not_own — not an address the emulator serves — while the same pool's CSSUrl is served from `https://127.0.0.1:<port>/...` (the host and port there are this run's listener and are likewise not requirements). Affects all 9 steps across cognito-idp-osc-dashboards-client-callback-diagnosis, cognito-idp-session-tracking-requires-managed-login-domain, cognito-idp-user-pool-domain-prefix-length-bound, delete-user-pool-domain-prefix-character-set and user-pool-domain-requires-managed-login-under-session-tracking.

## Steps to Reproduce
Cause 1 (fixture cognito-idp-delete-domain-pattern-edges, step task#7):
1. CreateUserPool, then CreateUserPoolDomain(Domain=<prefix>, UserPoolId=<poolA>) and wait for DescribeUserPoolDomain to report the domain ACTIVE.
2. DeleteUserPoolDomain(Domain=<prefix>, UserPoolId=<poolA>) — succeeds; DescribeUserPoolDomain(Domain=<prefix>) now returns an empty DomainDescription.
3. Call DeleteUserPoolDomain(Domain=<prefix>, UserPoolId=<poolA>) a second time (equivalently: call it with a well-formed prefix that was never allocated, or a prefix at the pattern's length/character-set edges).
   Expect: HTTP 400, InvalidParameterException, message `No such domain or user pool exists.`
   Observe: HTTP 400, InvalidParameterException, message `The domain is not configured for this user pool.`
4. Confirm the other branch is untouched: with the domain LIVE on poolA, DeleteUserPoolDomain(Domain=<prefix>, UserPoolId=<poolB>) must still answer HTTP 400 InvalidParameterException `The domain is not configured for this user pool.`
5. Re-replay cognito-idp-delete-domain-pattern-edges#task#7, cognito-idp-user-pool-domain-delete-notfound-error#task#2 and cognito-idp-user-pool-domain-errors#task#7.

Cause 2 (fixture cognito-idp-osc-dashboards-client-callback-diagnosis, step task#7):
1. CreateUserPool, CreateUserPoolClient with callback URLs, and CreateUserPoolDomain(Domain=<prefix>, UserPoolId=<pool>) (managed-login prefix domain).
2. Call DescribeUserPoolDomain(Domain=<prefix>) and read DomainDescription.CloudFrontDistribution.
3. Attempt to reach that host for the pool's hosted-UI assets, and compare it with the authority in the CSSUrl returned by SetUICustomization/GetUICustomization for the same pool.
   Expect: one host that the deployment actually serves the pool's hosted UI on, used by both the DescribeUserPoolDomain field and the asset URLs.
   Observe: an *.cloudfront.net authority the emulator does not serve, while the asset URLs are rooted at the bare listener authority instead.
4. Re-replay cognito-idp-osc-dashboards-client-callback-diagnosis#task#7 and the other 8 affected steps listed under Traces.
