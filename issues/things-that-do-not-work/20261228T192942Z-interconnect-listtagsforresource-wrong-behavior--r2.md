Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.interconnect#Interconnect
Issue-Commit: a00fe9425f20bfdac5af4bb9d4c814ee7da321c5

# parse_connection_arn's own doc says a resource field carrying "any further colon or slash" names no connection, while the walk (and the crate's own ARN table) accept a colon after the `/`

_Filed: 2026-12-28T19:29:42Z_
_Operation: ListTagsForResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `a00fe9425f20bfdac5af4bb9d4c814ee7da321c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::parse_connection_arn` is the crate's single reading of an Interconnect connection ARN — every ARN-addressed operation (`ListTagsForResource`, `TagResource`, `UntagResource` through `judge_connection_arn`/`connection_id_from_arn`) and the `AttachPoint$arn` value judgement (`is_connection_arn_text`) resolve through it, and its doc is where the crate states what the walk adds on top of `service_common::arn::parse`.

That statement is half wrong. The doc says the resource field is split at its last `/` "and a resource field carrying any further colon or slash names no connection". The code only rejects a further SLASH: `fields.resource.rsplit_once('/')` puts everything before the last `/` into `resource_type`, so `connection/mcc-00000000/segment` yields `resource_type == "connection/mcc-00000000"` and is correctly refused — but everything AFTER that last `/` becomes the id verbatim, colons included, and the only further check is `!id.is_empty()`. So `connection/mcc-00000000:extra` is read as a connection ARN with `id == "mcc-00000000:extra"`, which the doc sentence says must name no connection.

The crate's own ARN table says the same thing the code does, in the opposite direction from the doc: `tests/all/connection_arn_fields_come_from_the_shared_walk.rs` carries an `accepts(..)` row named "an id carrying a colon, which the resource field keeps", asserting exactly that value parses and reports `mcc-00000000:extra` as the id, beside `rejects(..)` rows for a colon BEFORE the `/` ("a resource field written in the type:id form", "a resource type carrying a colon") and for a further slash. So the colon clause of the doc is contradicted by both the code under it and the suite that pins that code — only the colon-before-the-slash case is enforced, and the doc states the rule unqualified.

No response changes today: each entry point guards the id separately, so the over-wide id never reaches an answer. `ListTagsForResource`/`TagResource`/`UntagResource` take `arn` on a member whose `@pattern` is anchored (`^arn:aws[a-z-]*:interconnect:[^:]+:[0-9]{12}:connection/(mcc|lmcc)-[a-z0-9]{8}$`), so the boundary walk refuses a colon-bearing resource field before the handler runs; and `AttachPoint$arn`, which nothing validates at the boundary, is held to `is_connection_id_text(parsed.id)` on top of the walk, which rejects `mcc-00000000:extra` because its suffix is ten characters rather than eight. The defect is that the one place the crate states what counts as a connection ARN — the doc a reviewer reads before changing `parse_connection_arn` or before adding a caller that does NOT add its own id check — asserts a constraint the walk does not implement and the suite deliberately asserts the opposite of.

## Evidence

The claim — `services/service-com-amazonaws-interconnect-interconnect/src/state.rs:1783-1787`:
```rust
/// service's resource. The resource field carries everything after the fifth colon,
/// so splitting it at its last `/` is what separates the resource TYPE from the id,
/// and a resource field carrying any further colon or slash names no connection. The
/// id itself is NOT re-checked against `^(mcc|lmcc)-[a-z0-9]{8}$` here: an id outside
/// it simply matches no stored connection.
```

The code under it, which checks the slash and not the colon — `src/state.rs:1788-1803`:
```rust
pub fn parse_connection_arn(arn: &str) -> Option<ConnectionArn<'_>> {
    let fields = ::service_common::arn::parse(arn)?;
    let (resource_type, id) = fields.resource.rsplit_once('/')?;
    let names_a_connection = is_arn_partition_field(fields.partition)
        && fields.vendor == ARN_NAMESPACE
        && !fields.region.is_empty()
        && ::service_common::arn::is_account_id(fields.account)
        && resource_type == ARN_RESOURCE_TYPE
        && !id.is_empty();
```

Why a colon reaches the id at all — the shared walk leaves the resource field whole, `services/common/src/arn.rs:65-66` and `:91-92`:
```rust
    /// The sixth field and everything after it, colons included; never empty.
    pub resource: &'a str,
```
```rust
    // `splitn(6, …)` leaves the whole resource — colons included — as the last field.
    let mut fields = value.splitn(6, ':');
```

The crate's own table asserting the OPPOSITE of the doc — `services/service-com-amazonaws-interconnect-interconnect/tests/all/connection_arn_fields_come_from_the_shared_walk.rs:140-144`:
```rust
        accepts(
            "an id carrying a colon, which the resource field keeps",
            connection_arn_of("aws", "us-east-1", ACCOUNT_ID, "mcc-00000000:extra"),
            ("aws", "us-east-1", ACCOUNT_ID, "mcc-00000000:extra"),
        ),
```
...driven as an acceptance by `fn a_connection_arn_is_read_through_the_shared_field_walk` at `:267-289`, which for an `accepts` row asserts `(parsed.partition, parsed.region, parsed.account, parsed.id)` equals the expected tuple.

The two colon rows the doc's clause DOES hold for, both before the `/` — same file, `:218-241`:
```rust
        rejects(
            "a resource field written in the type:id form",
            arn_of(
                "aws",
                ARN_NAMESPACE,
                "us-east-1",
                ACCOUNT_ID,
                &format!("{ARN_RESOURCE_TYPE}:{id}"),
            ),
        ),
        rejects(
            "a resource type carrying a further slash",
            connection_arn_of("aws", "us-east-1", ACCOUNT_ID, &format!("{id}/segment")),
        ),
        rejects(
            "a resource type carrying a colon",
            arn_of(
                "aws",
                ARN_NAMESPACE,
                "us-east-1",
                ACCOUNT_ID,
                &format!("{ARN_RESOURCE_TYPE}:x/{id}"),
            ),
        ),
```

The callers that currently mask it, for the "no response change" claim:
- `src/ops/list_tags_for_resource.rs:204` — `crate::state::judge_connection_arn::<ListTagsForResourceError>(&input.arn, REQUEST_SHAPE)?;` and `:219` — `store.connection_in_for_arn(&region, &input.arn)`, both on a member whose anchored `@pattern` the framework enforces first (`OPERATIONS.md:50`: `arn` (string, len 59..150, pattern `^arn:aws[a-z-]*:interconnect:[^:]+:[0-9]{12}:connection/(mcc|lmcc)-[a-z0-9]{8}$`, required)).
- `src/state.rs:954-960` — the `AttachPoint$arn` path, which adds the id check the walk omits:
```rust
pub fn is_connection_arn_text(arn: &str) -> bool {
    let (min, max) = ATTACH_POINT_ARN_LENGTH;
    (min..=max).contains(&arn.chars().count())
        && parse_connection_arn(arn).is_some_and(|parsed| is_connection_id_text(parsed.id))
}
```

Test coverage that must stay unchanged: `tests/all/connection_arn_fields_come_from_the_shared_walk.rs` (the table above), `tests/all/arn_scope_refusals.rs`, `tests/all/arn_region_segment_is_not_a_scope.rs`, `tests/all/arn_scope_is_relative_to_the_request.rs` and `tests/all/attach_point_member_constraints.rs`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-interconnect-interconnect/src/state.rs` at lines 1783-1787 and read `parse_connection_arn`'s doc: "a resource field carrying any further colon or slash names no connection".
2. Read the body at lines 1788-1803: the only split is `fields.resource.rsplit_once('/')`, and the id it yields is checked for nothing but `!id.is_empty()` — no colon is excluded from it.
3. Confirm the resource field reaches the walk with its colons intact: `services/common/src/arn.rs:65-66` ("The sixth field and everything after it, colons included") and `:91-92` (`value.splitn(6, ':')`).
4. Evaluate the doc's claim by hand on `arn:aws:interconnect:us-east-1:000000000000:connection/mcc-00000000:extra`: `resource` = `connection/mcc-00000000:extra`, `rsplit_once('/')` = (`connection`, `mcc-00000000:extra`), `resource_type == ARN_RESOURCE_TYPE` and the id is non-empty, so the walk returns `Some(..)` — a resource field carrying a further colon that DOES name a connection.
5. Open `tests/all/connection_arn_fields_come_from_the_shared_walk.rs` at lines 140-144 and read the row `"an id carrying a colon, which the resource field keeps"`: the suite asserts exactly that acceptance, with `mcc-00000000:extra` reported as the id.
6. Contrast with lines 218-241 of the same file: a colon BEFORE the `/` (`connection:mcc-00000000`, `connection:x/mcc-00000000`) and a further slash are each rejected — so the doc's clause is enforced only for the colon-before-the-slash case it does not distinguish.
7. Run `cargo test -p service-com-amazonaws-interconnect-interconnect`: every ARN suite passes, because each caller of the walk adds the guard the walk omits — the defect is that the crate's one statement of what counts as a connection ARN asserts a constraint neither the code nor the suite under it implements.
