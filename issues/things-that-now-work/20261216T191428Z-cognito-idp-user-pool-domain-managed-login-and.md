Issue-Source: trace-sweep-divergence
Issue-Trace: user-pool-domain-requires-managed-login-under-session-tracking
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: user-pool-domain-requires-managed-login-under-session-tracking cognito-idp-session-tracking-requires-managed-login-domain
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|CreateUserPoolDomain|4xx->2xx|$.__type
Issue-Key: cognito-idp|CreateUserPoolDomain|4xx->2xx|$.message
Issue-Key: cognito-idp|CreateUserPoolDomain|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|CreateUserPoolDomain|4xx->2xx|status
Issue-Key: cognito-idp|UpdateUserPoolDomain|4xx->2xx|$.__type
Issue-Key: cognito-idp|UpdateUserPoolDomain|4xx->2xx|$.message
Issue-Key: cognito-idp|UpdateUserPoolDomain|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|UpdateUserPoolDomain|4xx->2xx|status
Issue-Key: cognito-idp|CreateUserPoolDomain|2xx->4xx|$.ManagedLoginVersion
Issue-Key: cognito-idp|CreateUserPoolDomain|2xx->4xx|status
Issue-Key: cognito-idp|DescribeUserPoolDomain|2xx->2xx|$.DomainDescription.CloudFrontDistribution
Issue-Key: cognito-idp|CreateUserPoolDomain|4xx->4xx|$.message
Issue-Related: 20261102T111936Z-cognito-idp-response-payloads-diverge-read-paths-omit.md
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 5b411c503ca19d77b54204d59fa91b59c7bbfe7d

# cognito-idp: user-pool domain managed-login and session-tracking rules are not enforced

> _Note: this issue was identified against the code base at commit `5b411c503ca19d77b54204d59fa91b59c7bbfe7d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUserPoolDomain

## Description
Five causes. The domain surface ignores the coupling between user session tracking and managed login: the refusals AWS raises are not raised, the create AWS accepts is refused, the accepted version is not stored, and the already-configured refusal uses the wrong message.

Cause 1 of 5: CreateUserPoolDomain is accepted for a session-tracking pool without managed login.
AWS: Smithy CreateUserPoolDomain input Domain (@required, @pattern ^[a-z0-9](?:[a-z0-9\-]{0,61}[a-z0-9])?$), UserPoolId (@required), ManagedLoginVersion (WrappedIntegerType); modelled error InvalidParameterException (client, httpError 400). When the pool has user session tracking enabled and the requested domain is not managed login (ManagedLoginVersion 2), the create is refused with HTTP 400, __type 'InvalidParameterException' and the message "Domains for a user pool with user session tracking enabled must use managed login (ManagedLoginVersion 2)." — the whole message is fixed text for this error class; the literal 2 is the managed-login version the rule names, not a per-run value.
Emulator: answers HTTP 200 and creates the classic hosted-UI domain; __type, message and x-amzn-errortype are absent.
Why: a caller configuring session tracking believes it got a managed-login domain; the pool is left in a combination AWS forbids and every later sign-in path is served from the wrong UI generation.
Fix: CreateUserPoolDomain's validation in the cognito-idp handler — cross-check the pool's session-tracking setting against the requested ManagedLoginVersion before creating the domain.
Traces: user-pool-domain-requires-managed-login-under-session-tracking#task#4.

Cause 2 of 5: UpdateUserPoolDomain is accepted when it would downgrade a session-tracking pool's domain to classic hosted UI.
AWS: Smithy UpdateUserPoolDomain models InvalidParameterException (400). The downgrade is refused with HTTP 400, __type 'InvalidParameterException', message "Cannot change a domain to the hosted UI (classic) while user session tracking is enabled for the user pool." (entirely fixed text for this class).
Emulator: answers HTTP 200 and performs the update; no error fields at all.
Why: the forbidden transition silently succeeds, so a pool that must stay on managed login is moved off it.
Fix: UpdateUserPoolDomain's validation in the cognito-idp handler.
Traces: cognito-idp-session-tracking-requires-managed-login-domain#task#10, user-pool-domain-requires-managed-login-under-session-tracking#task#8.

Cause 3 of 5: the create AWS *accepts* — a managed-login domain for a session-tracking pool — is refused instead.
AWS: recorded behavior only for this combination: CreateUserPoolDomain with ManagedLoginVersion=2 on a session-tracking pool answers HTTP 200 with ManagedLoginVersion = 2 in the response (Smithy: CreateUserPoolDomainResponse.ManagedLoginVersion, WrappedIntegerType).
Emulator: answers HTTP 400 and returns no ManagedLoginVersion.
Why: the only legal way to give a session-tracking pool a domain is rejected, so the scenario cannot be configured at all — the client is left with no usable path.
Fix: CreateUserPoolDomain's handler/validation — the managed-login case must be the accepted branch.
Traces: user-pool-domain-requires-managed-login-under-session-tracking#task#6.

Cause 4 of 5: DescribeUserPoolDomain reports ManagedLoginVersion 1 for a domain created as managed login.
AWS: recorded behavior only — DomainDescription.ManagedLoginVersion echoes the version the domain was created/updated with, here 2.
Emulator: reports 1.
Why: a client reading the domain back cannot tell managed login is in force and will render/redirect to the classic hosted UI. (The CloudFrontDistribution value in the same step differs only as a per-run generated distribution hostname and is not part of this finding.)
Fix: DescribeUserPoolDomain's serializer/state — persist and return the ManagedLoginVersion recorded on the domain rather than a constant.
Traces: cognito-idp-session-tracking-requires-managed-login-domain#task#11, user-pool-domain-requires-managed-login-under-session-tracking#task#7, #task#10.

Cause 5 of 5: the already-configured refusal uses the wrong message.
AWS: creating a second domain for a pool that already has one is refused with HTTP 400 and the message "User pool already has a domain configured." (fixed text; the error class is the one the recording shows at this step).
Emulator: refuses with HTTP 400 but the message "Domain already exists." — a different sentence describing a different condition (a taken domain prefix rather than a pool that already has a domain).
Why: a client that branches on the message text cannot distinguish "this pool already has a domain" from "this prefix is taken by someone else", so retry-with-another-prefix logic fires for a case where it can never succeed.
Fix: CreateUserPoolDomain's handler — emit the pool-already-has-a-domain message for that state.
Traces: user-pool-domain-requires-managed-login-under-session-tracking#task#9.

## Evidence
Replay of trace set simparity-wire-aws-v1:
- CreateUserPoolDomain (user-pool-domain-requires-managed-login-under-session-tracking#task#4): expected 400, got 200; $.__type missing (expected 'InvalidParameterException'); $.message missing (expected 'Domains for a user pool with user session tracking enabled must use managed login (ManagedLoginVersion 2).').
- UpdateUserPoolDomain (cognito-idp-session-tracking-requires-managed-login-domain#task#10, 2 affected steps): expected 400, got 200; $.message missing (expected 'Cannot change a domain to the hosted UI (classic) while user session tracking is enabled for the user pool.').
- CreateUserPoolDomain (…#task#6): expected 200, got 400; $.ManagedLoginVersion missing (expected 2).
- DescribeUserPoolDomain (cognito-idp-session-tracking-requires-managed-login-domain#task#11, 3 affected steps): $.DomainDescription.ManagedLoginVersion value_mismatch (expected 2, got 1).
- CreateUserPoolDomain (…#task#9): $.message value_mismatch (expected 'User pool already has a domain configured.', got 'Domain already exists.').
Smithy: CreateUserPoolDomain/UpdateUserPoolDomain both model InvalidParameterException (httpError 400) and carry ManagedLoginVersion on input and output.

## Steps to Reproduce
1. Replay fixture user-pool-domain-requires-managed-login-under-session-tracking: step task#4 creates a non-managed-login domain on a session-tracking pool and must answer 400 InvalidParameterException; step task#6 creates the managed-login (ManagedLoginVersion=2) domain and must answer 200 with ManagedLoginVersion=2; step task#9 creates a second domain and must answer 400 'User pool already has a domain configured.'.
2. Replay fixture cognito-idp-session-tracking-requires-managed-login-domain: step task#10 updates the domain to classic hosted UI and must answer 400; step task#11 reads the domain back and must report ManagedLoginVersion 2.
