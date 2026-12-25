Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-create-user-pool-configuration-refusals
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-create-user-pool-configuration-refusals cognito-idp-create-user-pool-schema-attribute-constraint-refusals cognito-idp-create-user-pool-client-validation-refusals
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|CreateUserPool|4xx->2xx|$.__type
Issue-Key: cognito-idp|CreateUserPool|4xx->2xx|$.message
Issue-Key: cognito-idp|CreateUserPool|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|CreateUserPool|4xx->2xx|status
Issue-Key: cognito-idp|CreateUserPoolClient|4xx->2xx|$.__type
Issue-Key: cognito-idp|CreateUserPoolClient|4xx->2xx|$.message
Issue-Key: cognito-idp|CreateUserPoolClient|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|CreateUserPoolClient|4xx->2xx|status
Issue-Key: cognito-idp|ListUserPools|2xx->2xx|$.UserPools[*]
Issue-Key: cognito-idp|ListUserPoolClients|2xx->2xx|$.UserPoolClients[*]
Issue-Key: cognito-idp|ListUserPoolClients|2xx->2xx|$.UserPoolClients[*].ClientId
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 5b411c503ca19d77b54204d59fa91b59c7bbfe7d

# cognito-idp: CreateUserPool and CreateUserPoolClient accept invalid parameters instead of refusing them

> _Note: this issue was identified against the code base at commit `5b411c503ca19d77b54204d59fa91b59c7bbfe7d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUserPool

## Description
Six causes. The create paths for user pools and app clients perform no request validation, so malformed creates succeed with HTTP 200 and the invalid resources then leak into every list path.

Cause 1 of 6: CreateUserPool accepts a PoolName (and pool configuration/schema) that violates the modelled constraints.
AWS: Smithy CreateUserPool.PoolName -> UserPoolNameType, @required, @length min 1 max 128, @pattern ^[\w\s+=,.@-]+$; modelled error InvalidParameterException (client, httpError 400). A PoolName outside that character class is refused with HTTP 400, __type 'InvalidParameterException', x-amzn-errortype 'InvalidParameterException:' and the standard framework-validation message. Fixed text: "<n> validation error detected: Value '<value>' at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>". Variable parts: the count, the rejected value, the lowerCamel member name ('poolName') and the pattern the member declares — all taken from the request and the model; in the recording the pattern is echoed unanchored, i.e. [\w\s+=,.@-]+. The same framework refusal covers the other configuration and schema-attribute violations this fixture pair exercises (invalid e-mail/SMS configuration, unused/factor configuration, duplicate and malformed schema attributes).
Emulator: answers HTTP 200 and creates the pool. __type, message and x-amzn-errortype are absent entirely (expected 400, got 200).
Why: a client that relies on Cognito rejecting a malformed pool definition sees the create succeed, so bad input is persisted instead of surfaced; error-handling branches never execute and the caller's subsequent asserts on pool state are made against a pool AWS would never have created.
Fix: CreateUserPool's input validation in the cognito-idp handler — the modelled length/pattern checks must run before the pool is inserted into state.
Traces: cognito-idp-create-user-pool-configuration-refusals#task#1 (and task#2..task#7), cognito-idp-create-user-pool-schema-attribute-constraint-refusals#task#1..task#4.

Cause 2 of 6: CreateUserPoolClient accepts a ClientName that violates its modelled pattern.
AWS: Smithy CreateUserPoolClient.ClientName -> ClientNameType, @required, @length min 1 max 128, @pattern ^[\w\s+=,.@-]+$; modelled error InvalidParameterException (client, 400). A non-conforming ClientName is refused with HTTP 400, __type 'InvalidParameterException', header x-amzn-errortype 'InvalidParameterException:' and the same framework-validation message template, with the member name 'clientName' and the pattern echoed as [\w\s+=,.@-]+.
Emulator: answers HTTP 200 and creates the client; no __type, no message, no error header.
Why: callers never learn the client name was rejected, and the pool ends up carrying app clients whose names AWS would refuse.
Fix: CreateUserPoolClient's input validation in the cognito-idp handler.
Traces: cognito-idp-create-user-pool-client-validation-refusals#task#2..task#5.

Cause 3 of 6: ListUserPools reports pools that were only created because the refusal in cause 1 did not happen.
AWS: recorded behavior only — after the refusals above, ListUserPools returns no pool for the rejected definitions; the recorded response has an empty UserPools list at this step.
Emulator: returns seven pool entries, including one named with the rejected PoolName, each with Id/Name/LambdaConfig/CreationDate/ReplicaRegions (values are per-run and not themselves a requirement).
Why: the account's pool inventory contains resources AWS would never have accepted, so any client that enumerates pools to reconcile state sees phantom pools.
Fix: downstream of CreateUserPool validation; no separate ListUserPools change should be needed once the create is refused.
Traces: cognito-idp-create-user-pool-configuration-refusals#task#8.

Cause 4 of 6: the same leak on the schema-constraint fixture.
AWS: recorded behavior only — UserPools is empty at this step because the four schema-attribute creates were refused.
Emulator: returns four pools created by those refused requests.
Why: as cause 3.
Fix: as cause 3 (schema-attribute validation branch of CreateUserPool).
Traces: cognito-idp-create-user-pool-schema-attribute-constraint-refusals#task#5.

Cause 5 of 6: ListUserPoolClients reports app clients that should never have been created.
AWS: recorded behavior only — the recorded response carries no UserPoolClients entries at this step.
Emulator: returns four clients, one of them bearing the rejected ClientName.
Why: the client inventory of the pool is wrong, so reconciliation and cleanup logic operate on clients AWS would have refused.
Fix: downstream of CreateUserPoolClient validation.
Traces: cognito-idp-create-user-pool-client-validation-refusals#task#6.

Cause 6 of 6: the same leak after a subsequent legitimate create, which also shifts the list's first element.
AWS: recorded behavior only — only the one legitimately created client is listed, so UserPoolClients[0].ClientId is that client's id.
Emulator: returns five entries; the legitimately created client is no longer first and four refused-create clients are present.
Why: a caller that reads UserPoolClients[0] after creating a client gets a different client than AWS would return.
Fix: as cause 5.
Traces: cognito-idp-create-user-pool-client-validation-refusals#task#8.

## Evidence
Replay of trace set simparity-wire-aws-v1:
- CreateUserPool (cognito-idp-create-user-pool-configuration-refusals#task#1, 11 affected steps): expected 400, got 200; $.__type missing (expected 'InvalidParameterException'); $.message missing (expected "1 validation error detected: Value 'テスト用' at 'poolName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\w\\s+=,.@-]+").
- CreateUserPoolClient (cognito-idp-create-user-pool-client-validation-refusals#task#2, 4 affected steps): expected 400, got 200; $.__type missing (expected 'InvalidParameterException'); $headers.x-amzn-errortype missing (expected 'InvalidParameterException:'); $.message missing (expected "1 validation error detected: Value 'テスト' at 'clientName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\w\\s+=,.@()-]+").
- ListUserPools (…configuration-refusals#task#8): $.UserPools[0..6] unexpected_present (expected None) — includes a pool named with the rejected value.
- ListUserPools (…schema-attribute-constraint-refusals#task#5): $.UserPools[0..3] unexpected_present (expected None).
- ListUserPoolClients (…client-validation-refusals#task#6): $.UserPoolClients[0..3] extra (expected None).
- ListUserPoolClients (…client-validation-refusals#task#8): $.UserPoolClients[0].ClientId value_mismatch (expected the newly created client's id, got a refused-create client's id) plus $.UserPoolClients[1..4] extra.
Smithy: CreateUserPool.PoolName @pattern ^[\w\s+=,.@-]+$ @length 1..128; CreateUserPoolClient.ClientName @pattern ^[\w\s+=,.@-]+$ @length 1..128; both operations model InvalidParameterException (httpError 400).

## Steps to Reproduce
1. Replay fixture cognito-idp-create-user-pool-configuration-refusals against the emulator and watch step task#1: CreateUserPool with a PoolName outside [\w\s+=,.@-]+ (e.g. a CJK name) answers 200 instead of 400 InvalidParameterException.
2. Same fixture step task#8: ListUserPools then enumerates the pools those refused creates produced.
3. Replay cognito-idp-create-user-pool-client-validation-refusals steps task#2..task#5 (CreateUserPoolClient with an invalid ClientName -> 200) and steps task#6/task#8 (ListUserPoolClients enumerates them).
4. Replay cognito-idp-create-user-pool-schema-attribute-constraint-refusals steps task#1..task#5 for the schema-attribute variants.
