Issue-Severity: HIGH
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.account#Account
Issue-Commit: f61bdc0bdd6aa34ac89199dee7b56da79c76b973

# ConfigurationRequest StartedAt/CompletedAt are serialized as epoch-seconds numbers although the model declares @timestampFormat("date-time")

_Filed: 2026-12-28T07:13:47Z_
_Operation: GetMpaConfiguration | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f61bdc0bdd6aa34ac89199dee7b56da79c76b973`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetMpaConfiguration` reports the account's configuration request through `ConfigurationRequestDetails`, whose `StartedAt` and `CompletedAt` members target `com.amazonaws.account#IsoTimestamp` — a shape the model marks `@timestampFormat("date-time")`, and whose member documentation says the value is "in ISO 8601 format". The struct is produced by the plain `#[smithy_macros::smithy(shape = ...)]` derive, which (as THIS crate documents at length for the sibling shape beside it) never chains the modelled format onto the member schema it emits. The JSON codec reads the format off the member schema and otherwise falls back to the restJson1 default, epoch seconds — so both instants go out as JSON NUMBERS (e.g. `1792638609.645`) where the model requires an RFC 3339 string. That is not a different rendering of one value, it is a different JSON type: an SDK deserializing a `date-time` member rejects a number, so every `GetMpaConfiguration` answer that carries a configuration request is unparseable by a generated client.

The same crate already knows and fixes this for the other `date-time` member it serves: `GetAccountInformationOutput` abandons the derive and writes its member schemas out by hand purely to chain `.with_timestamp_format(TimestampFormat::DateTime)` onto `AccountCreatedDate`, with a note explaining exactly this failure mode, and `tests/all/account_information_wire_fidelity.rs` pins the RFC 3339 string for it. `ConfigurationRequestDetails` — same crate, same `types/` directory, same trait in the model — got no such treatment, and the crate's own integration test reads the field back as a number (`as_f64()`), which is the proof the response is wrong rather than an argument that it might be.

`GetPrimaryEmailUpdateStatusResponse$UpdatedAt` is NOT affected: it targets `smithy.api#Timestamp` with no declared format, so epoch seconds is correct there. `ConfigurationRequestDetails` is the only other timestamp-bearing output shape this service serves.

## Evidence

MODEL (the trait and the sentence):
- `smithy_query(query="shape", shape="IsoTimestamp")` → `{"shape_id": "com.amazonaws.account#IsoTimestamp", "type": "timestamp", "timestampFormat": "date-time"}`
- `smithy_query(query="shape", shape="ConfigurationRequestDetails")` → `"StartedAt": {"target": "IsoTimestamp", "timestampFormat": "date-time", "type": "timestamp", "doc": "<p>The date and time when the request started, in ISO 8601 format.</p>"}` and `"CompletedAt": {"target": "IsoTimestamp", "timestampFormat": "date-time", ... "doc": "<p>The date and time when the request ended, in ISO 8601 format. This member is omitted while the request is pending.</p>"}`

THE CODE THAT DOES THE OPPOSITE — services/service-com-amazonaws-account-account/src/ops/types/get_mpa_configuration_types.rs:27-38:
```
#[smithy_macros::smithy(shape = "com.amazonaws.account#ConfigurationRequestDetails")]
#[derive(Debug, Clone, Default)]
pub struct ConfigurationRequestDetails {
    ...
    pub started_at: Option<::aws_smithy_types::DateTime>,
    pub completed_at: Option<::aws_smithy_types::DateTime>,
}
```
(no `.with_timestamp_format(..)` anywhere in the file; `grep -r "TimestampFormat" src/ops/types` matches ONLY `get_account_information_types.rs`)

THE SIBLING IN THE SAME CRATE THAT APPLIES THE RULE — services/service-com-amazonaws-account-account/src/ops/types/get_account_information_types.rs:27-34 and :98-99:
```
/// and the derive does not carry that trait onto the member schemas it emits. The JSON
/// codec reads the format off the member schema
/// (`vendor/smithy-schema-server/src/json.rs`, `write_timestamp`) and otherwise falls
/// back to the restJson1 default, epoch seconds — so the creation instant would go out
/// as `1792638609.645` where the model (and every SDK's generated deserializer for a
/// `date-time` member) requires an RFC 3339 string.
...
        // The one chain call the vendored codegen omits; see the note above.
        .with_timestamp_format(::aws_smithy_schema::traits::TimestampFormat::DateTime);
```

THE CODEC — vendor/smithy-schema-server/src/json.rs:518:
```
        let format = timestamp_format(schema.timestamp_format().map(|t| t.format()));
```

WHAT THE WIRE CARRIES TODAY, from this crate's own suite — services/service-com-amazonaws-account-account/tests/all/account_settings.rs:1136-1140 and :1162-1165:
```
        assert!(
            request["StartedAt"].as_f64().is_some_and(|at| at > 0.0)
                && request["CompletedAt"].is_null(),
...
        assert!(
            settled["CompletedAt"].as_f64().is_some_and(|at| at > 0.0),
```
`as_f64()` succeeds only for a JSON number, so the response body carries epoch seconds. The rule the crate states for the other member is pinned at tests/all/account_information_wire_fidelity.rs:13-17: "A timestamp member whose model declares `@timestampFormat(\"date-time\")` is serialized as an RFC 3339 date-time STRING naming the stored instant, never as the protocol's default epoch-seconds number." Fixing this requires updating the two `as_f64()` assertions in account_settings.rs to the string form that suite already asserts.

## Steps to Reproduce

1. POST /putMpaConfiguration with `{"MpaApprovalTeamArn": "arn:aws:mpa:us-east-1:000000000000:approval-team/root-access", "ProtectedActionsVersion": "V1"}` (answers 202 and records a PENDING configuration request).
2. POST /getMpaConfiguration with an empty body.
3. Read `ConfigurationRequest.StartedAt` in the response body: it is a JSON number of epoch seconds (e.g. `1792638609.645`), not the RFC 3339 string the model's `@timestampFormat("date-time")` on `com.amazonaws.account#IsoTimestamp` requires.
4. Wait for the clock-owed approval and call /getMpaConfiguration again: `ConfigurationRequest.CompletedAt` is a number the same way.
5. Compare with POST /getAccountInformation, whose `AccountCreatedDate` — the same modelled trait, hand-wired in get_account_information_types.rs — comes back as an RFC 3339 string.
