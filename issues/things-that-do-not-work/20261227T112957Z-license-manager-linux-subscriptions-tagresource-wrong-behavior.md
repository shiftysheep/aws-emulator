Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.licensemanagerlinuxsubscriptions#LicenseManagerLinuxSubscriptions
Issue-Commit: 924ff434fd73172475e8cb94f1ee64cc8d09b670

# The unmodeled-refusal census in scaffolded.rs says "four" and omits the non_empty_tags refusal TagResource actually answers

_Filed: 2026-12-27T11:29:57Z_
_Operation: TagResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `924ff434fd73172475e8cb94f1ee64cc8d09b670`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/scaffolded.rs` enumerates, on `UnmodeledRefusal` itself, the complete set of refusals this service states with a code its Smithy model does not declare. That census says there are FOUR and names `not_found`, `access_denied`, `tag_limit_exceeded` and `invalid_resource_arn`.

The type immediately below that doc defines FIVE such constructors: the fifth is `non_empty_tags()` (HTTP 400 `BadRequestException`, `NON_EMPTY_TAGS_MESSAGE`), and it is not a dormant branch — `TagResource`'s handler returns it for every request whose `tags` map names no pair, which is the one refusal the tag-write path states from inside the handler before the ARN is resolved.

The same file's module header already lists five, `non_empty_tags` included, so the two statements of the census inside ONE file disagree with each other and with the code between them. Anyone reading the type-level census to answer "which codes outside the model can this service put on the wire, and with which status?" — which is exactly the question that doc exists to answer, and the question an error-taxonomy reviewer or a client-side branching table asks — is told four codes/refusals when the service answers five.

## Evidence

The type-level census, which states the count and enumerates the members — `services/service-com-amazonaws-licensemanagerlinuxsubscriptions-licensemanagerlinuxsubscriptions/src/scaffolded.rs:304-312`:
```
/// One refusal this service states with an error code its model does not declare.
///
/// It carries its own wire code, HTTP status and message precisely because the shape is
/// not in the model, so there is no `#[operation_error]` variant that could render it.
/// The four this service states are [`not_found`](Self::not_found) (HTTP 404
/// `NotFoundException`), [`access_denied`](Self::access_denied) (HTTP 403
/// `AccessDeniedException`), [`tag_limit_exceeded`](Self::tag_limit_exceeded) and
/// [`invalid_resource_arn`](Self::invalid_resource_arn) (HTTP 400
/// `BadRequestException`).
```

The fifth constructor, defined on that very type 60 lines later — `src/scaffolded.rs:374-382`:
```
    /// The tagging surface's refusal of a tag write whose map names no pair: HTTP 400
    /// `BadRequestException`, stated before the addressed resource is resolved.
    pub const fn non_empty_tags() -> Self {
        Self {
            code: BAD_REQUEST_CODE,
            status: BAD_REQUEST_STATUS,
            message: Cow::Borrowed(NON_EMPTY_TAGS_MESSAGE),
        }
    }
```
and its `Scaffolded` wrapper at `src/scaffolded.rs:454-458`:
```
    /// Refuse a tag write whose map names no pair, the way the tagging surface refuses it:
    /// HTTP 400 `BadRequestException`, before the addressed resource is resolved.
    pub const fn non_empty_tags() -> Self {
        Self::Unmodeled(UnmodeledRefusal::non_empty_tags())
    }
```

The other side of the contradiction in the SAME file — the module header counts it among the surface's refusals, `src/scaffolded.rs:49-53`:
```
//! `BadRequestException` ([`Scaffolded::invalid_resource_arn`], and the same refusal at
//! the request boundary is worded in `crate::service::validation`), a tag write naming no
//! pair at all is HTTP 400 `BadRequestException` too ([`Scaffolded::non_empty_tags`]), one
//! that addresses no
//! resource is HTTP 404 `NotFoundException` ([`Scaffolded::not_found`]), ...
```

And the handler that reaches it on a live request — `src/ops/tag_resource.rs:174-180`:
```
        // Then the request BODY. "The metadata tags to assign": a write that assigns none is
        // refused as a wrong request, in the tagging surface's own `BadRequestException` (as
        // every other wrong request of this surface is), and before the ARN is resolved — a
        // wrong request is the caller's to fix whether or not the resource it named exists.
        if input.tags.is_empty() {
            return Err(TagResourceError::non_empty_tags());
        }
```
The operation's own header doc also names it as one of its three ordered stages — `src/ops/tag_resource.rs:13-16`:
```
//! ([`crate::service::authorization`], HTTP 403 `AccessDeniedException`), the `tags` map the
//! body carries is validated next (a map naming no pair is refused with the tagging
//! surface's HTTP 400 `BadRequestException` /
//! [`crate::scaffolded::NON_EMPTY_TAGS_MESSAGE`]), and only then is
```

Test coverage of the omitted refusal: `tests/all/tag_plane_authorization.rs` is named as the suite that pins it — `tests/all/tag_selection_limit.rs:280-281`:
```
    // A write names between one pair and the maximum, and the resource reports exactly what
    // it stored. (A write naming NO pair is a different refusal and not a row of this rule —
    // `tag_plane_authorization.rs` pins what that refusal is.)
```
and `tests/all/tag_api_refusal_code.rs` covers the surface's codes. No suite asserts the census sentence itself, which is why the two halves of the file could drift.

## Steps to Reproduce

1. Open services/service-com-amazonaws-licensemanagerlinuxsubscriptions-licensemanagerlinuxsubscriptions/src/scaffolded.rs and read the doc comment on `struct UnmodeledRefusal` at lines 304-312: it states "The four this service states are" and lists not_found, access_denied, tag_limit_exceeded, invalid_resource_arn.
2. Scroll to lines 374-382 in the same file: a fifth constructor `UnmodeledRefusal::non_empty_tags()` is defined on that same type, with its own code (BadRequestException), status (400) and message (NON_EMPTY_TAGS_MESSAGE).
3. Scroll back to the module header at lines 44-62 of the same file: it enumerates FIVE refusals, non_empty_tags among them — so the file states its own census two ways.
4. Confirm the fifth is live, not dormant: src/ops/tag_resource.rs:178-180 returns `TagResourceError::non_empty_tags()` for any TagResource request whose `tags` map is empty (the map is `@length(min: 0, max: 50)`, so an empty map is model-legal and reaches the handler).
5. PUT /tags/<a registered SubscriptionProviderArn> with body {"tags": {}} and observe HTTP 400 with `__type` BadRequestException and the message "Invalid request input, expected non-empty tags map" — a fifth unmodeled code/status/message the type-level census does not list.
