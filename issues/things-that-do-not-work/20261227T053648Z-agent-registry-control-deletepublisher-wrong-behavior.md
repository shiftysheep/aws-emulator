Issue-Severity: HIGH
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Commit: b1d8ecf7e1f9611473ede38a2b6cfd80f7f1deae

# DeletePublisher counts associations against the request's raw ARN, so a case-variant publisher ARN deletes a publisher that still holds associations

_Filed: 2026-12-27T05:36:48Z_
_Operation: DeletePublisher | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b1d8ecf7e1f9611473ede38a2b6cfd80f7f1deae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

DeletePublisher resolves the publisher through `publisher_key_of_arn`, which folds the ARN's domain segment to lower case on purpose (a DNS name is case-insensitive), so an ARN whose domain differs only in case names the same stored publisher and the delete proceeds. The association precondition, however, is evaluated by comparing each stored association's `publisher` field with `input.publisher_arn` — the raw request string — while the stored field holds the publisher's own ARN, whose domain segment was built in canonical lower case. For a case-variant ARN the two strings never match, the count is 0, and the documented ConflictException ("You can't delete a publisher that has registry record associations") is skipped: the publisher is armed for removal and goes away while its associations stay in the store. The leftover rows then name a publisher ARN that resolves to nothing — `GetRegistryRecord`/`ListRegistryRecords` keep reporting a `publisherAssociation` for a publisher that no longer exists, `ListPublisherAssociations` keeps listing it, and nothing but `DisassociatePublisher` can clean it up. Sibling handlers of this same surface compare against the publisher's STORED ARN rather than the request's, so only this one loses the precondition.

## Evidence

Smithy, DeletePublisher documentation (smithy_query query=digest): "Deletes a publisher. You can't delete a publisher that has registry record associations. Call Disass..."

The resolution that folds case — src/state.rs:1176-1187:
```
    /// The key the publisher `publisher_arn` names is stored under, or `None` when this
    /// account holds no publisher that ARN names. The ONE resolution of a
    /// `PublisherIdentifierArn` to a stored publisher, so every operation that addresses a
    /// publisher by its ARN resolves the same values.
    pub fn publisher_key_of_arn(&self, publisher_arn: &str) -> Option<String> {
        let named = publisher_named_by_arn(publisher_arn)?;
        let key = publisher_key(&named.domain);
```
with src/state/publishers.rs:158-165:
```
/// The key a publisher is stored and looked up under: the domain, lowercased.
///
/// A DNS name is case-insensitive, so one account cannot hold two publishers whose domains
/// differ only in case — they name the same domain. The value a read reports is the one the
/// create supplied; only the key is folded.
pub fn publisher_key(domain: &str) -> String {
    domain.to_lowercase()
}
```
and the stored ARN itself built from that canonical form — src/state/publishers.rs:186-192 (`publisher_resource` interpolates `publisher_key(domain)`).

The precondition compared against the RAW request value — src/ops/delete_publisher.rs:194 and :203-219:
```
        let Some(key) = state.publisher_key_of_arn(&input.publisher_arn) else {
...
        // "You can't delete a publisher that has registry record associations; disassociate
        // every registry record from it first." The associations are counted from the store,
        // so the refusal states what is actually holding the publisher.
        let associations = state
            .associations
            .values()
            .filter(|association| association.publisher == input.publisher_arn)
            .count();
        if associations > 0 {
```
Siblings that compare against the stored ARN instead — src/ops/associate_publisher.rs:362 and :405-409:
```
        let publisher_arn = publisher.publisher_arn.clone();
...
        let held = state
            .associations
            .values()
            .filter(|association| association.publisher == publisher_arn)
            .count();
```
and src/ops/list_publishers.rs:223-226:
```
                let associations = state
                    .associations
                    .values()
                    .filter(|association| association.publisher == publisher.publisher_arn);
```
The ARN the model admits lets the domain segment carry upper-case letters: `PublisherIdentifierArn` pattern `^arn:(aws|aws-cn|aws-us-gov):[a-z0-9-]+::[0-9]{12}:[a-zA-Z0-9._/-]+$` (OPERATIONS.md:100), and `service_common::arn::parse` splits the value without folding anything (services/common/src/arn.rs:90-108).

Test coverage: tests/all/publisher_surface.rs exercises the delete-with-associations refusal and the association listing, but only ever with the ARN exactly as the create answered it; no test addresses a publisher by a case-variant ARN.

## Steps to Reproduce

1. POST /publishers with {"value":{"domain":"example.com"}} and wait for the publisher to reach ACTIVE; note the returned publisherArn, e.g. arn:aws:agent-registry::123456789012:publisher/domain/example.com/<publisherId>.
2. Create a registry and a record, submit the record so it reaches APPROVED, then POST /associations binding that record to the publisher.
3. DELETE /publishers/{publisherArn} with the ARN exactly as returned — observe the documented 409 ConflictException "Cannot delete publisher ... because it has 1 registry record associations."
4. Repeat the DELETE with the same ARN but the domain segment upper-cased (.../publisher/domain/EXAMPLE.COM/<publisherId>).
5. Observe HTTP 204: the publisher is accepted for deletion despite its association, and after the removal GET /publishers/{publisherArn} answers 404 while GET /registries/{registryId}/records/{recordId} still reports a publisherAssociation naming the deleted publisher.
