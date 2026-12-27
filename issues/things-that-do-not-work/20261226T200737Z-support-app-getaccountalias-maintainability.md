Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.supportapp#SupportApp
Issue-Commit: 35ef80de1f0dc52336163578e3625ff89c825ddd

# Replace the hand-rolled camel-to-kebab conversion in control_path with heck, already in Cargo.lock

_Filed: 2026-12-26T20:07:37Z_
_Operation: GetAccountAlias | Class: maintainability_

> _Note: this issue was identified against the code base at commit `35ef80de1f0dc52336163578e3625ff89c825ddd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state/authorization.rs` derives each operation's modelled `@http` URI by hand-rolling a camelCase-to-kebab-case conversion: a `char_indices` loop that inserts a `-` before every non-leading ASCII uppercase character and lowercases each character through `char::to_lowercase`. That span is exactly what `heck`'s `ToKebabCase` does, and `heck` is already resolved in the workspace `Cargo.lock`. The crate already takes a direct third-party dependency for precisely this kind of reason (`regress = "0.10.5"`, declared in its own `Cargo.toml` with a comment explaining that the declared-`@pattern` reading belongs to a real engine rather than to a hand-written approximation), so the same argument applies to the casing span: hand-rolled case conversion is a reading this crate holds of its own, and it is the one thing the ARN every authorization decision is taken against is built from (`operation_resource_arn` -> `emulator_arn(ACTION_PREFIX, region, &control_path(operation))`), which is why `authorization.rs` has to carry a 10-entry hand-kept catalog of modelled URIs in its test module to pin it. Replacing the loop with the crate's conversion changes no response and no test: the existing unit test already asserts the derived path for every one of the service's ten operations.

## Evidence

Hand-rolled span — services/service-com-amazonaws-supportapp-supportapp/src/state/authorization.rs:104-113:
```rust
fn control_path(operation: &str) -> String {
    let mut path = String::from(CONTROL_PATH_PREFIX);
    for (index, character) in operation.char_indices() {
        if character.is_ascii_uppercase() && index != 0 {
            path.push('-');
        }
        path.extend(character.to_lowercase());
    }
    path
}
```
Its own doc comment states the rule it is re-implementing — authorization.rs:101-103: "The modelled URI `operation` is bound to: `/control/` plus the operation name with each word lowercased and hyphen-separated, which is how this service's model spells every one of its ten `@http` URIs".

The crate already in Cargo.lock that states that rule — Cargo.lock:6368-6372:
```
[[package]]
name = "heck"
version = "0.5.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
```
(`heck` 0.4.1 is also present, Cargo.lock:6362-6366.)

Precedent in this same crate for declaring such a dependency rather than hand-rolling the reading — services/service-com-amazonaws-supportapp-supportapp/Cargo.toml:39-43:
```
# The ECMAScript-syntax regex engine this service evaluates a declared `@pattern` with: a
# Smithy `@pattern` is an ECMA-262 expression, and the members whose expression the request
# boundary's own engine cannot apply are held to the declared text itself
# (`src/state/declared_pattern.rs`).
regress = "0.10.5"
```

Test coverage that must stay unchanged — services/service-com-amazonaws-supportapp-supportapp/src/state/authorization.rs:370-388, `the_resource_is_the_operations_modelled_uri`, which walks the 10-entry `MODELLED_URIS` catalog (authorization.rs:333-365) and asserts `control_path(operation) == uri` and `operation_resource_arn("us-west-2", operation)` for every bound operation; the derived path for all ten names (`GetAccountAlias` -> `/control/get-account-alias`, `RegisterSlackWorkspaceForOrganization` -> `/control/register-slack-workspace-for-organization`, …) is identical under the crate's conversion, so every response and every assertion is unaffected.

## Steps to Reproduce

1. Open services/service-com-amazonaws-supportapp-supportapp/src/state/authorization.rs and read `control_path` at lines 104-113: the camelCase-to-kebab-case conversion is written out as a `char_indices` loop.
2. Read its doc comment at lines 101-103, which states the rule being re-implemented ('the operation name with each word lowercased and hyphen-separated').
3. Grep Cargo.lock for `name = "heck"` (lines 6362 and 6368): the crate that already provides that conversion (`ToKebabCase`) is resolved in the workspace lockfile.
4. Read services/service-com-amazonaws-supportapp-supportapp/Cargo.toml:39-43: this crate already declares a direct third-party dependency (`regress`) rather than hand-rolling the corresponding reading, so the lockfile crate is reachable the same way.
5. Run the crate's existing test `the_resource_is_the_operations_modelled_uri` (authorization.rs:370-388) before and after swapping the loop for the crate conversion: all ten derived URIs and ARNs are identical, so no response and no test changes.
