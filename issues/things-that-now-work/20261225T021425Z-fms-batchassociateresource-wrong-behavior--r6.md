Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: 0fe2df6638b4b3c15acfb01b4a3d50cd12a58cef

# BatchAssociateResource classifies items against the request's Region while the same call's mutation gate and status use the resource set's own Region

_Filed: 2026-12-25T02:14:25Z_
_Operation: BatchAssociateResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0fe2df6638b4b3c15acfb01b4a3d50cd12a58cef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`BatchAssociateResource` decides two things about ONE resource set from TWO different Regions in the same request:

* whether the set may be edited at all is decided from the SET's stored Region — `store.resource_set_mutation_refusal(existing, now)` resolves through `resource_set_status`, which weighs the administrator's `RegionScope` against `record.region`;
* whether each item of `Items` may be a member is decided from the Region the REQUEST was signed for — the handler reads `crate::state::request_region(ctx.parts())` and hands that to `resource_set_item_failure_reason`, which answers `NOT_VALID_REGION` for any ARN naming another Region.

Nothing in this crate scopes a resource set lookup to a Region — `resource_sets` is a flat `BTreeMap` keyed by `Base62Id`, and `GetResourceSet` / `ListResourceSets` / `resolve_resource_set_id` never consult `record.region` — so a resource set created in Region A is reachable, and editable, from a request signed for Region B. When that happens the call does the exact opposite of what the crate says a resource set is:

* every ARN of Region A — the Region the set belongs to, whose resources it exists to hold — is refused `NOT_VALID_REGION`;
* every ARN of Region B is ACCEPTED and written into the set's membership by `write_resource_set_resources`, so a set whose ARN and stored `region` name Region A persistently holds resources of Region B, which `ListResourceSetResources` then reports and which a Region-A call of the same operation would have refused.

`resource_set_batch_basis` re-reads the very record that carries `region` under the held lock, so the set's own Region is available at the classification site and simply is not used. `BatchDisassociateResource` reads the same way (`batch_disassociate_resource.rs:208`), where it only mis-attributes a `FailedItem` reason rather than writing state.

## Evidence

The crate states that a resource set belongs to ONE Region and that its membership is the resources of that Region.

`services/service-com-amazonaws-fms-awsfms-20180101/src/state.rs:631-636`:
```
/// `region` is the Region the resource set was created in — the one its ARN
/// names. It is held as a field rather than read back out of the ARN for the
/// same reason [`PolicyRecord::region`] is: a resource set is a regional
/// resource, and whether it is in an administrator's Region scope
/// ([`ComAmazonawsFmsAwsfms20180101State::resource_set_status`]) is decided from
/// it.
```

`services/service-com-amazonaws-fms-awsfms-20180101/src/state.rs:4262-4265` (`in_region`, the inventory's Region reading):
```
/// [`arn_in_region`], the one the item classifier makes too. The check is what
/// keeps the inventory and `BatchAssociateResource` in agreement: a resource set
/// holds the resources of the administrator's Region, so a resource reported as
/// discoverable in a Region is one that Region's resource sets can actually take.
```

The SET's Region decides the edit gate — `src/state.rs:2010-2018`:
```
    pub fn resource_set_status(&self, record: &ResourceSetRecord, now: SystemTime) -> &'static str {
        let Some(scope) = self.governing_admin_scope(now) else {
            return RESOURCE_SET_STATUS_ACTIVE;
        };
        if admin_scope_manages_region(scope, &record.region) {
```
reached from `src/ops/batch_associate_resource.rs:283-291`:
```
        if let Some(refusal) = store
            .resource_sets
            .get(&id)
            .and_then(|existing| store.resource_set_mutation_refusal(existing, now))
```

The REQUEST's Region decides the membership — `src/ops/batch_associate_resource.rs:235`:
```
        let region = crate::state::request_region(ctx.parts());
```
handed to the classifier at `src/ops/batch_associate_resource.rs:311-318`:
```
        for uri in &input.items {
            match crate::state::resource_set_item_failure_reason(
                uri,
                &region,
                &partition,
                &accounts,
                &resource_types,
            ) {
```
where `src/state.rs:3569-3571` refuses the other Region:
```
    if !arn_in_region(&arn, region) {
        return Some("NOT_VALID_REGION");
    }
```

The set's Region is in hand at that point and is dropped: `src/state.rs:3284-3295` (`resource_set_batch_basis`) re-reads `store.resource_sets.get(id)` under the held lock and returns only `resource_types` and `held`.

Test coverage: `tests/all/resource_set_batch_basis.rs:51-52, 201-223` exercises `NOT_VALID_REGION` only for an item whose ARN names `OTHER_REGION` while the request and the set are both in `REGION` (`const OTHER_REGION: &str = "eu-central-1";` / `// A second Region, for an item whose ARN names another Region than the request.`). No test addresses a stored resource set from a Region other than the one it was created in, so the divergence above is unpinned.

## Steps to Reproduce

1. Boot the emulator with an organization whose management account is the emulator account and call AssociateAdminAccount so the administrator gate is open
2. Call PutResourceSet with a SigV4 credential scope for us-east-1: `{"ResourceSet":{"Name":"regional","ResourceTypeList":["AWS::EC2::Instance"]}}` — the stored record's `region` and its `ResourceSetArn` both name us-east-1
3. Create one EC2 instance in us-east-1 and one in eu-central-1 so both ARNs exist in the discovery inventory
4. Call BatchAssociateResource with a SigV4 credential scope for eu-central-1, `ResourceSetIdentifier` = the Id minted in step 2, and `Items` = [the us-east-1 instance ARN, the eu-central-1 instance ARN]
5. Observe the response: the us-east-1 ARN — a resource of the Region the set belongs to — comes back in `FailedItems` with reason `NOT_VALID_REGION`, while the eu-central-1 ARN is associated
6. Call ListResourceSetResources for the same Id and observe the stored membership of a us-east-1 resource set is a eu-central-1 resource ARN
7. Repeat step 4 with a us-east-1 credential scope: the SAME set now accepts the us-east-1 ARN and refuses the eu-central-1 one, so which items the set can hold depends on the caller's Region rather than on the set
