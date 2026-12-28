Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.create-duplicate-domain-fails cognito-idp.create-user-pool-domain-concurrent-creation-conflict cognito-idp.op-contract-createUserPoolDomain
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.create-duplicate-domain-fails|run#10|AssertionError|assert message == "Domain already exists.", (
Issue-Key: cognito-idp.create-user-pool-domain-concurrent-creation-conflict|run#11|AssertionError|assert (code, message) == ("InvalidParameterException", "Domain already exists."), (
Issue-Key: cognito-idp.op-contract-createUserPoolDomain|run#14|AssertionError|assert err.get("Message") == want, f"expected message {want!r}, got {err.get('Message')!r}"
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: a9c2f4f95c437fd63e428e52e52e346d7e7660c7

# cognito-idp REOPENS: the duplicate-domain CreateUserPoolDomain refusal now carries the cross-pool sentence for a name the SAME pool already holds, instead of "Domain already exists."

> _Note: this issue was identified against the code base at commit `a9c2f4f95c437fd63e428e52e52e346d7e7660c7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUserPoolDomain

## Description
REOPENS 20261224T181533Z-cognito-idp-5-net-new-causes-the-user.md: its fix left the call refused. That issue's Cause 1 carried these same three check ids and asked for the already-taken-name refusal to answer AWS's sentence; the refusal still diverges, only with a different wrong sentence than before (it used to be 'User pool already has a domain configured.', it is now 'Domain already associated with another user pool.'). This is not a newly discovered behavior.

Cause 1 of 1: CreateUserPoolDomain collapses two distinct already-taken-name refusal classes into one sentence, so a pool re-creating a domain name IT ALREADY HOLDS is told the name belongs to another pool.

AWS:      Smithy: CreateUserPoolDomain{Domain (DomainType) @required @length 1..63 @pattern ^[a-z0-9](?:[a-z0-9\-]{0,61}[a-z0-9])?$, UserPoolId @required, ManagedLoginVersion?, CustomDomainConfig?, Routing?} -> {CloudFrontDomain, ManagedLoginVersion, Routing}; modeled error InvalidParameterException (httpError 400), which carries only a free-form `message`, so the wording is recorded behavior only. Recorded behavior distinguishes TWO classes of taken name by WHOSE pool holds it, both HTTP 400 InvalidParameterException, differing only in the message:
            * the name is one the pool NAMED IN THE REQUEST already holds — a plain re-create, and every loser of several concurrent creates of one name issued for one pool -> message 'Domain already exists.'
            * the name is held by a DIFFERENT user pool -> message 'Domain already associated with another user pool.' (recorded in the wire corpus; see open issue 20261227T005442Z-cognito-idp-2-net-new-causes-initiateauth-mfa.md, whose Cause 2 records exactly that cross-pool recording).
          Both sentences are fixed text in full: neither interpolates the domain prefix, the pool id or the Region. The refused create has no effect — DescribeUserPoolDomain still reports the domain bound to its owning pool with Status ACTIVE, and a different prefix on another pool is still creatable.

Emulator: answers HTTP 400 InvalidParameterException (status and code match) with the cross-pool sentence 'Domain already associated with another user pool.' for EVERY taken name, including the same-pool re-create and every loser of six concurrent creates issued for the one pool. The handler deliberately treats the two conditions as one class: the name-collision branch returns crate::state::DOMAIN_ALREADY_EXISTS_MESSAGE whenever any pool in the store holds the name, and that constant is defined as the cross-pool sentence with the comment 'One taken name is ONE class however the name came to be taken'. As a result no caller of this operation can ever observe 'Domain already exists.'

Why:      InvalidParameterException is one code shared by dozens of refusals of this operation, so the message is the only discriminator AWS gives. A client that retries with a fresh prefix on 'Domain already exists.' never matches, and a concurrency-safe create loop (one pool, several racers) reads every loser as 'another pool owns this prefix' — a conflict it cannot resolve — instead of 'this pool already has it', which is benign and means the create already landed. The operator-facing diagnostic also mis-states the facts: it reports a foreign owner for a name the caller's own pool holds, which is what decides whether they recover by deleting their own domain or must pick a new prefix.

Fix:      the CreateUserPoolDomain handler's name-collision refusal and the message constants it selects: the collision branch must ask WHICH pool holds the stored name and answer 'Domain already exists.' when it is the pool the request names (and for every loser of concurrent creates for that pool), keeping 'Domain already associated with another user pool.' for a name a different pool holds — so this fix must not be made by flipping the single constant back, which is what regressed the cross-pool case recorded in 20261227T005442Z. The one-domain-per-kind refusal ('User pool already has a domain configured.', for a DIFFERENT name on a pool that already has a domain of that kind) and the effect-absent behavior (stored domain unchanged and still ACTIVE) stay as they are.

Traces:   cognito-idp.create-duplicate-domain-fails, cognito-idp.create-user-pool-domain-concurrent-creation-conflict, cognito-idp.op-contract-createUserPoolDomain. Code: services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/ops/create_user_pool_domain.rs lines 304-319 (the collision branch) and services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/state.rs lines 1494-1508 (DOMAIN_ALREADY_EXISTS_MESSAGE) / 1482-1492 (POOL_ALREADY_HAS_DOMAIN_MESSAGE).

## Evidence
All three failures come from one replay of suite simparity-behavioral-aws-v1 against this checkout (1403/1454 passed; cognito-idp answered 1090 checks, so the service is up and serving). None of the three is marked ALREADY FILED or OWNED in the report.

```
check_cognito_idp_create_duplicate_domain_fails.py, line 38, in run
    assert message == "Domain already exists.", (
AssertionError: expected the exact duplicate-domain message, got 'Domain already associated with another user pool.'

check_cognito_idp_create_user_pool_domain_concurrent_creation_conflict.py, line 36, in run
    assert (code, message) == ("InvalidParameterException", "Domain already exists."), (
AssertionError: expected each losing racer to get InvalidParameterException 'Domain already exists.', got InvalidParameterException 'Domain already associated with another user pool.'

check_cognito_idp_op_contract_createUserPoolDomain.py, line 47, in run
    assert err.get("Message") == want, f"expected message {want!r}, got {err.get('Message')!r}"
AssertionError: expected message 'Domain already exists.', got 'Domain already associated with another user pool.'
```

In all three checks the colliding create names the SAME UserPoolId as the create that succeeded — there is no second pool anywhere in the scenario.

Expected: HTTP 400, Error.Code InvalidParameterException, Error.Message 'Domain already exists.' (the whole sentence is fixed text; no domain prefix, pool id or Region appears in it). The winner's domain stays readable via DescribeUserPoolDomain, bound to its pool, Status ACTIVE.
Actual:   HTTP 400, Error.Code InvalidParameterException (both match), Error.Message 'Domain already associated with another user pool.' — the sentence AWS reserves for a prefix held by a DIFFERENT pool.
The generated prefixes (sim2real-behav-cip-domain-*, sim2real-dom-*, sim2real-domain-*) and pool ids in any one run are per-run values filling the scenario, not part of the requirement.

## Steps to Reproduce
1. CreateUserPool; CreateUserPoolDomain(Domain=<prefix>, UserPoolId=<pool>); poll DescribeUserPoolDomain(Domain=<prefix>) until Status is ACTIVE.
2. Call CreateUserPoolDomain again with the SAME Domain and the SAME UserPoolId.
   Expect: HTTP 400 InvalidParameterException, message 'Domain already exists.'
   Observe: HTTP 400 InvalidParameterException, message 'Domain already associated with another user pool.'
3. Race case: issue six concurrent CreateUserPoolDomain calls for one new prefix behind a barrier, all naming the same UserPoolId. Exactly one wins (this already holds); every loser must carry InvalidParameterException 'Domain already exists.'
4. Regression guard for the cross-pool class: create pool B and call CreateUserPoolDomain with pool A's prefix for B — that one must KEEP InvalidParameterException 'Domain already associated with another user pool.' (open issue 20261227T005442Z-cognito-idp-2-net-new-causes-initiateauth-mfa.md, Cause 2).
5. Confirm the refused create had no effect: DescribeUserPoolDomain(Domain=<prefix>) still reports the owning pool and Status ACTIVE, and a different prefix on another pool still creates.
6. Re-replay the three check ids in trace_ids to confirm the fix.
