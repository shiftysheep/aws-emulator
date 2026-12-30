Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Commit: 88bf2256d1ecad9c90e36798c07bfd70c35147df

# The conditional sessionUri refusal writes "Value null at 'sessionUri'", the value half this crate withholds for that member everywhere else

_Filed: 2026-12-28T13:16:57Z_
_Operation: GetOAuthToken | Class: error-response_

> _Note: this issue was identified against the code base at commit `88bf2256d1ecad9c90e36798c07bfd70c35147df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

When `grantType` is AUTHORIZATION_CODE and `sessionUri` is absent, GetOAuthToken authors its own ValidationException message through `crate::state::missing_member_message("sessionUri", "grantType is AUTHORIZATION_CODE")`, which renders the clause as `Value null at 'sessionUri' failed to satisfy constraint: ...`.

This crate has ONE stated rule for how a refusal about `sessionUri` is worded: the member is credential material, so a clause about it states NO value — neither the bytes the request carried nor the `null` an absent member is written with. The rule is implemented in `service::withholds_submitted_value` (which names exactly `sessionUri` and `customState`) and is pinned by this crate's own test for the sibling route, including the case "no handle at all", where the clause for an absent `sessionUri` reads `Value at 'sessionUri' failed to satisfy constraint: Member must not be null` and the test asserts the message does not contain the substring `Value null`.

So the SAME member, absent, is refused two different ways by this one crate: `Value at 'sessionUri' ...` when the framework renders it (CompleteOAuthSessionBinding, and every framework-rendered refusal of this plane), and `Value null at 'sessionUri' ...` when GetOAuthToken's handler renders it for the conditional requirement. A client (or a test) matching the refusal clause of this plane gets one shape from one route and another from the other.

No test pins the handler-authored text: the only test covering this path asserts the `reason` is MISSING_REQUIRED_FIELD and that `message` is non-empty, so correcting the clause to the crate's own `Value at '<member>'` form leaves every existing assertion passing.

## Evidence

The rule, src/service.rs:164-183:
```
/// Whether a refusal about the input member `member_path` states the value the request carried
/// there.
///
/// The value is withheld for the members whose value is CREDENTIAL material, because an error
/// body — and every log and trace that body reaches — is no place for one:
///
/// * `sessionUri`, the consent session's handle, which is a bearer value; ...
fn withholds_submitted_value(member_path: &str) -> bool {
    ...
    matches!(member, "sessionUri" | "customState")
}
```

The rule as this crate's test pins it for the same member on the sibling route — tests/all/session_handle_refusals.rs:18-21 (module doc): "a boundary refusal about that member states the member and the requirement and NO value — neither the bytes the request carried nor the `null` an absent member is written with — because the handle is credential material"; tests/all/session_handle_refusals.rs:258-263 (the case for an absent member):
```
        Case {
            name: "no handle at all",
            request: json!({}),
            submitted: None,
            requirements: vec!["Member must not be null".to_string()],
        },
```
asserted at tests/all/session_handle_refusals.rs:286-296:
```
            let clause =
                format!("Value at 'sessionUri' failed to satisfy constraint: {requirement}");
            assert!(message.contains(&clause), ...);
        assert!(
            !message.contains(QUOTED_VALUE_HALF) && !message.contains("Value null"),
            "case {name:?}: the clause must state no value, got {message:?}"
        );
```

The code that breaks it — src/state.rs:803-807:
```
/// How an absent member another member's value makes required is refused, in the wording a
/// validation failure carries: the member, and what makes it required.
pub fn missing_member_message(member: &str, required_by: &str) -> String {
    format!("1 validation error detected: Value null at '{member}' failed to satisfy constraint: Member must not be null when {required_by}")
}
```
called with that member at src/ops/get_o_auth_token.rs:250-258:
```
            let Some(session_uri) = input.session_uri.clone() else {
                return Err(validation_exception(
                    crate::state::missing_member_message(
                        "sessionUri",
                        "grantType is AUTHORIZATION_CODE",
                    ),
                    crate::state::MISSING_REQUIRED_FIELD,
                ));
            };
```

Test coverage of the GetOAuthToken path: tests/all/token_cache.rs:701-710 (case "the consent grant with no session named", reason "MISSING_REQUIRED_FIELD") with assertions at tests/all/token_cache.rs:725-734 — only the `reason` and a non-empty `message` are checked, so the clause wording is unpinned.

## Steps to Reproduce

1. Create a pool and an OAuth credential provider whose allowedGrantTypes contains AUTHORIZATION_CODE on the control plane; wait for READY.
2. POST /oauth2/token with {"credentialProviderArn": <that ARN>, "grantType": "AUTHORIZATION_CODE"} and no sessionUri. The 400 body's message is "1 validation error detected: Value null at 'sessionUri' failed to satisfy constraint: Member must not be null when grantType is AUTHORIZATION_CODE".
3. POST /CompleteOAuthSessionBinding with an empty body {}. The 400 body's message is "1 validation error detected: Value at 'sessionUri' failed to satisfy constraint: Member must not be null" — the same member, absent, with no "Value null" half.
4. Compare the two clauses against src/service.rs:179-183, which withholds the value half for `sessionUri`, and against tests/all/session_handle_refusals.rs:293-296, which asserts a refusal about this member never contains "Value null".
