Issue-Severity: HIGH
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.account#Account
Issue-Commit: 6f2b8bccf421b0cd303b769b1684cca207164126

# GetContactInformation reports VerificationStatus PENDING, which the member's own documentation says this operation never returns

_Filed: 2026-12-28T13:58:53Z_
_Operation: GetContactInformation | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `6f2b8bccf421b0cd303b769b1684cca207164126`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetContactInformationResponse$VerificationStatus` is documented with an explicit negative statement: the operation does NOT return `PENDING`, and after a `SendPhoneNumberVerification` call the reported status stays `UNVERIFIED` until `VerifyPhoneNumber` succeeds. The handler does the opposite: it reports whatever wire value the stored verification state carries, and the store's `Pending` state renders as the string `"PENDING"`. So the sequence SendPhoneNumberVerification -> GetContactInformation answers 200 with `"VerificationStatus": "PENDING"` — exactly the value the model says this operation never carries — for the whole window between the send and a successful verify.

The defect is confined to this report. `SendPhoneNumberVerificationResponse$Status` is separately documented as `PENDING` on a successful call ("On a successful call, the value is PENDING"), so the store must keep its pending state and the send's own answer is correct; it is the projection of that state into `GetContactInformation` that must collapse `PENDING` to `UNVERIFIED`. `Account::phone_number_verification_status` is the single place the projection happens, and it is used only by this handler, so the three-valued mapping the model documents (`VERIFIED` / `UNVERIFIED` / `NOT_SUPPORTED`) has one home.

The crate's own suite currently PINS the wrong value, and its stated reason is precisely what the model sentence contradicts — the suite header asserts the rule as "`GetContactInformation` reports whatever that machine last reached as `VerificationStatus`", where the model says the machine's `PENDING` phase is not reportable here. A fix therefore has to retarget those assertions to `UNVERIFIED`.

## Evidence

MODEL — the sentence that itself states the behaviour, `smithy_query(query="doc", shape="GetContactInformationResponse", member="VerificationStatus")`:
```
<p>The verification status of the primary contact phone number that is currently associated with the account. Valid values:</p> <ul> <li> <p> <code>VERIFIED</code>: The phone number currently on file is verified.</p> </li> <li> <p> <code>UNVERIFIED</code>: The phone number currently on file isn't verified. If you change the phone number, the status describes the new number.</p> </li> <li> <p> <code>NOT_SUPPORTED</code>: Phone number verification isn't available for this account.</p> </li> </ul> <p>This operation doesn't return <code>PENDING</code>. After you call <a>SendPhoneNumberVerification</a>, the status remains <code>UNVERIFIED</code> until <a>VerifyPhoneNumber</a> succeeds.</p>
```
Note the modelled value set of `PhoneNumberVerificationStatus` does include `PENDING` — it is reportable by `SendPhoneNumberVerification` and `VerifyPhoneNumber`, just not by this operation, which is what the quoted sentence carves out.

THE CODE THAT DOES THE OPPOSITE — services/service-com-amazonaws-account-account/src/ops/get_contact_information.rs:191-197:
```
            // The status of the phone number IN that contact information, as the
            // one-time-passcode flow left it: `UNVERIFIED` until
            // `SendPhoneNumberVerification` sends a passcode to that number,
            // `PENDING` while one is outstanding and `VERIFIED` once
            // `VerifyPhoneNumber` was handed it back. Read off the record, so
            // this report writes nothing.
            verification_status: Some(account.phone_number_verification_status().to_string()),
```
The handler's own comment states the three-phase mapping including `PENDING`, i.e. it asserts as the rule the thing the model excludes.

THE PROJECTION IT CALLS — services/service-com-amazonaws-account-account/src/state.rs:1422-1430:
```
    pub fn phone_number_verification_status(&self) -> &'static str {
        let phone_number = self.primary_phone_number_identity();
        match &self.phone_verification {
            Some(verification) if verification.phone_number == phone_number => {
                verification.state.as_wire()
            }
            _ => UNVERIFIED_PHONE_NUMBER,
        }
    }
```
services/service-com-amazonaws-account-account/src/state.rs:1126-1131:
```
    pub fn as_wire(&self) -> &'static str {
        match self {
            Self::Pending { .. } => PENDING_PHONE_NUMBER_VERIFICATION,
            Self::Verified => VERIFIED_PHONE_NUMBER,
        }
    }
```
services/service-com-amazonaws-account-account/src/state.rs:145:
```
pub const PENDING_PHONE_NUMBER_VERIFICATION: &str = "PENDING";
```
and the send that puts the record in that state — services/service-com-amazonaws-account-account/src/ops/send_phone_number_verification.rs:210-216 (`PhoneNumberVerification::sent(..)` -> `state: PhoneNumberVerificationState::Pending { otp }`, state.rs:1194-1200).

WHY THE SEND'S OWN ANSWER MUST STAY `PENDING` — `smithy_query(query="doc", shape="SendPhoneNumberVerificationResponse", member="Status")`: "On a successful call, the value is <code>PENDING</code>: a verification code has been sent to the account's primary contact phone number and is awaiting entry through <a>VerifyPhoneNumber</a>." So only the `GetContactInformation` projection is wrong.

TEST COVERAGE THAT PINS THE WRONG VALUE (and the stated reason the model contradicts) — services/service-com-amazonaws-account-account/tests/all/phone_number_verification.rs:19-20:
```
//! `ConflictException`), and both operations refuse an account this emulator
//! holds no record of (`AccessDeniedException`). `GetContactInformation` reports
//! whatever that machine last reached as `VerificationStatus`.
```
and :331-345:
```
        // Sending one moves the number to PENDING and mints a passcode the
        // response does not carry.
        let sent = emulator.send_phone_number_verification(json!({})).await;
        assert_status(case, &sent, PENDING);
        ...
        assert_reported_status(case, &emulator, json!({}), PENDING).await;
```
where `assert_reported_status` is a `GetContactInformation` read (:225-239). The same `PENDING` expectation for this read recurs at :358, :438, :522, :572, :615, :769, :834, :886-897, :929 and :1124 and would have to become `UNVERIFIED`. The sibling suite only asserts membership in the value set and the pre-send `UNVERIFIED` (tests/all/contact_information.rs:288-332), so it is unaffected.

## Steps to Reproduce

1. POST /getContactInformation with body `{}` — the response carries `"VerificationStatus": "UNVERIFIED"` (correct: no passcode has been sent).
2. POST /sendPhoneNumberVerification with body `{}` — 200 with `"Status": "PENDING"` (correct per that member's own documentation).
3. POST /getContactInformation with body `{}` again — the response carries `"VerificationStatus": "PENDING"`, although `GetContactInformationResponse$VerificationStatus` documents "This operation doesn't return PENDING. After you call SendPhoneNumberVerification, the status remains UNVERIFIED until VerifyPhoneNumber succeeds." Expected `"UNVERIFIED"`.
4. Read the outstanding passcode out of the store and POST /verifyPhoneNumber with it — 200 with `"Status": "VERIFIED"`; /getContactInformation then reports `"VERIFIED"`, which is correct, so only the pending window is wrong.
5. POST /putContactInformation with a different PhoneNumber while a passcode is outstanding, then POST /getContactInformation — `"UNVERIFIED"` (correct), confirming the defect is the `Pending`-state arm of `Account::phone_number_verification_status` alone.
