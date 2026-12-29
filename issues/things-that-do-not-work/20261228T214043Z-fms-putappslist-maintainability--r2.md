Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: 2bafb4afc164f1f6a51548ab472655f770bdc40d

# The customer-list WRITE procedure is hand-copied into PutAppsList and PutProtocolsList, the one use of the namespaced-list rule state.rs does not single-home

_Filed: 2026-12-28T21:40:43Z_
_Operation: PutAppsList | Class: maintainability_

> _Note: this issue was identified against the code base at commit `2bafb4afc164f1f6a51548ab472655f770bdc40d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::namespaced_lists` exists so the applications lists and the protocols lists cannot drift apart: looking one list up (`namespaced_list_in_namespace`), serving one page (`namespaced_list_page`) and removing one customer list (`delete_customer_namespaced_list`) are each written ONCE there, generic over the `NamespacedListRecord` both stored list kinds implement. The WRITE of such a list is the one use of that rule that is not — it exists twice, line-for-line parallel, in `PutAppsList` and `PutProtocolsList`, with only the record type and the two member names differing.

Both copies perform the same procedure in the same order: strip the service-owned members out of the stored document, refuse a duplicate tag key, branch on the requested `ListId`, resolve it in the CUSTOMER namespace (`default_list` false) or answer the shared not-found, apply the shared stale-update-token refusal, archive the superseded version through the shared archival rule, rebuild the record keeping the existing ARN/`created_at`/`default_list` while minting a fresh update token and treating an absent `TagList` as "unchanged", or — on create — weigh the collection bound, mint the id and the ARN, and finally insert and call `store.refresh_tag_index(&arn)`.

Because the copies are separate, each step has to be kept in step by hand, which is exactly how this crate has already lost that race: the archival rule, the stale-token refusal and the tag-index maintenance were each hand-copied into these two writers before being single-homed (see the fixed issues `20261028T115052Z-fms-putappslist-maintainability`, `20261130T203419Z-fms-putpolicy-maintainability`, `20261025T153702Z-fms-putresourceset-maintainability`). What is left is the write procedure around them, which belongs beside `delete_customer_namespaced_list` for the same stated reason that one does.

## Evidence

The module that claims to hold every use of the rule once — `services/service-com-amazonaws-fms-awsfms-20180101/src/state/namespaced_lists.rs:13-19`:
```
//! Every use of that rule is written here ONCE, generic over the
//! [`NamespacedListRecord`] both stored list kinds implement, so the
//! applications lists and the protocols lists cannot drift apart over which
//! namespace an id resolves in, where a page starts, or what a customer delete
//! takes with the record: looking one list up ([`namespaced_list_in_namespace`]),
//! serving one page of a listing ([`namespaced_list_page`]) and removing one
//! customer list ([`delete_customer_namespaced_list`]).
```
and the delete side single-homed generic over that trait — `namespaced_lists.rs:153-168`:
```
pub fn delete_customer_namespaced_list<Record: NamespacedListRecord>(
    store: &mut ComAmazonawsFmsAwsfms20180101State,
    collection: fn(&mut ComAmazonawsFmsAwsfms20180101State) -> &mut BTreeMap<String, Record>,
    list_id: &str,
) -> bool {
```

Copy 1 — `services/service-com-amazonaws-fms-awsfms-20180101/src/ops/put_apps_list.rs:229-330`:
```
        let record = match requested_id {
            // UPDATE: the id names an existing customer list, and the token must
            // match the version that is stored.
            Some(list_id) => {
                let found = store.apps_list_in_namespace(&list_id, false);
                let Some(existing) = found else {
                    return Err(PutAppsListErrorModeled::ResourceNotFoundException(
                        crate::state::resource_not_found(),
                    )
                    .into());
                };
                if let Some(refusal) = crate::state::stale_update_token_refusal(
                    requested_token.as_deref(),
                    &existing.update_token,
                    "ListUpdateToken",
                    "applications list",
                ) {
...
        store.apps_lists.insert(record.list_id.clone(), record);
        store.refresh_tag_index(&arn);
```

Copy 2 — `services/service-com-amazonaws-fms-awsfms-20180101/src/ops/put_protocols_list.rs:231-334`, the same procedure with `protocols_list_in_namespace`, `"protocols list"`, `previous_protocols_list` and `MAX_PROTOCOLS_LISTS`:
```
        let record = match requested_id {
            Some(list_id) => {
                let found = store.protocols_list_in_namespace(&list_id, false);
                let Some(existing) = found else {
                    return Err(PutProtocolsListErrorModeled::ResourceNotFoundException(
                        crate::state::resource_not_found(),
                    )
                    .into());
                };
                if let Some(refusal) = crate::state::stale_update_token_refusal(
                    requested_token.as_deref(),
                    &existing.update_token,
                    "ListUpdateToken",
                    "protocols list",
                ) {
...
        store.protocols_lists.insert(record.list_id.clone(), record);
        store.refresh_tag_index(&arn);
```

Test coverage that must stay green and unchanged: `tests/all/apps_list_lifecycle.rs`, `tests/all/protocols_list_lifecycle.rs`, `tests/all/previous_list_version_archive.rs`, `tests/all/managed_list_deletion.rs`, `tests/all/apps_lists_enumeration.rs`, `tests/all/protocols_lists_enumeration.rs` and `tests/all/tagging_across_resource_kinds.rs` already pin every observable the two writers produce (minted ids, ARNs, rotated tokens, archived versions, tag retention, the managed-namespace miss and the create bound), so a single generic writer beside `delete_customer_namespaced_list` changes no response.

## Steps to Reproduce

1. Open `src/state/namespaced_lists.rs` and read lines 13-19: every use of the namespaced-list rule is declared to live there once, generic over `NamespacedListRecord`, and lines 153-168 single-home the customer DELETE that way.
2. Open `src/ops/put_apps_list.rs:229-330` and `src/ops/put_protocols_list.rs:231-334` side by side: the create/update write procedure is the same sequence of steps in both, differing only in the record type and two member names — no shared helper covers it.
3. Note that the steps inside it that HAVE been single-homed (`stale_update_token_refusal`, `archive_superseded_list_version`, `refresh_tag_index`) were each hand-copied in these two files first, per the fixed issues `20261028T115052Z-fms-putappslist-maintainability`, `20261130T203419Z-fms-putpolicy-maintainability` and `20261025T153702Z-fms-putresourceset-maintainability`.
4. Confirm the behaviour is fully pinned by `tests/all/apps_list_lifecycle.rs`, `tests/all/protocols_list_lifecycle.rs` and `tests/all/previous_list_version_archive.rs`, so moving the procedure into `namespaced_lists.rs` can leave every response and every test unchanged.
