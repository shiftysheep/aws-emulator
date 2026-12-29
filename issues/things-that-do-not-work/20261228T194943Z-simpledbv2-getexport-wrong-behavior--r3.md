Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: d2f0057f92ee40ae3af9a3a10c29cb3741ebf5f1

# The refusal-wording suite's census says its rows span "both members a handler of this service faults", while handlers fault four — and miscounts its own exportArn table

_Filed: 2026-12-28T19:49:43Z_
_Operation: GetExport | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d2f0057f92ee40ae3af9a3a10c29cb3741ebf5f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/refusal_message_wording.rs` is the suite that pins the WORDING of every parameter-value refusal this service answers ("End-to-end HTTP tests for the WORDING of every refusal this service answers", :3). The comment directly above RULE 1's table is the only statement of what that table covers, and it disagrees with the crate it is a census of, in two independent ways:

1. It says the rows span "both members a handler of this service faults" — i.e. exactly two — and repeats that count at :255 ("not only the two a handler can fault"). But FOUR members are faulted by this crate's own handler code through `refusal_message::invalid_parameter_value`: `exportArn` (GetExport), `domainName` (StartDomainExport and ListExports), `s3KeyPrefix` (StartDomainExport) and `s3SseAlgorithm` (StartDomainExport). `s3KeyPrefix` is not a theoretical fourth: it is reachable from the wire and its sentence is asserted by a sibling suite (`tests/all/export_key_prefix_character_classes.rs:40-44`), so the census names two of the members the crate words a refusal for while a third is already exercised elsewhere and a fourth is exercised nowhere.

2. Inside the same sentence it counts GetExport's own rows as "seven forms of value, from 'no ARN at all' to an ARN whose export id is empty", while the `arn_rows` table under it carries EIGHT rows.

Nothing on the wire changes and no row fails: no assertion in the file pins any of these counts, so the census can drift from the table and from the handlers without `cargo test` noticing. The cost is that a reader extending the suite cannot tell from the census which parameter refusals are already exercised here, which are exercised in a sibling suite, and which (the `s3SseAlgorithm` backstop at `src/ops/start_domain_export.rs:195-208`) are exercised nowhere at all.

## Evidence

The census, services/service-com-amazonaws-simpledbv2-simpledbv2/tests/all/refusal_message_wording.rs:104-107:

    /// The rows span both members a handler of this service faults — `GetExport`'s
    /// `exportArn` (seven forms of value, from "no ARN at all" to an ARN whose export id is
    /// empty) and `StartDomainExport`'s `domainName` (each side of the documented 3..255
    /// length bound, and each character class the documented alphabet does not admit).

and again at refusal_message_wording.rs:253-255:

    /// RULE 1, the parameter NAME half: a parameter is named as the API documents it — the
    /// modelled member name with its first character upper-cased — for every member of this
    /// service's three inputs, not only the two a handler can fault.

The members this crate's handlers actually fault with that sentence, one quote each:

* services/service-com-amazonaws-simpledbv2-simpledbv2/src/ops/get_export.rs:179-184 — `InvalidParameterValueException { message: crate::state::refusal_message::invalid_parameter_value(EXPORT_ARN_MEMBER, crate::state::refusal_message::EXPORT_ARN_REQUIREMENT,)` with `const EXPORT_ARN_MEMBER: &str = "exportArn";` (:247)
* services/service-com-amazonaws-simpledbv2-simpledbv2/src/state.rs:858-861 — `Some(refusal_message::invalid_parameter_value(DOMAIN_NAME_MEMBER, &requirement,))` in `domain_name_rejection`, with `const DOMAIN_NAME_MEMBER: &str = "domainName";` (:865)
* services/service-com-amazonaws-simpledbv2-simpledbv2/src/state.rs:901-906 — `(navigates || unusable).then(|| { refusal_message::invalid_parameter_value(S3_KEY_PREFIX_MEMBER, S3_KEY_PREFIX_REQUIREMENT,) })` in `s3_key_prefix_rejection`, with `const S3_KEY_PREFIX_MEMBER: &str = "s3KeyPrefix";` (:910) — called by `StartDomainExport` at src/ops/start_domain_export.rs:253-263
* services/service-com-amazonaws-simpledbv2-simpledbv2/src/ops/start_domain_export.rs:198-206 — `InvalidParameterValueException { message: crate::state::refusal_message::invalid_parameter_value(S3_SSE_ALGORITHM_MEMBER, &format!("be one of [{}]", ...))` with `const S3_SSE_ALGORITHM_MEMBER: &str = "s3SseAlgorithm";` (:486)

That the third of those is a real, wire-reachable refusal of this service is pinned by a sibling suite, services/service-com-amazonaws-simpledbv2-simpledbv2/tests/all/export_key_prefix_character_classes.rs:40-44:

    const REFUSAL: &str = "Found invalid value for parameter S3KeyPrefix. S3KeyPrefix must be a \
                           relative object-key prefix: free of ASCII control characters, which \
                           an object key cannot carry, and of a leading '/' or a '.' or '..' \
                           path element, each of which would compose a key outside the prefix \
                           the export was asked for";

The second miscount: `arn_rows` (refusal_message_wording.rs:116-146) carries eight rows, not seven — "no ARN prefix at all" (:117), "the recorded malformed value" (:119-121), "another service's namespace" (:122-125), "an empty partition field" (:126-129), "too few ARN fields" (:130-133), "no export path element" (:134-137), "a path element merely ending in 'export'" (:138-141), "an empty export id" (:142-145).

Test coverage: every row is driven through `refusal_message(...)` (:80-99), which asserts the status, the error shape and the message of each row; it asserts no count of rows and no count of members, which is why the census can state any number without a test failing.

## Steps to Reproduce

1. Open services/service-com-amazonaws-simpledbv2-simpledbv2/tests/all/refusal_message_wording.rs and read the census at lines 104-107 ("The rows span both members a handler of this service faults") and its repeat at lines 253-255 ("not only the two a handler can fault").
2. Grep this crate's source for the sentence helper the census is about: `rg 'refusal_message::invalid_parameter_value' services/service-com-amazonaws-simpledbv2-simpledbv2/src` — four distinct members are faulted (src/ops/get_export.rs:181 `exportArn`, src/ops/start_domain_export.rs:200 `s3SseAlgorithm`, src/state.rs:858 `domainName`, src/state.rs:902 `s3KeyPrefix`), not two.
3. Confirm the `s3KeyPrefix` refusal is wire-reachable and already asserted by a sibling suite: services/service-com-amazonaws-simpledbv2-simpledbv2/tests/all/export_key_prefix_character_classes.rs:40-44 and its wire assertions at :139-156.
4. Count the `arn_rows` table at refusal_message_wording.rs:116-146: eight rows, while the census in the same sentence says "seven forms of value".
5. Run `cargo test -p service-com-amazonaws-simpledbv2-simpledbv2 --test all`: every row of the suite passes, because `refusal_message` (:80-99) pins each row's status, shape and message but no count, so neither miscount fails anything.
