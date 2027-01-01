// SPDX-License-Identifier: CC0-1.0

//! The namespaced-list store rule, held once for every list collection this
//! service keeps.
//!
//! Firewall Manager keeps MANAGED (default) lists and customer-created lists in
//! two namespaces of ONE `ListId` space, per collection: `GetAppsList` takes a
//! `DefaultList` member and `ListAppsLists` a `DefaultLists` member precisely to
//! choose between them (likewise `GetProtocolsList` / `ListProtocolsLists`),
//! while a delete models no such selector and so addresses the customer
//! namespace alone.
//!
//! Every use of that rule is written here ONCE, generic over the
//! [`NamespacedListRecord`] both stored list kinds implement, so the
//! applications lists and the protocols lists cannot drift apart over which
//! namespace an id resolves in, where a page starts, or what a customer delete
//! takes with the record: looking one list up ([`namespaced_list_in_namespace`]),
//! serving one page of a listing ([`namespaced_list_page`]) and removing one
//! customer list ([`delete_customer_namespaced_list`]).

use super::*;

/// The collection `ListAppsLists` pages: the applications lists this service
/// stores ([`ComAmazonawsFmsAwsfms20180101State::apps_lists`]).
pub const APPS_LISTS_PAGE: &str = "ListAppsLists";

/// The collection `ListProtocolsLists` pages: the protocols lists this service
/// stores ([`ComAmazonawsFmsAwsfms20180101State::protocols_lists`]), a different
/// collection from the applications lists and keyed independently of them.
pub const PROTOCOLS_LISTS_PAGE: &str = "ListProtocolsLists";

/// The page one of the `DefaultLists`-selected listings serves: the namespace
/// that member selects INSIDE the collection `collection` names.
///
/// Both halves are needed, and neither alone identifies the page: the two
/// namespaces of one collection share its id space (so a namespace must be
/// named), and the two collections are enumerated by different listings whose
/// `ListId`s are minted independently of each other (so the collection must be
/// named too). Neither a collection name nor a boolean contains the separator
/// [`scoped_page_key`] joins with, so the stamp is unambiguous.
fn namespaced_list_page_scope(collection: &str, default_lists: bool) -> String {
    scoped_page_key(collection, &default_lists.to_string())
}

/// Encode a page boundary (the `ListId` the next page starts at) of the
/// namespace `default_lists` selects in the list collection `collection` names,
/// as an opaque `PaginationToken`.
///
/// The stamp is what lets [`decode_namespaced_list_page_token`] tell a boundary
/// of THIS page from one minted for the other namespace or for the other
/// collection; the encoding is [`encode_scoped_page_token`]'s, so these tokens
/// stay inside the modelled `PaginationToken` pattern and length and stay opaque
/// to a caller.
pub fn encode_namespaced_list_page_token(
    collection: &str,
    default_lists: bool,
    list_id: &str,
) -> String {
    encode_scoped_page_token(&namespaced_list_page_scope(collection, default_lists), list_id)
}

/// Decode a `PaginationToken` produced by [`encode_namespaced_list_page_token`]
/// for the namespace `default_lists` of the collection `collection` names,
/// yielding the `ListId` the next page starts at.
///
/// `None` when the token was not produced by this service, or was produced for
/// the other namespace or for the other list collection: a `ListId` of another
/// page is either absent from this one or sorts past lists this one does hold,
/// so resuming from it would silently drop them.
///
/// The decoded boundary must still be a `ListId` ([`is_minted_identifier`]), the
/// shape check this page class adds on top of the shared token-to-key step.
pub fn decode_namespaced_list_page_token(
    collection: &str,
    default_lists: bool,
    token: &str,
) -> Option<String> {
    let decoded =
        decode_scoped_page_token(&namespaced_list_page_scope(collection, default_lists), token)?;
    is_minted_identifier(&decoded).then_some(decoded)
}

/// A stored list of one of the collections a `DefaultLists`-selected listing
/// enumerates — an applications list or a protocols list.
///
/// It carries what the rules in this module need of such a record: which
/// namespace of its collection the record belongs to. The stored flag is what
/// tells a Firewall Manager MANAGED list from a customer one, the same split
/// [`namespaced_list_in_namespace`] resolves a single id in, so the page walk
/// reads the namespace off the record exactly as a reader of one list does.
pub trait NamespacedListRecord {
    /// Whether this list is a Firewall Manager MANAGED (default) list.
    fn default_list(&self) -> bool;
}

impl NamespacedListRecord for AppsListRecord {
    fn default_list(&self) -> bool {
        self.default_list
    }
}

impl NamespacedListRecord for ProtocolsListRecord {
    fn default_list(&self) -> bool {
        self.default_list
    }
}

/// The stored list `list_id` names IN THE NAMESPACE `default_list` selects —
/// Firewall Manager MANAGED (default) lists when it is true, customer-created
/// ones when it is false — out of the `ListId`-keyed collection `lists`, or
/// `None` when that namespace holds no list under that id.
///
/// The ONE copy of the lookup rule every reader and writer of a single list
/// follows, whichever collection it addresses, so no two of them can disagree
/// about what is in a namespace: the two namespaces share one id space, so an id
/// is only ever resolved WITHIN the namespace the request addresses and a list of
/// the other kind is simply not there.
pub fn namespaced_list_in_namespace<'store, Record: NamespacedListRecord>(
    lists: &'store BTreeMap<String, Record>,
    list_id: &str,
    default_list: bool,
) -> Option<&'store Record> {
    lists
        .get(list_id)
        .filter(|record| record.default_list() == default_list)
}

/// Remove the CUSTOMER list `list_id` names out of the collection `collection`
/// selects in `store`, taking the tags the record carries with it, and answer
/// whether there was such a list — `false` leaves the store untouched.
///
/// The ONE copy of the customer-delete rule every list collection's delete
/// follows, so no two of them can disagree about what a customer may remove or
/// about whether a removed list's tags outlive it: the id is resolved in the
/// CUSTOMER namespace ([`namespaced_list_in_namespace`] with `default_list`
/// false), since a Firewall Manager MANAGED (default) list is AWS's own and that
/// operation's input models no `DefaultList` selector at all — so an id naming a
/// managed list removes nothing and the caller is told the resource was not
/// found.
pub fn delete_customer_namespaced_list<Record: NamespacedListRecord>(
    store: &mut ComAmazonawsFmsAwsfms20180101State,
    collection: fn(&mut ComAmazonawsFmsAwsfms20180101State) -> &mut BTreeMap<String, Record>,
    list_id: &str,
) -> bool {
    let lists = collection(store);
    if namespaced_list_in_namespace(lists, list_id, false).is_none() {
        return false;
    }
    // The record owns the list's tags, so removing it is what takes them: this
    // store keeps no second copy of them to drop beside it.
    lists.remove(list_id);
    true
}

/// One page of a `DefaultLists`-selected listing: the records it reports, in the
/// ascending `ListId` order the store keeps them in, and the `NextToken` the
/// following page resumes at — `None` on the last page.
#[derive(Debug)]
pub struct NamespacedListPage<'store, Record> {
    /// The records this page reports, at most [`page_size`] of them.
    pub records: Vec<&'store Record>,
    /// The boundary token of the following page, minted only when a list of
    /// this page is left after the records above.
    pub next_token: Option<String>,
}

/// Serve one page of the namespace `default_lists` selects inside the list
/// collection `collection` names, out of the `ListId`-keyed store `lists`.
///
/// The ONE copy of the page rule both `DefaultLists`-selected listings follow,
/// so neither can drift from the other: the page starts at the boundary
/// `next_token` names ([`decode_namespaced_list_page_token`]) or at the first
/// `ListId` when there is none, holds only the lists of the selected namespace,
/// is bounded by the shared [`page_size`] rule, and mints a boundary token of
/// its own ([`encode_namespaced_list_page_token`]) only when a list of this page
/// remains after it.
///
/// `None` when `next_token` names no boundary of THIS page — a token this
/// service did not mint, or one minted for the other namespace or the other
/// collection, whose `ListId` is either absent here or sorts past lists this
/// page does hold. The calling listing refuses such a request in its own words,
/// since each one names itself in its refusal.
pub fn namespaced_list_page<'store, Record: NamespacedListRecord>(
    lists: &'store BTreeMap<String, Record>,
    collection: &str,
    default_lists: bool,
    max_results: Option<i32>,
    next_token: Option<&str>,
) -> Option<NamespacedListPage<'store, Record>> {
    // The boundary is a store key, so the page resumes at the first `ListId` at
    // or after it; with no token the lower bound is the empty id, which sorts
    // before every `ListId`.
    let lower = match next_token {
        Some(token) => decode_namespaced_list_page_token(collection, default_lists, token)?,
        None => String::new(),
    };
    let mut remaining = lists
        .range(lower..)
        .filter(|(_, record)| record.default_list() == default_lists);
    let records: Vec<&Record> = remaining
        .by_ref()
        .take(page_size(max_results))
        .map(|(_, record)| record)
        .collect();
    let next_token = remaining
        .next()
        .map(|(list_id, _)| encode_namespaced_list_page_token(collection, default_lists, list_id));
    Some(NamespacedListPage {
        records,
        next_token,
    })
}
