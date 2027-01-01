Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-forgot-password-client-id-and-secret-hash-pattern-edges
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-forgot-password-client-id-and-secret-hash-pattern-edges
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|ForgotPassword|4xx->4xx|$.__type
Issue-Key: cognito-idp|ForgotPassword|4xx->4xx|$.message
Issue-Key: cognito-idp|ForgotPassword|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 545661a257919adc4bb7b261fc412d1819319341

# cognito-idp ForgotPassword rejects a pattern-violating ClientId with InvalidParameterException instead of ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `545661a257919adc4bb7b261fc412d1819319341`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ForgotPassword

## Description
Cause 1 of 1: ForgotPassword applies the ClientId @pattern constraint as a request-validation gate and refuses the call, where AWS skips that gate for this member and instead resolves the (client id, username) pair and refuses with the lookup error.

AWS: Smithy: ForgotPassword.ClientId -> ClientIdType, required, @length min 1 max 128, @pattern ^[\w+]+$, @sensitive; modelled errors include ResourceNotFoundException and InvalidParameterException. The recorded response shows that AWS does NOT surface a client-side pattern rejection for this member on ForgotPassword: a ClientId that does not satisfy ^[\w+]+$ (here one containing a '-') is treated as a client id that simply does not exist in the pool, and the call is refused with HTTP 400, error code ResourceNotFoundException, message "Username/client id combination not found." That message is entirely fixed text for this error class - it has no variable parts, and deliberately names neither the client id nor the username (both are @sensitive), so it must not be templated with request values.

Emulator: the same request is refused with HTTP 400 but error code InvalidParameterException and the generic constraint-violation message "1 validation error detected: Value '<clientId>' at 'clientId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\w+]+" - i.e. the fixed prefix "1 validation error detected: Value '", the request's ClientId echoed verbatim, the member path 'clientId' and the pattern text. The response header x-amzn-errortype likewise carries 'InvalidParameterException:' rather than the resolution error's type, so a client reading only the header also sees the wrong class.

Why: a client that catches ResourceNotFoundException to mean "this app client / username pair is unknown to the pool" sees an InvalidParameterException instead and takes the wrong branch - typically reporting a malformed request to the caller and never retrying or re-resolving the client - and the emulator additionally leaks the @sensitive ClientId back in the error message, which AWS's wording for this path is specifically written to avoid. Any pool whose app-client ids were minted outside the ^[\w+]+$ shape is unreachable through ForgotPassword at all.

Fix: the ForgotPassword handler's input validation - the ClientId pattern check must not run as a pre-resolution request-validation gate for this operation; the handler should look the client id up in pool state and, on no match for the (client id, username) pair, raise the resolution error with HTTP 400 / ResourceNotFoundException / "Username/client id combination not found." and the matching x-amzn-errortype.

Traces: cognito-idp-forgot-password-client-id-and-secret-hash-pattern-edges#task#7 (1 step in the cluster). No open issue carries this replay key; the nearest open cognito-idp ForgotPassword issue, 20261027T020619Z-cognito-idp-lambda-the-usermigration-trigger-is-never.md, is about the UserMigration trigger not being driven by ForgotPassword and does not cover this refusal class.

## Evidence
Step cognito-idp-forgot-password-client-id-and-secret-hash-pattern-edges#task#7, ForgotPassword, verdict=mismatch.
Expected (recorded AWS): HTTP 400; $.__type = 'ResourceNotFoundException'; $.message = 'Username/client id combination not found.'; x-amzn-errortype naming that same error type.
Actual (emulator): HTTP 400; $.__type = 'InvalidParameterException'; $.message = "1 validation error detected: Value '4fj2n8-p0xw6t3c' at 'clientId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\w+]+"; $headers.x-amzn-errortype = 'InvalidParameterException:'.
The status matches (400 -> 400); the error code, the message and the errortype header all diverge. The quoted client id is the request's value filling the emulator's message template, not part of the requirement.

## Steps to Reproduce
1. Replay fixture cognito-idp-forgot-password-client-id-and-secret-hash-pattern-edges against the emulator and stop at step task#7.
2. That step calls ForgotPassword with a ClientId that violates ClientIdType's @pattern ^[\w+]+$ (it contains a '-') together with a Username, against a pool where no such app client exists.
3. Observe the response body's __type and message and the x-amzn-errortype header: the emulator answers InvalidParameterException with a '1 validation error detected: ...' constraint message, where AWS answers HTTP 400 ResourceNotFoundException with 'Username/client id combination not found.'
