Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.batch-get-iterable-forms-duplicate-item-identifiers-rejected glue.batch-get-iterable-forms-malformed-asset-identifier-not-found glue.batch-get-iterable-forms-name-over-256-chars-rejected
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.batch-get-iterable-forms-duplicate-item-identifiers-rejected|run#10|AssertionError|assert errors == [
Issue-Key: glue.batch-get-iterable-forms-malformed-asset-identifier-not-found|run#9|AssertionError|assert control.get("Errors") == [
Issue-Key: glue.batch-get-iterable-forms-name-over-256-chars-rejected|run#8|AssertionError|assert got["Errors"] == [{"Code": "404", "ItemIdentifier": _ITEM, "Message": "Item not found"}], (
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: df9d9129549f62140befda8b8092af5ce877efe3

# Glue BatchGetIterableForms reports a missing item with Code 'EntityNotFoundException' and an identifier-suffixed message instead of Code '404' / 'Item not found'

> _Note: this issue was identified against the code base at commit `df9d9129549f62140befda8b8092af5ce877efe3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetIterableForms

## Description
One net-new cause on the Glue metadata-catalog (asset) iterable-forms surface.

Cause 1 of 1: the per-item entries BatchGetIterableForms returns in `Errors` carry the wrong `Code` and the wrong `Message` text.

AWS: Smithy declares BatchGetIterableForms with output members Items (IterableFormItemList) and Errors (ItemErrorList of ItemError{ItemIdentifier, Code, Message}); ItemError.Code targets the plain string ItemErrorCode, so the model does not enumerate the value — recorded behavior only. The recordings show that for an asset that exists and an IterableFormName that resolves, an ItemIdentifier the asset does not carry is NOT a top-level refusal: the call answers HTTP 200 with `Items: []` and one `Errors` entry per requested item, whose fixed text is `Code` = "404" and `Message` = "Item not found" — the only variable part of the entry is `ItemIdentifier`, echoed from the request's ItemIdentifiers. The message carries NO identifier suffix. The same shape is returned whether one item or several distinct items are requested.

Emulator: the call does answer 200 with `Items: []`, but each error entry reads `{'ItemIdentifier': '<id>', 'Code': 'EntityNotFoundException', 'Message': 'Item not found: <id>'}` — the per-item `Code` is populated with the top-level exception shape name instead of the HTTP-style "404", and the identifier is appended to the message text.

Why: a client branching on the per-item outcome of a batch read matches `Code == "404"` (and in general treats a per-item code as an HTTP-style status, not a top-level Glue exception shape name). Against the emulator that branch never fires, so a merely-absent item is either reported as an unhandled condition or mistaken for a top-level EntityNotFoundException on the asset itself; the appended identifier also breaks any exact-text comparison on the message.

Fix: the BatchGetIterableForms handler's per-item error construction (services/service-com-amazonaws-glue-awsglue — the batch_get_iterable_forms op), where the ItemError is built: emit Code "404" and Message "Item not found" with ItemIdentifier echoed from the request, rather than reusing the EntityNotFoundException shape name and formatting the identifier into the message.

Related but NOT covering this: open issue 20261216T225108Z-glue-asset-attachment-identifiers-clienttoken-idempotency-iterable-forms.md (its Cause 5) addresses iterable-form NAME resolution refusals on PutAttachment/DeleteAttachment; it says nothing about the BatchGetIterableForms per-item Errors entries, and the three checks here are not owned by it.

Traces: glue.batch-get-iterable-forms-duplicate-item-identifiers-rejected, glue.batch-get-iterable-forms-malformed-asset-identifier-not-found, glue.batch-get-iterable-forms-name-over-256-chars-rejected — all three stop at this same first assertion, on the positive control that precedes the refusal cases they were written for.

## Evidence
glue.batch-get-iterable-forms-duplicate-item-identifiers-rejected — requesting ItemIdentifiers=['order_id','amount','placed_on'] on an existing amazon::ReferenceLink asset for IterableFormName='columns' returned Errors (sorted) = [{'ItemIdentifier': 'amount', 'Code': 'EntityNotFoundException', 'Message': 'Item not found: amount'}, {'ItemIdentifier': 'order_id', 'Code': 'EntityNotFoundException', 'Message': 'Item not found: order_id'}, {'ItemIdentifier': 'placed_on', 'Code': 'EntityNotFoundException', 'Message': 'Item not found: placed_on'}]; AWS returns [{'ItemIdentifier': 'amount', 'Code': '404', 'Message': 'Item not found'}, ... one such entry per identifier].

glue.batch-get-iterable-forms-malformed-asset-identifier-not-found — the control read with ItemIdentifiers=['order_id'] reported [{'ItemIdentifier': 'order_id', 'Code': 'EntityNotFoundException', 'Message': 'Item not found: order_id'}]; expected [{'ItemIdentifier': 'order_id', 'Code': '404', 'Message': 'Item not found'}].

glue.batch-get-iterable-forms-name-over-256-chars-rejected — the control read with ItemIdentifiers=['shipment_id'] reported [{'ItemIdentifier': 'shipment_id', 'Code': 'EntityNotFoundException', 'Message': 'Item not found: shipment_id'}]; expected [{'Code': '404', 'ItemIdentifier': 'shipment_id', 'Message': 'Item not found'}].

Fixed vs variable text: "Item not found" is the entry's fixed Message in full (no suffix); "404" is the entry's fixed Code; ItemIdentifier is the only value taken from the request. Items is [] in all three recordings, which the emulator matches.

## Steps to Reproduce
1. glue.put_asset(AssetTypeIdentifier='amazon::ReferenceLink', Identifier=<id>, Name=<id>, Forms={'amazon::ReferenceLink': {'FormTypeIdentifier': 'amazon::ReferenceLink', 'Content': '{"uri": "https://example.com/x"}'}}).
2. glue.batch_get_iterable_forms(AssetIdentifier=<id>, IterableFormName='columns', ItemIdentifiers=['order_id']).
3. Observe the response: AWS answers 200 with Items=[] and Errors=[{'ItemIdentifier': 'order_id', 'Code': '404', 'Message': 'Item not found'}]; the emulator answers Errors=[{'ItemIdentifier': 'order_id', 'Code': 'EntityNotFoundException', 'Message': 'Item not found: order_id'}].
4. Repeat with several distinct ItemIdentifiers to see one wrongly-coded entry per item.
