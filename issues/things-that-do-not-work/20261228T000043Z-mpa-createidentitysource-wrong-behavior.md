Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 2f55d987c7dc7400bb3d145a4c15a69e57437053

# CreateIdentitySource's header walks the refusals this handler decides and omits the first one — an IdentitySourceParameters that names no IamIdentityCenter

_Filed: 2026-12-28T00:00:43Z_
_Operation: CreateIdentitySource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `2f55d987c7dc7400bb3d145a4c15a69e57437053`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`create_identity_source.rs`'s header enumerates, one paragraph per rule, every refusal this handler decides beyond the modelled constraints: the management-account gate, the reserved tag namespace, the per-resource tag ceiling, the `InstanceArn` grammar and the `Region` value set. The handler decides FIVE such refusals, not four: the first thing it does after the gate is refuse an `IdentitySourceParameters` that names no `IamIdentityCenter` with `ValidationException` (400), and the header never mentions it.

The refusal is live, not dead code: `IdentitySourceParameters` is a STRUCTURE with one OPTIONAL member in this model (`smithy_query(query="shape",shape="IdentitySourceParameters")`), so an empty `{"IdentitySourceParameters": {}}` body passes the constraint boundary and reaches the handler; without that check the handler would have no instance ARN to store.

That makes the header's walk a census with one entry missing, in a crate whose sibling create states its own count and list exhaustively (`create_approval_team.rs`: "Eleven rules this handler enforces beyond the modelled constraints", a count a test suite pins against the bullets beneath it) and whose own inline comment claims the completeness this header does not deliver: "Every refusal this request earns from its OWN CONTENT is decided here ... `CreateApprovalTeam` orders its own refusals the same way." Nothing behavioural follows — the refusal is correct and is the first one decided — but the header is what a maintainer diffs against the handler body, and a reader of this one is told about four of the five classes of 400 this operation answers.

## Evidence

The refusal the handler decides, `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/create_identity_source.rs:245-258`:
```
        // `IdentitySourceParameters` is required, but which parameters it carries is not:
        // the request has to name the resource that provides the identities, and
        // `IamIdentityCenter` is the only one `IdentitySourceParameters` declares.
        let Some(parameters) = input.identity_source_parameters.iam_identity_center.as_ref() else {
            return Err(CreateIdentitySourceErrorModeled::ValidationException(
                ValidationException {
                    message: "IdentitySourceParameters must name the resource that provides \
                              identities to the identity source; IamIdentityCenter is the only \
                              member it declares."
                        .to_string(),
                },
            )
            .into());
        };
```

The header's walk of the refusals, which names four and not this one — `create_identity_source.rs:20-58`: the management account (`:20-33`), the reserved tag namespace and the tag ceiling (`:37-45`), the `InstanceArn` grammar (`:47-52`) and the `Region` value set (`:54-58`). No paragraph of `create_identity_source.rs:1-59` mentions `IdentitySourceParameters` carrying no member.

The completeness the same file claims for that part of the handler, `create_identity_source.rs:237-243`:
```
        // ---------------------------------------------------------------------------
        // Every refusal this request earns from its OWN CONTENT is decided here, before
        // the store is reached, so a request the service would refuse whatever it holds is
        // refused the same way whatever it holds; the store's ceiling and a replayed token
        // follow, below the lock. `CreateApprovalTeam` orders its own refusals the same
        // way.
        // ---------------------------------------------------------------------------
```

The sibling convention it points at, `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/create_approval_team.rs:8`:
```
//! Eleven rules this handler enforces beyond the modelled constraints:
```
with eleven bullets beneath it, a count `tests/all/rule_census_counts.rs:161-191` asserts against the list ("its header announces {stated} rules and the list beneath it holds {}").

That the omitted refusal is reachable: `smithy_query(query="shape",shape="IdentitySourceParameters")` -> `{"type": "structure", "members": {"IamIdentityCenter": {"target": "IamIdentityCenter"}}}` — a structure with one member and no `@required`, so an empty object satisfies the boundary and reaches the handler.

Test coverage the fix must leave untouched: `tests/all/identity_sources.rs` and `tests/all/write_path_input_validation.rs` pin this operation's 400s; stating the omitted rule in the header changes no response and no assertion.

## Steps to Reproduce

1. Read `src/ops/create_identity_source.rs:1-59`: the header walks the handler's refusals one paragraph at a time — management account, reserved tag key, tag ceiling, `InstanceArn` grammar, `Region`.
2. Read `src/ops/create_identity_source.rs:245-258`: the handler's FIRST request-content refusal is an `IdentitySourceParameters` naming no `IamIdentityCenter`, a `ValidationException` (400) no paragraph of the header mentions.
3. Run `smithy_query(query="shape",shape="IdentitySourceParameters")`: it is a structure whose single `IamIdentityCenter` member is optional, so `{"IdentitySourceParameters": {}}` reaches the handler and earns that refusal.
4. Read `src/ops/create_identity_source.rs:237-243` and `src/ops/create_approval_team.rs:8`: this handler claims to decide "Every refusal this request earns from its OWN CONTENT" the way `CreateApprovalTeam` does, and that sibling censuses all eleven of its own rules in its header (a count `tests/all/rule_census_counts.rs` pins).
