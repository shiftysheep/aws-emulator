Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Commit: b1d8ecf7e1f9611473ede38a2b6cfd80f7f1deae

# ListPublisherAssociations authorizes the publisherArn filter case-insensitively but matches it case-sensitively, so a case-variant ARN lists nothing

_Filed: 2026-12-27T05:36:48Z_
_Operation: ListPublisherAssociations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b1d8ecf7e1f9611473ede38a2b6cfd80f7f1deae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The handler decides two things about `publisherArn` in two different ways. The authorization gate resolves it through `publisher_by_arn`, which folds the ARN's domain segment to lower case, so an ARN whose domain differs only in case is accepted as naming a publisher this account holds. The filter that then selects the page compares each stored association's `publisher` field with the raw request string, and the stored field carries the publisher's canonical (lower-cased domain) ARN. The result for a case-variant ARN is a 200 with an empty `items` list for a publisher that demonstrably holds associations — the handler's own comment says the member is there to "list only the associations for that publisher". Either the ARN names the publisher (as the gate decided) and its associations must be listed, or it names none and the gate's opaque AccessDeniedException applies; answering an authorized empty page is neither.

## Evidence

Smithy, ListPublisherAssociations documentation (smithy_query query=digest): "Lists the registry record associations that your account created. Specify publisherArn to list only ..."

The gate, resolving case-insensitively — src/ops/list_publisher_associations.rs:183-194:
```
        if input
            .publisher_arn
            .as_deref()
            .is_some_and(|publisher_arn| state.publisher_by_arn(publisher_arn).is_none())
        {
            return Err(ListPublisherAssociationsErrorModeled::AccessDeniedException(
```
(`publisher_by_arn` -> `publisher_of(&named.domain, ...)` -> `publishers.get(&publisher_key(domain))`, src/state.rs:1189-1194 and 1170-1174, with `publisher_key` lower-casing the domain, src/state/publishers.rs:163-165.)

The filter, matching case-sensitively on the raw request value — src/ops/list_publisher_associations.rs:234-241:
```
        // "Pass publisherArn to list only the associations for that publisher; omit it to
        // list associations across all publishers."
        let selected = state.associations.values().filter(|association| {
            input
                .publisher_arn
                .as_deref()
                .is_none_or(|publisher| association.publisher == publisher)
        });
```
The stored side is the canonical ARN written by the association's create — src/ops/associate_publisher.rs:362 `let publisher_arn = publisher.publisher_arn.clone();` and :426-432 (`publisher: publisher_arn`), built by `publisher_arn()` from `publisher_key(domain)` (src/state/publishers.rs:186-203). The sibling read that counts the same rows does compare against the stored ARN — src/ops/list_publishers.rs:223-226 `.filter(|association| association.publisher == publisher.publisher_arn)`.

The model admits upper case in that ARN segment: `publisherArn` pattern `^arn:(aws|aws-cn|aws-us-gov):[a-z0-9-]+::[0-9]{12}:[a-zA-Z0-9._/-]+$` (OPERATIONS.md:70), and `service_common::arn::parse` folds nothing (services/common/src/arn.rs:90-108).

Test coverage: tests/all/publisher_surface.rs:1312-1345 and :1948 exercise the filtered listing and its token refusal, always with the ARN exactly as returned by the create; no test passes a case-variant ARN.

## Steps to Reproduce

1. Create a publisher for domain example.com and wait for ACTIVE; note the returned publisherArn.
2. Create a registry and a record, submit the record so it reaches APPROVED, and POST /associations to bind the record to the publisher.
3. GET /associations?publisherArn=<publisherArn exactly as returned> and observe the association in `items`.
4. GET /associations?publisherArn=<same ARN with the domain segment upper-cased>.
5. Observe HTTP 200 with an empty `items` list — the ARN passed the authorization gate (no 403) yet selected none of the publisher's associations.
