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
Issue-Commit: def61fb5080a8d85df7bed64fb27e3b8d11882a0

# cognito-idp: ForgotPassword rejects a hyphenated ClientId with a validation error instead of the combination-not-found refusal

> _Note: this issue was identified against the code base at commit `def61fb5080a8d85df7bed64fb27e3b8d11882a0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ForgotPassword

## Description
1 cause, in cognito-idp.

Cause 1 of 1: ForgotPassword with a ClientId that does not match the modeled app-client pattern is refused by request validation instead of by the app-client lookup (fixture cognito-idp-forgot-password-client-id-and-secret-hash-pattern-edges, step task#7).
AWS: Smithy: ForgotPassword.ClientId targets ClientIdType, @required, @length min 1 max 128, @pattern ^[\\w+]+$, @sensitive; modeled errors include InvalidParameterException and ResourceNotFoundException. For this input AWS does NOT surface the pattern as a request-validation failure: the recording shows the call reaching the app-client lookup and being refused as a missing user/client pair — HTTP 400, __type 'ResourceNotFoundException', message 'Username/client id combination not found.' That message is entirely fixed text for this error class: it has no variable part, and in particular it never echoes the submitted client id or user name (ForgotPassword's ClientId and Username are @sensitive, which is why the refusal is deliberately value-free).
Emulator: answers HTTP 400 with __type 'InvalidParameterException', x-amzn-errortype 'InvalidParameterException:' and the generic constraint message "1 validation error detected: Value '<clientId>' at 'clientId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\w+]+" — i.e. it enforces the ClientIdType @pattern as a pre-dispatch validation gate and echoes the submitted client id back to the caller. The status matches; the error code, the error type header and the message do not.
Why: a client cannot distinguish "this app client does not exist (or this user is not in it)" from "your request was malformed". Error-handling code that catches ResourceNotFoundException to fall back to a different app client, or that treats InvalidParameterException as a non-retryable programming error, takes the wrong branch. The emulator also discloses a @sensitive value (the client id) in an error message where AWS deliberately returns none.
Fix: ForgotPassword's validation/handler ordering in the cognito-idp operation handler — the ClientIdType pattern must not be applied as a blocking request-validation check ahead of app-client resolution for this operation; an unresolvable client id must fall through to the ResourceNotFoundException refusal with the fixed sentence 'Username/client id combination not found.'
Traces: cognito-idp-forgot-password-client-id-and-secret-hash-pattern-edges#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture cognito-idp-forgot-password-client-id-and-secret-hash-pattern-edges, step task#7, operation ForgotPassword.
Status: expected 400, actual 400 (matches).
  $.__type: expected 'ResourceNotFoundException', got 'InvalidParameterException'
  $.message: expected 'Username/client id combination not found.', got "1 validation error detected: Value '4fj2n8-p0xw6t3c' at 'clientId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\w+]+"
  $headers.x-amzn-errortype: expected a shaped value for the recorded error, got 'InvalidParameterException:'
The expected message is fixed text with no variable part; the emulator's message both uses the wrong class and interpolates the request's @sensitive ClientId ('4fj2n8-p0xw6t3c' is this recording's value, not part of any requirement).

## Steps to Reproduce
1. Replay fixture cognito-idp-forgot-password-client-id-and-secret-hash-pattern-edges against the emulator.
2. Step task#7 issues ForgotPassword with a ClientId containing a character outside ^[\\w+]+$ (a hyphen) and a username that is not resolvable in any app client.
3. Observe the 400 body: __type is 'InvalidParameterException' with the '1 validation error detected: ...' sentence echoing the client id, and x-amzn-errortype is 'InvalidParameterException:'.
4. Expected: __type 'ResourceNotFoundException' with the fixed message 'Username/client id combination not found.' and the matching x-amzn-errortype.
