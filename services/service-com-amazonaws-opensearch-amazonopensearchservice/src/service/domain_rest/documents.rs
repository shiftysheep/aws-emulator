// SPDX-License-Identifier: CC0-1.0

//! The routes that address ONE DOCUMENT of an index by its own id: the write (`_doc`,
//! `_create`), the realtime read, the delete, and what each of them is answered with.
//!
//! The write goes through the ONE data-plane write path every producer into a domain of this
//! service goes through ([`ingest::index_into_routed`]), so a document written over the wire
//! and one written by a producer are mapped, numbered and refused alike; the read is narrowed
//! by what the caller's own roles may see, exactly as a search over the same document is.

use super::*;

/// A `GET`, `PUT`, `POST` or `DELETE` on one document addressed by its id.
pub(super) fn document_request(
    domain: &mut Domain,
    request: &Request<'_>,
    index_name: &str,
    id: &str,
    creates: Creates,
    now: SystemTime,
    files: &state::analysis::PackageFiles,
) -> RtResponse {
    match request.method {
        "PUT" | "POST" => document_write(domain, request, index_name, Some(id), creates, now),
        "GET" => guarded(domain, request, fgac::ACTION_GET_DOCUMENT, |domain| {
            // A read addressed to an alias reads the index that alias names.
            let held = read_index_name(domain, index_name, id);
            read_document(
                domain,
                request,
                held.as_deref().unwrap_or(index_name),
                id,
                files,
            )
        }),
        "DELETE" => guarded(domain, request, fgac::ACTION_DELETE_DOCUMENT, |domain| {
            let index_name = read_index_name(domain, index_name, id)
                .unwrap_or_else(|| index_name.to_string());
            let index_name = index_name.as_str();
            let asked_refresh = match refreshing::asked(request) {
                Ok(asked) => asked,
                Err(refusal) => return *refusal,
            };
            // A delete is a write, so the BLOCKS the index carries are consulted for it as
            // they are for every other write — at the level a delete is, which one block
            // admits while refusing the writes beside it
            // ([`state::index_blocks`]).
            if let Some(refusal) = block_refusal(domain, index_name, state::index_blocks::Level::Delete)
            {
                return refusal.response();
            }
            // A delete is a write like any other: it is held to the same conditional
            // compare-and-set, and it takes a sequence number of its own, which is what
            // lets a client tell a delete it made from one someone else made.
            if let Some(refusal) = write_conflict(
                domain,
                index_name,
                Some(id),
                Creates::Upsert,
                requested_revision(request),
            ) {
                return refusal.response();
            }
            let copies = write_shards(domain, index_name);
            let Some(index) = domain.indexes.get_mut(index_name) else {
                return index_not_found(index_name);
            };
            // WHICH SHARD this delete is sent to: the one the `_routing` the request names
            // hashes to, and the one the id hashes to where it names none. A document
            // sitting on another shard is reached by nothing this delete asked, so it
            // removes nothing — the same shard arithmetic a read by id is sent by
            // ([`state::Index::routed_shard`]).
            let reached = index.routed_shard(
                request
                    .parameter(ROUTING_PARAMETER)
                    .as_deref()
                    .unwrap_or(id),
            );
            let on_shard = index.documents.get(id).is_some_and(|document| {
                index.routed_shard(document.routing.as_deref().unwrap_or(id)) == reached
            });
            let deleted = removed_document(index, id, on_shard);
            // A delete that asked for a refresh publishes the index it ran on, as a write
            // asking for one does.
            refreshing::publish(domain, index_name, asked_refresh);
            rendered(
                deleted.status(),
                &delete_answer(index_name, id, &deleted, copies),
            )
        }),
        _ => wrong_method(request, "GET, PUT, POST, DELETE"),
    }
}

/// What a DELETE of one document came to: whether it removed one, the revision it leaves that
/// id at, and the sequence number the delete itself took.
///
/// Held as a value because every route that removes a document answers the same four members
/// about it — the delete API, the `delete` action of a bulk stream, and the update whose script
/// asked for one — so none of them can number a delete differently from the others.
pub(super) struct Deleted {
    removed: bool,
    version: u64,
    seq_no: u64,
}

impl Deleted {
    /// The status a delete answers: `200` where it removed a document and `404` where the index
    /// held none of that id.
    pub(super) fn status(&self) -> u16 {
        if self.removed {
            200
        } else {
            404
        }
    }
}

/// Remove the document `id` from `index`, as every delete of this surface does.
///
/// A delete is a write like any other: it takes a sequence number of its own whether or not it
/// found a document to remove — which is what lets a client tell a delete it made from one
/// someone else made — and the revision it leaves the id at is one past the revision it
/// removed. `on_shard` is whether the delete's own routing REACHES the document at all: a
/// document sitting on another shard is reached by nothing the request asked, so it is removed
/// by nothing.
pub(super) fn removed_document(index: &mut state::Index, id: &str, on_shard: bool) -> Deleted {
    let removed = on_shard.then(|| index.documents.remove(id)).flatten();
    Deleted {
        version: removed
            .as_ref()
            .map_or(1, |document| document.version.saturating_add(1)),
        removed: removed.is_some(),
        seq_no: index.take_seq_no(),
    }
}

/// What a delete is answered with, apart from the status it carries: the document it addressed,
/// the revision it left that id at and the copies the write was sent to.
pub(super) fn delete_answer(
    index_name: &str,
    id: &str,
    deleted: &Deleted,
    copies: Value,
) -> Value {
    json!({
        "_index": index_name,
        "_id": id,
        "_version": deleted.version,
        "result": if deleted.removed { "deleted" } else { "not_found" },
        "_shards": copies,
        "_seq_no": deleted.seq_no,
        "_primary_term": ingest::PRIMARY_TERM,
    })
}

/// One document, as a `GET /{index}/_doc/{id}` reports it.
///
/// The `_seq_no`/`_primary_term` pair is reported beside the version because it is what a
/// client feeds back as `if_seq_no`/`if_primary_term` to change the document only while it
/// is still the one that was read.
///
/// What the caller may SEE of it is the narrowing its own roles impose ([`visible_to`]): a
/// document the document-level security in force does not admit is reported exactly as one
/// the index does not hold, and the fields the field-level security hides are not in the
/// source — a realtime read of a document is narrowed the way a search over it is.
pub(super) fn read_document(
    domain: &Domain,
    request: &Request<'_>,
    index_name: &str,
    id: &str,
    files: &state::analysis::PackageFiles,
) -> RtResponse {
    match document_read(domain, request, index_name, id, files) {
        Read::Found(view) => ok(&view),
        Read::Missing(view) => rendered(404, &view),
        Read::NoIndex => index_not_found(index_name),
        Read::Closed => index_state::closed_response(domain, index_name),
        Read::Blocked(refusal) => refusal.response(),
    }
}

/// What a REALTIME READ of ONE document comes to, apart from how it is rendered.
///
/// Held as a value because the same read is answered two ways — as the whole answer to
/// `GET /{index}/_doc/{id}`, and as ONE document of a MULTI-GET answer, which is 200
/// however its documents fared ([`multi_get`]) — so neither can report a document, or the
/// condition that stopped one being reported, differently from the other.
pub(super) enum Read {
    /// The document the index holds, as a read reports it.
    Found(Value),
    /// The id the index holds no document under, or whose document the caller's own
    /// visibility does not admit — reported as the same `found: false` view either way, so
    /// a document a narrowing hides is indistinguishable from one that is not there.
    Missing(Value),
    /// The index the cluster does not hold.
    NoIndex,
    /// A CLOSED index, which answers no read of its documents at all
    /// ([`index_state`]) — the state the index is in rather than a block its settings
    /// carry.
    Closed,
    /// A READ block the index carries ([`state::index_blocks`]).
    Blocked(Refusal),
}

/// The read of one document: which of [`Read`] it is, and the view where there is one.
pub(super) fn document_read(
    domain: &Domain,
    request: &Request<'_>,
    index_name: &str,
    id: &str,
    files: &state::analysis::PackageFiles,
) -> Read {
    let Some(index) = domain.indexes.get(index_name) else {
        return Read::NoIndex;
    };
    // A CLOSED index answers no read of its documents: the read is refused by the state the
    // index is in, exactly as a search of it is ([`index_state`]).
    if index.closed {
        return Read::Closed;
    }
    // An index a client has READ-blocked answers no read of its documents, by id or by
    // query ([`state::index_blocks`]).
    if let Some(block) = state::index_blocks::in_force(index, state::index_blocks::Level::Read) {
        return Read::Blocked(Refusal::of_blocked(index_name, block));
    }
    let missing = || json!({ "_index": index_name, "_id": id, "found": false });
    // WHICH SHARD this read is sent to: the one the `_routing` the request names hashes to,
    // and the one the id hashes to where it names none. A document sitting on another shard
    // is reached by nothing this read asked, so it is reported exactly as one the index does
    // not hold — which is what pins a routed document to the routing it was written with
    // ([`state::Index::routed_shard`]).
    let routing = request.parameter(ROUTING_PARAMETER);
    let reached = index.routed_shard(routing.as_deref().unwrap_or(id));
    let Some(document) = index.documents.get(id) else {
        return Read::Missing(missing());
    };
    if index.routed_shard(document.routing.as_deref().unwrap_or(id)) != reached {
        return Read::Missing(missing());
    }
    let visibility = visible_to(domain, request, index_name);
    if !admits_document(index, &visibility, files, id, &document.source) {
        return Read::Missing(missing());
    }
    let mut view = json!({
        "_index": index_name,
        "_id": id,
        "_version": document.version,
        "_seq_no": document.seq_no,
        "_primary_term": document.primary_term,
        "found": true,
        "_source": visibility.visible(&document.source),
    });
    // The `_routing` the document was written with, reported beside it: it is part of the
    // document's own address — a later read or write of it has to carry the same value to
    // reach the shard it sits on — so a read answers it where there is one.
    if let (Some(routing), Some(members)) = (&document.routing, view.as_object_mut()) {
        members.insert("_routing".to_string(), json!(routing));
    }
    Read::Found(view)
}

/// What the principal this request speaks for may SEE of the index `index`: the document-
/// and field-level narrowing its own roles impose.
///
/// Narrowed by nothing — the open visibility — for a domain without fine-grained access
/// control and for the master user, which is the principal the cluster grants everything.
pub(super) fn visible_to(
    domain: &Domain,
    request: &Request<'_>,
    index: &str,
) -> fgac_permissions::Visibility {
    if !fgac::enforced(domain) || fgac::is_master(domain, request.principal) {
        return fgac_permissions::Visibility::default();
    }
    fgac_permissions::visibility(domain, &fgac::mapped_roles(domain, request.principal), index)
}

/// The ONE selector the document-level security queries in force compose: a document is
/// admitted when ANY of them selects it, which is how a principal holding two narrowed
/// roles sees the union of what each lets it see.
///
/// `None` where no query is in force, which is every request but one a role narrowed. A
/// query this surface cannot READ states a narrowing that cannot be evaluated, and a
/// narrowing that cannot be evaluated admits nothing rather than everything — the empty
/// `ids` clause, which no document's id is one of.
pub(super) fn dls_selector(visibility: &fgac_permissions::Visibility) -> Option<Selector> {
    if visibility.documents.is_empty() {
        return None;
    }
    let clauses = visibility
        .documents
        .iter()
        .map(|document| {
            // The member travels as the query itself, which is the form the plugin's own
            // `dls` carries, and a document that wraps it in `query` names the same thing.
            // The role's own document is not a request body, so a refusal of it names no
            // position in one.
            let query = document.get("query").unwrap_or(document);
            selector(Some(query), 0, None).unwrap_or_else(|_| Selector::Ids(Vec::new()))
        })
        .collect();
    Some(Selector::Any(clauses))
}

/// Whether the document-level security in force admits the document `id`/`source` of
/// `index` — the composed query, evaluated through that index's own analysis chains exactly
/// as a search evaluates a query over it.
///
/// `true` where no query is in force. A chain the index names that this engine cannot
/// build leaves the narrowing unevaluated, and an unevaluated narrowing admits nothing.
pub(super) fn admits_document(
    index: &state::Index,
    visibility: &fgac_permissions::Visibility,
    files: &state::analysis::PackageFiles,
    id: &str,
    source: &Value,
) -> bool {
    let Some(select) = dls_selector(visibility) else {
        return true;
    };
    let mut clauses = BTreeSet::new();
    select.analyzed_clauses(&mut clauses);
    // The fields whose own INDEXED TERMS the narrowing compares against without a text of
    // its own to analyze, which need the chain that produced those terms resolved — read
    // here exactly as the scan reads them ([`scan`]), so one query narrows a search and this
    // single-document question alike.
    let mut indexed = BTreeSet::new();
    select.indexed_fields(&mut indexed);
    let budget = ::std::cell::Cell::new(0_usize);
    let Ok(terms) = Terms::of(
        state::analysis::IndexAnalysis::of(&index.schema),
        files,
        &clauses,
        &indexed,
        &budget,
    ) else {
        return false;
    };
    select.matches(id, source, &terms)
}

/// Write one document into the index the request names, through the ONE data-plane write
/// every producer into a domain of this service goes through.
pub(super) fn document_write(
    domain: &mut Domain,
    request: &Request<'_>,
    index_name: &str,
    id: Option<&str>,
    creates: Creates,
    now: SystemTime,
) -> RtResponse {
    if !matches!(request.method, "POST" | "PUT") {
        return wrong_method(request, "POST, PUT");
    }
    // The engine VALIDATES the request before it authorizes it, so an id past the bound one may
    // run to is refused here rather than inside the write ([`request_validation`]).
    if let Some(refusal) = id.and_then(request_validation::id_refusal) {
        return refusal.response();
    }
    // The CLUSTER's own authorization decision about this write, taken through the one place
    // every route takes it ([`guarded`]) rather than inside the write path alone: the write
    // path takes the same decision again for a producer that reaches it from outside this
    // plane ([`ingest::index_into`]), but a decision taken only there leaves no record of
    // itself, and the security plugin's audit log has a record of EVERY decision the
    // transport layer took. It is taken before anything the write would do, as every other
    // route's is.
    guarded(domain, request, fgac::ACTION_INDEX_DOCUMENT, |domain| {
        authorized_document_write(domain, request, index_name, id, creates, now)
    })
}

/// Apply one document write the cluster has authorized — the write itself, once the
/// decisions above it have been taken.
pub(super) fn authorized_document_write(
    domain: &mut Domain,
    request: &Request<'_>,
    index_name: &str,
    id: Option<&str>,
    creates: Creates,
    now: SystemTime,
) -> RtResponse {
    // A write addressed to an ALIAS lands in the index that alias is the write index of,
    // which is what makes a write alias the address a producer keeps while the index
    // behind it is rotated.
    let index_name = match write_index(domain, index_name) {
        Ok(index_name) => index_name,
        Err(refusal) => return refusal.response(),
    };
    let index_name = index_name.as_str();
    // What the write asks be done about its own visibility to a search, read BEFORE the
    // write is applied: a parameter that is no value for it refuses the write rather than
    // being disregarded ([`refreshing::asked`]).
    let asked_refresh = match refreshing::asked(request) {
        Ok(asked) => asked,
        Err(refusal) => return *refusal,
    };
    // The two conditions a write is held to before anything is stored: the create-only
    // one `_create` asks for, and the compare-and-set a conditional write performs.
    if let Some(refusal) = write_conflict(
        domain,
        index_name,
        id,
        creates,
        requested_revision(request),
    ) {
        return refusal.response();
    }
    // The VERSION the write is stored at, and the conflict a write that is not ahead of the
    // stored one earns: a write carrying the version of the system that owns the document is
    // stored AT that version ([`external_versioning`]).
    let versioning = match external_versioning::Versioning::requested(request, creates) {
        Ok(versioning) => versioning,
        Err(refusal) => return refusal.response(),
    };
    if let Some(refusal) = versioning.conflict(
        id.unwrap_or_default(),
        external_versioning::held_version(domain, index_name, id),
    ) {
        return refusal.response();
    }
    let address = domain.arn.clone();
    // "pipeline: The pipeline ID for preprocessing documents": a write is preprocessed by
    // exactly the processors the pipelines it resolves to declare — the one it named, or the
    // index's own `index.default_pipeline` where it named none, and then the index's
    // `index.final_pipeline` ([`write_pipelines`]) — run by the same code the simulate API
    // runs them with, and what is STORED is the document they left. A
    // pipeline the cluster does not hold, or a processor that cannot act on this document,
    // refuses the write rather than storing the document unprocessed.
    let pipelines = write_pipelines(domain, index_name, request.parameter("pipeline").as_deref());
    let processed = if pipelines.is_empty() {
        None
    } else {
        match processed_source(domain, request, &pipelines) {
            Ok(processed) => Some(processed),
            Err(refusal) => return *refusal,
        }
    };
    let write = ingest::DocumentWrite {
        domain: &address,
        index_name,
        document_id: id.filter(|id| !id.is_empty()),
        document: processed.as_deref().unwrap_or(request.body),
        principal_arn: request.principal,
        now,
    };
    // Whether the write will CREATE the index it names, read before it is applied: the
    // cluster's application log states an index it created for a write
    // ([`write_records::record_written`]), and afterwards the index is there either way.
    let auto_created = !domain.indexes.contains_key(index_name);
    // And whether it REPLACES a document the index already holds, read before it is applied for
    // the same reason: a write that minted its own id replaces nothing.
    let replaced = external_versioning::held_version(domain, index_name, id).is_some();
    // The write goes through the ONE data-plane write path, which owns the auto-created
    // index and the mapping rules — so a document written over the wire and one written by a
    // producer land under one set of cluster rules. The IAM decision about this request was
    // taken at this plane's front door, against the resource the request's own path
    // addresses, and is not taken again here.
    match ingest::index_into_routed(
        domain,
        &write,
        // "routing: a custom routing value, which decides which shard the document is
        // stored on" — stored with the document, because every later read of it has to be
        // sent to that shard ([`ROUTING_PARAMETER`]).
        request.parameter(ROUTING_PARAMETER).as_deref(),
        versioning.stored(),
    ) {
        Ok(indexed) => {
            // A write that asked for a refresh publishes the index it landed in before it
            // answers, so the document it reports written is searchable at once.
            refreshing::publish(domain, &indexed.index_name, asked_refresh);
            let Some(written) = written_document(domain, &indexed) else {
                return unreadable_write(&indexed).response();
            };
            // A write CREATED the document where the index held none of that id before it, which
            // an externally versioned write cannot read off the revision it landed at: that
            // revision is the caller's own number.
            let created = !replaced;
            // The write really happened, and how long it took is what the index's own
            // indexing slow-log threshold is compared against.
            record_written(
                domain,
                request,
                Written {
                    index_name: &indexed.index_name,
                    id: &indexed.document_id,
                    took: request.took(),
                    source: ::std::str::from_utf8(request.body).unwrap_or_default(),
                    auto_created,
                },
            );
            rendered(
                if created { 201 } else { 200 },
                &json!({
                    "_index": indexed.index_name,
                    "_id": indexed.document_id,
                    "_version": written.version,
                    "result": if created { "created" } else { "updated" },
                    "_shards": write_shards(domain, &indexed.index_name),
                    "_seq_no": written.seq_no,
                    "_primary_term": written.primary_term,
                }),
            )
        }
        // What is left for the write path to refuse is the CLUSTER's own (a principal
        // fine-grained access control binds to no role, or a document the index's mappings
        // do not accept), so it is answered in the engine's envelope, which is right for
        // every one of them. The IAM decision this surface takes is the one at its front
        // door ([`iam_refused`]), where a request is decided once, against the resource its
        // own path addresses.
        Err(refusal) => Refusal::of_write(&refusal)
            // The index the request addressed is the one a refusal for a missing index
            // names, so a write refused for one carries the same metadata a read does.
            .naming_index(index_name)
            .response(),
    }
}

/// The document a write LANDED as, read back out of the index it landed in: the revision
/// the write left it at, which is what the answer reports.
///
/// Read from the store rather than carried out of the write path, because the store is
/// where the document's revision lives: an answer computed from anything else could report
/// a revision the index does not hold. `None` is a store that does not hold what the write
/// path reported storing — a state nothing here can produce — and is answered as the
/// failure it is rather than with an invented revision.
pub(super) fn written_document(domain: &Domain, indexed: &ingest::Indexed) -> Option<ingest::IndexedDocument> {
    domain
        .indexes
        .get(&indexed.index_name)
        .and_then(|index| index.documents.get(&indexed.document_id))
        .cloned()
}

/// The refusal for a write the store took and a read back could not find: nothing can be
/// reported about a document the cluster does not hold, so the failure is stated instead of
/// a revision being made up for it.
pub(super) fn unreadable_write(indexed: &ingest::Indexed) -> Refusal {
    ::tracing::error!(
        index = %indexed.index_name,
        document = %indexed.document_id,
        "a document the data-plane write path stored could not be read back"
    );
    Refusal {
        status: 500,
        error_type: ILLEGAL_STATE_EXCEPTION.to_string(),
        reason: format!(
            "[{}]: the document was not readable in index [{}] after it was written",
            indexed.document_id, indexed.index_name
        ),
        unresolved_index: None,
    }
}

/// The engine's error type for a cluster state its own code holds to be impossible.
pub(super) const ILLEGAL_STATE_EXCEPTION: &str = "illegal_state_exception";

/// The index a write addressed to `named` LANDS in: the index of that name — which a write
/// may create — or the one index an alias of that name is writable through.
///
/// The ONE resolution every write goes through, so a document written to a write alias and
/// one written to the index behind it land in the same place. A name no index carries and no
/// alias points at is the index the write creates, which is what `action.auto_create_index`
/// decides inside the write path itself.
pub(super) fn write_index(domain: &Domain, named: &str) -> Result<String, Refusal> {
    match domain.write_index(named) {
        Ok(index_name) => Ok(index_name),
        // Nothing of that name exists yet: the write names the index it would create.
        Err(pointed) if pointed.is_empty() => Ok(named.to_string()),
        // Several indexes carry the alias and none of them is its write index, so the
        // write has no one place to land.
        Err(_) => Err(Refusal::of_illegal_argument(&format!(
            "no write index is defined for alias [{named}]. The write index may be explicitly \
             disabled using is_write_index=false or the alias points to multiple indices \
             without one being designated as a write index"
        ))),
    }
}

/// The index a READ of one document addressed to `named` reads: the index of that name, or
/// the index an alias of that name points at that holds the document — the first of them
/// in name order where several do, since a read of an alias reads the indexes it names.
pub(super) fn read_index_name(domain: &Domain, named: &str, id: &str) -> Option<String> {
    let resolved = domain.resolved_indexes(named);
    resolved
        .iter()
        .find(|name| {
            domain
                .indexes
                .get(*name)
                .is_some_and(|index| index.documents.contains_key(id))
        })
        .or_else(|| resolved.iter().next())
        .cloned()
}
