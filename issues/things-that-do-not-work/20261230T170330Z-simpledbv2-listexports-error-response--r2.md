Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: 2854cd555f57cc45b761ac157983546644c1b52e

# refusal_message.rs states that "nothing a caller sent is reflected back out of this service", while two of this crate's own answer paths echo caller text verbatim

_Filed: 2026-12-30T17:03:30Z_
_Operation: ListExports | Class: error-response_

> _Note: this issue was identified against the code base at commit `2854cd555f57cc45b761ac157983546644c1b52e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state/refusal_message.rs` is this crate's single statement of how the service words what it says back to a caller (`src/state.rs:30-31`: "The sentences this service refuses a request with, stated in ONE place so no two handlers word the same refusal differently"). Its module header closes the rule with a claim about the WHOLE service, not just the sentences under it: "so nothing a caller sent is reflected back out of this service".

Two answer paths of this same crate do exactly that, each with its own doc recording that it does so deliberately:

1. The 2009-04-15 query API's refusal renderer, `src/service/sdb_query_api/envelope.rs:220-226`, interpolates the caller's own value into the `<Message>` (`Value ("{value}") for parameter {parameter} is invalid.`), and is reached with caller text from four places in this crate (`DomainName`, `ItemName`/attribute names and values, `MaxNumberOfDomains`, `SignatureVersion`/`SignatureMethod`). The same envelope echoes the caller's `Action` (`invalid_action`) and the caller's `Version` (`no_such_version`), and `conditional_check_failed_value` echoes the attribute name plus both the stored and the expected value.
2. On the MODELLED surface, the failure an export reports is composed with the caller's bucket and the key built from the caller's `s3KeyPrefix`, and `GetExport` publishes it as `failureMessage` (`src/ops/get_export.rs:229-231`).

So one of the two statements is false, and the false one is the only place a reader learns the rule from: a contributor adding a refusal to this crate reads "nothing a caller sent is reflected back out of this service" and then finds the crate's other refusal renderer, and a modelled response member, doing the opposite on purpose. Nothing on the wire changes — the query-API echo is pinned by several suites and is what that API publishes — so the divergence is invisible at test time, exactly like the already-filed CONFLICT_MESSAGE header contradiction in this same file.

Same rule, same module, one more side worth noting while fixing: `src/ops/start_domain_export.rs:503-507` states for that operation's audit record that "Only wire metadata and server-minted identifiers go in — never the request's own bucket, key prefix or `clientToken`", while the run that same handler awaits writes both into a tracing record at `src/state/domain_export_run.rs:200-206` (`bucket = %bucket, key = %key`), where the key carries the caller's `s3KeyPrefix` verbatim.

`ListExports` is named as the operation because `refusal_message` is a shared module reached by all three handlers, and `ListExports`'s handler calls it twice (`src/ops/list_exports.rs:184-190` and `:230`); the other two operations already carry an open issue of this class.

## Evidence

The claim, services/service-com-amazonaws-simpledbv2-simpledbv2/src/state/refusal_message.rs:23-25:

    //! No sentence here interpolates a value the request supplied: the requirement, or the
    //! resource, is what the caller has to fix, never the one value that missed it, so
    //! nothing a caller sent is reflected back out of this service.

and the scope that claim is made under, services/service-com-amazonaws-simpledbv2-simpledbv2/src/state.rs:30-31:

    /// The sentences this service refuses a request with, stated in ONE place so no two
    /// handlers word the same refusal differently.

Side 1 — the crate's OTHER refusal renderer, services/service-com-amazonaws-simpledbv2-simpledbv2/src/service/sdb_query_api/envelope.rs:215-226:

    /// The refusal for a parameter whose value this API does not admit, worded as the API
    /// words it: the value, the parameter it was given for, and why it is not valid.
    ...
    pub fn invalid_parameter_value(parameter: &str, value: &str, reason: &str) -> QueryApiError {
        QueryApiError {
            status: CLIENT_ERROR_STATUS,
            code: "InvalidParameterValue",
            message: format!("Value (\"{value}\") for parameter {parameter} is invalid. {reason}"),

reached with caller text at src/service/sdb_query_api.rs:355-367 (`envelope::invalid_parameter_value(DOMAIN_NAME_PARAMETER, value, ...)`), src/service/sdb_query_api.rs:385-396 (`within_text_bound(parameter, value)`), src/service/sdb_query_api/domains.rs:179-187 (`MAX_NUMBER_OF_DOMAINS_PARAMETER, requested`) and src/service/sdb_query_api/signature_version_2.rs:230-234 (`SIGNATURE_VERSION_PARAMETER, version`); plus envelope.rs:109-115 `message: format!("The action {action} is not valid for this web service.")`, envelope.rs:132-138 `message: format!("The requested version ({version}) is not valid.")` and envelope.rs:300-313 `"Conditional check failed. Attribute ({name}) value is ({actual}) but was expected ({expected})"`.

Side 2 — the MODELLED surface, services/service-com-amazonaws-simpledbv2-simpledbv2/src/state/domain_export_run.rs:119-127 and :141-155:

    /// The failure for a bucket the object store answered that it does not hold.
    fn no_such_bucket(bucket: &str) -> Self {
        Self {
            code: "NoSuchBucket".to_string(),
            message: Self::sentence(&format!(
                "the specified bucket {bucket} does not exist."
            )),

    let refusal = format!("the object {key} of bucket {bucket} was refused with {code}");

where `key` is the export's key space, which reproduces the caller's `s3KeyPrefix` verbatim (src/state.rs:370-380: "The caller's prefix is reproduced VERBATIM — never trimmed, never normalised"), and `GetExport` publishes that sentence to the caller, src/ops/get_export.rs:229-231:

                failure_message: export
                    .reported_failure()
                    .map(|failure| failure.message.clone()),

Same rule, the audit side — services/service-com-amazonaws-simpledbv2-simpledbv2/src/ops/start_domain_export.rs:503-507:

    /// Emitted at INFO so it survives the emulator's default log filtering. Only wire
    /// metadata and server-minted identifiers go in — never the request's own bucket, key
    /// prefix or `clientToken`, and never the emulator's own credentials.

versus services/service-com-amazonaws-simpledbv2-simpledbv2/src/state/domain_export_run.rs:199-206, written by the run that same handler awaits:

            ObjectRead::Unanswered => {
                ::tracing::warn!(
                    bucket = %bucket,
                    key = %key,

Test coverage: the echo is PINNED on the query-API side, so the behaviour is not what is wrong — tests/all/simpledb_query_api.rs:1024, :1038, :1049, :1147, :1158-1178, tests/all/indexed_parameter_group_reading.rs:149, tests/all/sdb_signature_version_2_reached_endpoint.rs:541, :621 and tests/all/sdb_empty_credential_fields.rs:86, :99 all assert messages of the form `Value ("…") for parameter … is invalid.` with the caller's own value in them. On the modelled side tests/all/refusal_message_wording.rs asserts the value-free sentences of refusal_message.rs, and tests/all/export_failure_belongs_to_a_failed_export.rs:100-105 seeds its own failure text (`"the specified bucket does not exist."`, with no bucket name) rather than driving `ExportFailure::no_such_bucket`, so no test in this crate asserts where a sentence's text may come from — which is why the header clause can contradict both paths without a test failing.

## Steps to Reproduce

1. Open services/service-com-amazonaws-simpledbv2-simpledbv2/src/state/refusal_message.rs and read the module header's last rule (lines 23-25): "No sentence here interpolates a value the request supplied … so nothing a caller sent is reflected back out of this service."
2. Open src/service/sdb_query_api/envelope.rs:220-226 and read the crate's other refusal renderer: `message: format!("Value (\"{value}\") for parameter {parameter} is invalid. {reason}")` — the caller's own value, verbatim, in the sentence.
3. Grep the crate for its callers: `rg 'invalid_parameter_value\(' services/service-com-amazonaws-simpledbv2-simpledbv2/src/service` — four call sites pass caller text (DomainName, ItemName/attribute text, MaxNumberOfDomains, SignatureVersion/SignatureMethod), and envelope.rs also echoes the caller's `Action` (:113) and `Version` (:136).
4. Confirm the modelled surface echoes caller text too: src/state/domain_export_run.rs:119-127 and :141-155 compose `failureMessage` from the caller's bucket and from the key built on the caller's `s3KeyPrefix` (src/state.rs:375-380), and src/ops/get_export.rs:229-231 answers that sentence as `failureMessage`.
5. Confirm nothing fails: run `cargo test -p service-com-amazonaws-simpledbv2-simpledbv2 --test all` — the query-API suites assert the echoed value (tests/all/simpledb_query_api.rs:1024 onwards) and the modelled suite asserts the value-free sentences, so both sides pass while the header clause that covers "this service" is false for everything outside refusal_message.rs.
