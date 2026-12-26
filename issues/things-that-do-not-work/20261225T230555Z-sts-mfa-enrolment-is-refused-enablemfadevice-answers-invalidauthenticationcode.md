Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sts.assume-role-replayed-mfa-token-code-rejected
Issue-Shape-Id: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Key: iam|EnableMFADevice|InvalidAuthenticationCode
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 15359df2e4ebfce7a83c7b40c18ab28387643647

# sts: MFA enrolment is refused — EnableMFADevice answers InvalidAuthenticationCode for a valid pair of consecutive TOTP codes computed from the device's own Base32StringSeed, so the replayed-TokenCode path cannot be reached

> _Note: this issue was identified against the code base at commit `15359df2e4ebfce7a83c7b40c18ab28387643647`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
EnableMFADevice

## Description
REOPENS 20261216T210048Z-sts-credential-and-policy-evaluation-replayed-mfa-codes.md: its fix left the call refused. That issue's Cause 1 carried exactly this check's replay key (sts.assume-role-replayed-mfa-token-code-rejected) and was closed as fixed; the check no longer reaches the replay assertion at all, because the MFA enrolment the scenario is built on is now itself refused. This is not described as a new defect — it is the same work item re-opened at an earlier step.

Cause 1 of 1: IAM EnableMFADevice refuses a valid pair of consecutive TOTP pass codes derived from the device's own Base32StringSeed, so a virtual MFA device cannot be enrolled for a user and nothing downstream of enrolment (an MFA-gated AssumeRole, a replayed TokenCode, an MFA-conditioned trust policy) can be exercised.

AWS: Smithy com.amazonaws.iam#EnableMFADevice takes UserName (existingUserNameType, required), SerialNumber (serialNumberType, @length 9-256, required — "for virtual MFA devices, the serial number is the device ARN"), AuthenticationCode1 and AuthenticationCode2 (authenticationCodeType, @length 6-6, pattern ^[\d]+$, both required), returns an empty body with HTTP 200, and models InvalidAuthenticationCodeException (awsQueryError InvalidAuthenticationCode, httpResponseCode 403) — "The request was rejected because the authentication code was not recognized." The two codes are documented as "An authentication code emitted by the device" and "A subsequent authentication code emitted by the device", and the same member docs state the consequence of a late submission: "Submit your request immediately after generating the authentication codes. If you generate the codes and then wait too long to submit the request, the MFA device successfully associates with the user but the MFA device becomes out of sync. This happens because time-based one-time passwords (TOTP) expire after a short period of time. If this happens, you can resync the device." So AWS's contract for a pair of codes a device provisioned with THIS device's seed emits in two consecutive time steps is: the device associates (200) — a stale-but-consecutive pair leaves the device out of sync and resyncable via ResyncMFADevice, it is not refused InvalidAuthenticationCode. The recording this check replays shows CreateVirtualMFADevice, then EnableMFADevice presenting the RFC 6238 codes of the step before the current one and of the current one (computed from the returned Base32StringSeed), succeeding, and the enrolment then being accepted by AssumeRole's SerialNumber/TokenCode.

Emulator: the same EnableMFADevice call — UserName = a user created moments earlier, SerialNumber = the ARN CreateVirtualMFADevice just returned, AuthenticationCode1 = the 6-digit TOTP of step floor(now/30)-1 and AuthenticationCode2 = the TOTP of step floor(now/30), both HMAC-SHA1 over the 20 bytes the returned Base32StringSeed spells — is refused with error code InvalidAuthenticationCode, HTTP 403 and the message "Authentication code for device is not valid." (the message itself is entirely fixed text with no variable parts, and matches AWS's wording for the class; the divergence is that the refusal is served at all, for codes AWS accepts). The user, the device and the serial all resolve — the handler is past its NoSuchEntity, EntityAlreadyExists and LimitExceeded branches — so the only thing that fired is the pass-code authentication. The check cannot proceed past enrolment, so the AssumeRole legs it exists for (first code accepted, same code replayed → AccessDenied "MultiFactorAuthentication failed with invalid MFA one time pass code. ", next unspent code accepted) are never graded. Hypothesis: the pair is authenticated over a window of only ±1 time step around the first code, so a pair generated for steps (N-1, N) is rejected as soon as the request is handled in step N+1 or later, where AWS still associates the device and merely marks it out of sync; any clock offset between the emulator process and the caller has the same effect, because the authentication reads the process clock directly rather than the emulator's own clock that every other time-dependent IAM fact is decided against.

Why: MFA enrolment is the entry point to every MFA behaviour AWS has. A client that provisions a virtual device, reads Base32StringSeed and submits two consecutive codes — the exact flow the AWS console and every authenticator-app integration performs — gets a 403 instead of an enrolled device, so it can never obtain aws:MultiFactorAuthPresent=true credentials, never test an MFA-conditioned trust policy or an MFA-gated permission, and never reach the single-use TokenCode semantics the previously-fixed issue added. A refusal where AWS succeeds also inverts the safe direction: code that handles InvalidAuthenticationCode by asking the user for fresh codes loops forever, since fresh codes are refused the same way.

Fix: the pass-code authentication the EnableMFADevice handler performs — it must accept the codes of any two consecutive time steps the device's seed emits over AWS's enrolment window (associating the device, out of sync if late, rather than refusing), and it must read the same clock the rest of the service's time-dependent state is decided against instead of the raw process clock.

Traces: sts.assume-role-replayed-mfa-token-code-rejected. Relevant components in this checkout: services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/enable_mfa_device.rs lines 285-299 (the virtual_mfa_device_answers_in_sequence gate and the InvalidAuthenticationCode refusal it raises, evaluated at ::std::time::SystemTime::now()), and services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/state/virtual_mfa_devices.rs lines 301 (PASS_CODE_DRIFT_STEPS = 1), 503-517 (virtual_mfa_device_answers_in_sequence) and 550-563 (pass_code_sequence_step, which searches only step-1 ..= step+1 for the first code).

## Evidence
Suite simparity-behavioral-aws-v1 replayed against this checkout: 389/435 passed; of the 46 failures, 45 are marked OWNED by an open issue and this is the only net-new one.

Failing check (verdict [error]), sts.assume-role-replayed-mfa-token-code-rejected:
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
  botocore.errorfactory.InvalidAuthenticationCodeException: An error occurred (InvalidAuthenticationCode) when calling the EnableMFADevice operation: Authentication code for device is not valid.

The failing call is the check's enrolment step (check source lines 7977-7982 of the replay report):
  enrolled_at = int(time.time() // 30)
  iam.enable_mfa_device(UserName=<user>, SerialNumber=<serial returned by CreateVirtualMFADevice>,
                        AuthenticationCode1=_otp(seed, enrolled_at - 1),
                        AuthenticationCode2=_otp(seed, enrolled_at))
where _otp is RFC 6238 (HMAC-SHA1, 30 s step, 6 digits, dynamic truncation) over base64.b32decode(Base32StringSeed) — the same construction the emulator itself uses (totp_lite::totp_custom::<Sha1> over data_encoding::BASE32_NOPAD.decode(seed)), so the codes submitted ARE the codes the stored device emits for those two steps.

Expected: HTTP 200, empty body, the device associated with the user (VirtualMFADevice$EnableDate set, ListMFADevices reporting the serial for that user).
Actual: InvalidAuthenticationCode / HTTP 403 / "Authentication code for device is not valid."

Legs that passed before the failure: CreateUser, CreateRole with a trust policy conditioned on Bool aws:MultiFactorAuthPresent=true, CreateVirtualMFADevice (seed and serial returned). Legs never reached because enrolment failed: CreateAccessKey + GetCallerIdentity for the user, the first AssumeRole(SerialNumber, TokenCode) and its assumed-role session check, the replayed-TokenCode refusal AccessDenied / "MultiFactorAuthentication failed with invalid MFA one time pass code. ", and the acceptance of the device's next unspent code.

The account-, user-, role- and device-generated names, the serial ARN, the seed and the individual 6-digit codes differ on every run and are not part of the requirement; the requirement is that a pair of consecutive codes from the device's own seed enrols the device.

## Steps to Reproduce
Boot the emulator from this checkout and point iam/sts clients at it, signed as a principal permitted to call IAM.

1. CreateUser U (any name).
2. CreateRole R with a trust policy allowing sts:AssumeRole for U's ARN, conditioned on {"Bool": {"aws:MultiFactorAuthPresent": "true"}}.
3. CreateVirtualMFADevice D — keep SerialNumber S and Base32StringSeed B from the response.
4. Let N = floor(unix_time/30). Compute the RFC 6238 SHA-1 6-digit codes of steps N-1 and N from B.
5. EnableMFADevice(UserName=U, SerialNumber=S, AuthenticationCode1=code(N-1), AuthenticationCode2=code(N)).
6. Observe InvalidAuthenticationCode / HTTP 403 "Authentication code for device is not valid." instead of an empty 200 that associates the device (confirm with ListMFADevices(UserName=U), which stays empty). Retrying with freshly computed consecutive codes does not help.
7. Because of step 6 the rest of the scenario is unreachable: AssumeRole(RoleArn=R, SerialNumber=S, TokenCode=code(N+1)) cannot be exercised, nor the replay of that same TokenCode (which AWS refuses AccessDenied with "MultiFactorAuthentication failed with invalid MFA one time pass code. "), nor the acceptance of the device's next unspent code.
   Replay: sts.assume-role-replayed-mfa-token-code-rejected
