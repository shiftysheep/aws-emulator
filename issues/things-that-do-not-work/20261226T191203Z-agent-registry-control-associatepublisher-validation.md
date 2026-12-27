Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Commit: 33b08b1e227a5d9ad44f975131d47f089fb31227

# Registry/record ARNs naming ANOTHER account resolve to this account's resource (taggable_resource skips the account check its publisher branch applies)

_Filed: 2026-12-26T19:12:03Z_
_Operation: AssociatePublisher | Class: validation_

> _Note: this issue was identified against the code base at commit `33b08b1e227a5d9ad44f975131d47f089fb31227`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::taggable_resource` is the one place this service turns an ARN into a resource. Its publisher branch refuses an ARN whose account is not the one the emulator serves; its registry and record branches check the partition, the region shape and only that the account is twelve digits, then look the resource up by id alone. So an ARN that names another account's registry or record resolves to THIS account's resource of the same id.

`AssociatePublisher` resolves `recordArn` through it (`src/ops/associate_publisher.rs:273-291`), so a request naming a record ARN with a foreign account id associates this account's record and answers 201 — while the operation's own documentation says that case fails with `AccessDeniedException` (which the operation models). The same helper backs `TagResource`, `UntagResource` and `ListTagsForResource`, so a cross-account `resourceArn` writes to / reads from this account's registry or record instead of being refused.

## Evidence

Model, `AssociatePublisher` operation doc: "If your account doesn't own the registry record, the request fails with <code>AccessDeniedException</code>. Call the operation from the account that owns the registry record." (`AccessDeniedException` is a declared error of the operation.)

The two branches of one function. `src/state.rs:1312-1341`:
```
    let parsed = ::service_common::arn::parse(arn)?;
    let partitioned = parsed.partition == "aws" || parsed.partition.starts_with("aws-");
    ...
    let accounted =
        parsed.account.len() == 12 && parsed.account.bytes().all(|byte| byte.is_ascii_digit());
    if parsed.vendor != ARN_SERVICE || !partitioned || !regional || !accounted {
        return None;
    }
```
— the account is only checked for SHAPE, and the match arms below key on `registry_id`/`record_id` alone. The publisher branch it delegates to first, `src/state/publishers.rs:227-236`, does check it:
```
    if parsed.vendor != ARN_SERVICE
        || !partitioned
        || parsed.account != ::engine::emulator_account_id()
        || !parsed.region.is_empty()
    { return None; }
```
with the reason stated at `src/state/publishers.rs:220-224`: "The account is part of what is resolved because a publisher is a global resource whose ARN carries one: an ARN of ANOTHER account names a publisher shared with this account, which this emulator holds none of, so it resolves to nothing rather than to the same-named publisher of the account it does serve."

Callers: `src/ops/associate_publisher.rs:276`, `src/ops/tag_resource.rs:161`, `src/ops/untag_resource.rs:159`, `src/ops/list_tags_for_resource.rs:161`.

Test coverage: `tests/all/resource_tagging.rs:410-441` enumerates unreadable `resourceArn` rows (another vendor, a bad resource type, 'an account that is not twelve digits' at line 428) and `:484-499` pins that a well-formed ARN of another PARTITION is read and then not found — no row exercises a well-formed twelve-digit account other than the one the emulator serves, so nothing pins the behaviour reported here.

## Steps to Reproduce

1. CreateRegistry and note the registryArn, e.g. arn:aws:agent-registry:us-east-1:000000000000:registry/<registryId>.
2. POST /tags/{resourceArn+} with the same ARN but the account field replaced by 999999999999 and tags {"k":"v"}.
3. Observe 204: GET /tags/ for the real ARN now reports the tag — the foreign-account ARN was resolved to this account's registry instead of being refused.
4. Create an APPROVED record and an ACTIVE publisher, then POST /associations with the record's ARN carrying account 999999999999: observe 201 and a new association, where AssociatePublisher documents AccessDeniedException for a record the account does not own.
5. Compare with a publisher ARN carrying a foreign account, which `publisher_named_by_arn` resolves to nothing.
