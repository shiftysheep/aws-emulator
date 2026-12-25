Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.uxc#AWSAccountUXSetting
Issue-Commit: e03657922c6d7cbc3ad904464e8ab7ee3f68b43a

# The front door re-reads the RAW request body, so a gzipped body loses the documented `null` reset and escapes the non-object refusal

_Filed: 2026-12-24T12:30:54Z_
_Operation: UpdateAccountCustomizations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e03657922c6d7cbc3ad904464e8ab7ee3f68b43a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This service's front door reads the request body a SECOND time, outside the protocol's own reader, to carry two facts to the handler: which top-level members the request sent as an explicit JSON `null` (`members_sent_as_null`), and whether the body is a JSON document that is not an object (`non_object_document`). Both take the bytes as they ARRIVED (`req.body().bytes()`), not the bytes the codec was handed.

The framework's protocol reader undoes the `content-encoding` a client applied before handing the body to the codec (quoted below from the shared module written for exactly this re-reading problem). So for a request whose body travelled gzipped:

1. `members_sent_as_null` runs `serde_json::from_slice` over the GZIP OCTETS, which are not a JSON object, and returns an empty list. `sent_as_null(ctx, "visibleServices")` is then `false`, so the handler takes the `else if let Some(services) = input.visible_services` branch — i.e. it treats `{"visibleServices": null}` as an OMITTED member ("stored value unchanged") instead of the documented reset. The call still answers 200, and the body reports the stale, still-configured list: the caller is told the setting it asked to reset is intact. What the service does with the request follows from how the body travelled rather than from what the request says.
2. `non_object_document` likewise sees gzip octets, fails to parse them, and returns `None` — so a gzipped body carrying the literal document `null` (the one non-object document the codec reads as "a structure with every member absent") is no longer placed as a body refusal and is served as an empty update, which is precisely the escape the crate already closed for the uncompressed form.

The repo already carries the one reading that fixes both: `service_common::transport_decoded_body::decoded(req)`, from a crate this file already imports (`service-common` is a path dependency, and `src/service.rs:111` already uses `service_common::front_door`).

## Evidence

The shared rule this re-reading breaks — services/common/src/transport_decoded_body.rs:7-19:
  "//! Several services put a request layer in front of their application code that reads the
   //! body AGAIN: to name the member a failed read choked on, to see which members a request
   //! stated, ... The protocol's reader undoes the content coding a client applied before it
   //! hands the body to the codec, because `content-encoding` says how the body travelled
   //! rather than what it says — so a second reader that takes the raw bytes reads a compressed
   //! body as if the compressed bytes were the document, and reports whatever reading THOSE
   //! yields. What such a layer states then follows from how the body travelled instead of from
   //! what the request says, which is the one thing a transport coding may not change."
and its replacement, services/common/src/transport_decoded_body.rs:109-114:
  "pub fn decoded(req: &RtRequest) -> Option<Cow<'_, [u8]>> { let body = req.body().bytes()?; if !declares_gzip(req) { return Some(Cow::Borrowed(body)); } ... }"
That `decoded` IS what the codec sees is stated at services/service-com-amazonaws-bcmrecommendedactions-awsbillingandcostmanagementrecommendedactions/src/service.rs:260-267: "The body is read here the way the read that FAILED read it: through the shared reading of a request's body with the content codings it TRAVELLED under undone ([`service_common::transport_decoded_body`]), which is the body `deserialize_input` above hands the codec."

This crate's two raw re-reads — services/service-com-amazonaws-uxc-awsaccountuxsetting/src/service.rs:335-342:
  "fn members_sent_as_null<O: Operation>(req: &RtRequest) -> Vec<String> {
       let Some(bytes) = req.body().bytes() else { return Vec::new(); };
       let Ok(serde_json::Value::Object(body)) = serde_json::from_slice::<serde_json::Value>(bytes) else { return Vec::new(); }"
and services/service-com-amazonaws-uxc-awsaccountuxsetting/src/service.rs:471-477:
  "fn non_object_document(input_schema: &Schema, req: &RtRequest) -> Option<ProtocolError> { ... let bytes = req.body().bytes()?; match serde_json::from_slice::<serde_json::Value>(bytes) { Ok(serde_json::Value::Object(_)) | Err(_) => None, ..."

The behaviour this silently drops — the model sentence (`smithy_query(query="doc", shape="UpdateAccountCustomizations")`, reproduced at src/ops/update_account_customizations.rs:64-66): "To reset a setting to its default behavior, set the value to null for visible Regions and visible services, or none for account color." — and the handler that depends on the raw read for it, src/ops/update_account_customizations.rs:220-221: "let reset_services = crate::service::sent_as_null(ctx, VISIBLE_SERVICES);" with src/ops/update_account_customizations.rs:291-295: "if reset_services { record.reset_visible_services(); } else if let Some(services) = input.visible_services { record.set_visible_services(services); }".

Test coverage exists only for the UNCOMPRESSED form: tests/all/list_setting_reset.rs:94-122 drives the reset with plain `json!({"visibleServices": null})`, and tests/all/non_object_body_refusal.rs:43-65 sends the raw bytes `b"null"` ("The one document the JSON codec reads rather than failing on") uncompressed. No case sends a `content-encoding: gzip` body, so neither escape is caught.

## Steps to Reproduce

1. PATCH /v1/account-customizations with the plain body {"visibleServices":["s3"]} and observe 200 with visibleServices ["s3"] stored.
2. PATCH /v1/account-customizations again with header `content-encoding: gzip` and a body that is the gzip stream of {"visibleServices":null}.
3. Expected (the model's reset form): 200 whose body carries no visibleServices member, and a following GET /v1/account-customizations reporting no visibleServices.
4. Actual: `members_sent_as_null` (src/service.rs:335-342) parses the gzip octets, finds no JSON object, and reports no null member, so `reset_services` is false and the member is treated as omitted — the response and the following GET both still report visibleServices ["s3"].
5. Same path for the body refusal: PATCH with `content-encoding: gzip` and the gzip stream of the literal document `null`. Expected the HTTP 400 `BadRequestException` tests/all/non_object_body_refusal.rs pins for the uncompressed `null`; actual is a 200 empty update, because `non_object_document` (src/service.rs:471-477) parsed the gzip octets, got `Err(_)`, and returned None.
