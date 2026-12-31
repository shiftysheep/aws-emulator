# Local additions to the Smithy model snapshot

`com-amazonaws-notifications-notifications.json` in this directory is a snapshot of the
published model and is kept EXACTLY as shipped: it is a third-party artefact consumed at
build time by `#[smithy_macros::smithy]`, so an edit there would be invisible to a reader of
the crate's source and lost on the next refresh of the snapshot.

One member of this service is held to a constraint WIDER than the published snapshot states.
The shape that carries it, and the one request that targets it, are declared in this crate's
own source instead, from a small overlay model beside the snapshot
(`local-additions.json`), so the declaration is generated the same way every modelled shape
is — one member list, one set of constraint traits, no hand-written schema, serializer or
validator. The same mechanism is used by
`services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend`
(`smithy-model/local-additions.json` + `src/ops/types/create_view_types.rs`) and by
`services/service-com-amazonaws-redshift-redshiftserviceversion20121201`.

## `ManagedNotificationChannelIdentifier` admits the additional-billing-contacts keyword

- **What AWS does**: the identifier of a managed-notification channel association is either
  an account-contact keyword or a channel ARN, and the keywords the service admits include
  `ACCOUNT_ADDITIONAL_BILLING_CONTACTS` beside the four single-contact ones. That wider
  alternation is also the expression the service NAMES when it refuses an identifier outside
  it, so it is the rule a client that compiles the quoted expression derives.
- **What the snapshot declares**: the snapshot's
  `@pattern("^(ACCOUNT_PRIMARY|ACCOUNT_ALTERNATE_BILLING|ACCOUNT_ALTERNATE_OPERATIONS|ACCOUNT_ALTERNATE_SECURITY|arn:…)$")`
  carries only the four. Held to that narrower alternation, the front door refuses an
  identifier the service accepts and advertises an expression narrower than the one it
  enforces, so the alternation the wire admits is declared here rather than taken from
  whichever alternation a refresh brings.
- **Where it is declared**:
  `src/ops/types/update_managed_notification_channel_association_types.rs`, the one input
  that carries a `channelIdentifier`, naming `local-additions.json`. The overlay restates
  that structure against the snapshot's own members, targets and `@required` markings, with
  the extra alternative inside `ManagedNotificationChannelIdentifier`. The refusal's wording
  is untouched: the expression a clause quotes is the `@pattern` of the member that was
  refused (`service_common::validation_message`), so it follows the declaration.

## What else is in the overlay

Only the shapes that member list targets, and only as much of each as codegen reads:
`ManagedNotificationConfigurationOsArn` with the `@pattern` the snapshot spells for it. The
boolean member targets the Smithy prelude's `Boolean`, which no model file declares.

`tests/all/validation_message_rendering.rs` pins both halves on the wire — that the keyword
is not refused as shape-invalid, and that the expression a refusal advertises is the one the
front door decides by.

## Retiring the overlay

A declaration here SHADOWS the snapshot's structure of the same name, so while the overlay
stands, a refresh that adds a member to the update request, or re-marks one, has to be
mirrored into `local-additions.json` — nothing else reads the refreshed member list. That is
the whole cost of keeping it, and it is why the overlay holds no more than that request and
the shapes it targets.

The overlay exists for the one alternation, so it should be retired once the published model
is the source of the wide alternation — not merely when one snapshot in the tree happens to
spell it: drop the `model = …` argument from the declaration, delete `local-additions.json`,
and delete this file. Run the suite above afterwards; it decides what the front door serves,
so it fails if retiring the overlay narrows the identifiers accepted.
