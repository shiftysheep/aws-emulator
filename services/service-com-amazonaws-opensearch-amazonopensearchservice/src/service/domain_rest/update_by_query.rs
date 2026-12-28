// SPDX-License-Identifier: CC0-1.0

//! The UPDATE BY QUERY API: `POST /{index}/_update_by_query`, which "updates documents that
//! match the specified query" — the one way a client rewrites part of an index without
//! knowing the ids it holds, and the way a mapping change is applied to the documents already
//! in it.
//!
//! The documents it updates are the ones the QUERY selects, resolved through the data plane's
//! own search ([`super::selected_documents`]): the same query vocabulary, the same index
//! pattern resolution and the same analysis chains, so an update by query touches exactly the
//! documents a search with that query reports — and no other document of the index, whose
//! source and `_version` the call leaves as they were. A request carrying no query at all
//! selects every document, which is what the API does with none.
//!
//! Each selected document is then WRITTEN back through the one write path every document of
//! this service goes through ([`state::ingest::index_into`]), so the index's own mappings
//! judge the result, the document takes its next `_version` and its next sequence number
//! exactly as a direct write leaves it, and a document the mappings refuse is reported as
//! that document's failure rather than refusing the whole request.
//!
//! # The `script` is EXECUTED
//!
//! "script: the script to run to update the document source": the script is handed the
//! document under `ctx` — its `_index`, `_id`, `_version` and `_source`, with the `op` the
//! write will be — and MUTATES it, so what the script leaves in `ctx._source` is what the
//! write stores and what it leaves in `ctx.op` decides whether there is a write at all:
//! `index` (the default) writes the source back, `noop` leaves the document exactly as it was
//! and `delete` removes it, which is what the report's `updated`, `noops` and `deleted` count.
//! Nothing here reads the script's text — it is compiled once by the bounded engine embedded
//! in this process ([`crate::state::scripting`]) and run over each selected document — so the
//! values a document comes out carrying are what the caller's own source computed, and a
//! source this cluster cannot compile refuses the request before a document is written.
//!
//! A request carrying NO script updates the documents the query selected as they are: each is
//! written back unchanged, which is the reindex-in-place the API performs for a mapping that
//! has changed under them.
//!
//! The figures it answers are what it really did, through the one report every by-query write
//! is rendered from ([`state::by_query_tasks::ByQueryReport`]), and the two FORMS it takes are
//! the ones every by-query write takes: a request that waits is answered with the finished
//! report, and a request that sets `wait_for_completion` false is answered with the HANDLE of
//! the run and nothing else ([`super::tasks`]).

use std::time::Duration;

use aws_smithy_runtime_api::http::Response as RtResponse;
use serde_json::{json, Value};

use crate::state::{
    self, by_query_tasks::ByQueryReport, fgac, ingest, Copied, Domain, SubmittedByQuery,
    TASK_QUOTA,
};

use super::document_script::{self, UpdateScript, OP_DELETE, OP_INDEX, OP_NOOP};
use super::{
    delete_by_query, error, guarded, ok, reindex, wrong_method, Answering, CrossCluster,
    Request, MAX_RESULT_WINDOW,
};

/// `POST /{index}/_update_by_query`.
///
/// `POST` is the one method the route takes, as the engine registers it; every other is the
/// engine's own wrong-method refusal naming this route's list.
pub(super) fn update_by_query_request(
    domain: &mut Domain,
    request: &Request<'_>,
    index_name: &str,
    files: &state::analysis::PackageFiles,
) -> RtResponse {
    match request.method {
        "POST" => guarded(domain, request, fgac::ACTION_UPDATE_BY_QUERY, |domain| {
            update_by_query(domain, request, index_name, files)
        }),
        _ => wrong_method(request, "POST"),
    }
}

/// Update every document of `index_name` the request's query selects, and answer the report
/// the write came to — or, for a request that does not wait for it, the handle of the run that
/// performed it.
fn update_by_query(
    domain: &mut Domain,
    request: &Request<'_>,
    index_name: &str,
    files: &state::analysis::PackageFiles,
) -> RtResponse {
    let body = match request.json() {
        Ok(body) => body.unwrap_or(Value::Null),
        Err(refusal) => return *refusal,
    };
    // The BLOCKS the named indexes carry: an update by query is a write, so an index that
    // takes no write refuses the request before a document of it is selected
    // ([`state::index_blocks`]).
    for name in domain.resolved_indexes(index_name) {
        if let Some(refusal) =
            super::block_refusal(domain, &name, state::index_blocks::Level::Write)
        {
            return refusal.response();
        }
    }
    // What the request asked of the write beside the query, each read by the one reading every
    // by-query write reads it with ([`delete_by_query`]).
    let limit = match delete_by_query::requested_limit(&body, request) {
        Ok(limit) => limit,
        Err(refusal) => return *refusal,
    };
    let scroll_size = match delete_by_query::requested_scroll_size(request) {
        Ok(scroll_size) => scroll_size,
        Err(refusal) => return *refusal,
    };
    let throttle = match delete_by_query::requested_throttle(request) {
        Ok(throttle) => throttle,
        Err(refusal) => return *refusal,
    };
    let waits = match delete_by_query::waits_for_completion(request) {
        Ok(waits) => waits,
        Err(refusal) => return *refusal,
    };
    // "conflicts: set to `proceed` to continue … even if there are version conflicts". Read
    // and held to the two words the engine takes, so a value that is neither is refused rather
    // than read as the other one — there is no conflict for it to decide about here, because
    // this call is the only writer of the documents it selected while it holds the cluster.
    if let Err(refusal) = reindex::named_word(
        &body,
        &[reindex::CONFLICTS],
        &[reindex::CONFLICTS_PROCEED, reindex::CONFLICTS_ABORT],
    ) {
        return *refusal;
    }
    if !waits && domain.by_query_tasks_running() >= TASK_QUOTA {
        return error(
            400,
            ingest::ILLEGAL_ARGUMENT_EXCEPTION,
            &format!(
                "cluster [{}] is already running the maximum of {TASK_QUOTA} by-query \
                 tasks, so the update could not be started",
                super::cluster_name(domain)
            ),
        );
    }
    // The script is COMPILED before anything is selected, because that is where the engine
    // compiles it: a source this cluster cannot compile refuses the request rather than
    // leaving part of the index rewritten.
    let script = match UpdateScript::of(&body) {
        Ok(script) => script,
        Err(refusal) => return refusal.response(),
    };
    // It is COMPILED before anything is selected, because that is where the engine compiles it:
    // a source this cluster cannot compile refuses the request rather than leaving part of the
    // index rewritten. The engine is the REQUEST's, so every script of this request shares one
    // budget ([`super::pipeline::Run`]).
    if let Some(script) = &script {
        if let Err(refusal) = script.compiled(request.scripts) {
            return refusal.response();
        }
    }
    let selected = match selected(domain, request, index_name, files, limit) {
        Ok(selected) => selected,
        Err(refusal) => return *refusal,
    };
    // How many documents the SELECTION named, which is what the report's `total` is of: the
    // documents the write reached, whatever each of them then came to.
    let matched = selected.len();
    let applied = applied(domain, request, selected, script.as_ref());
    // The documents were selected by a QUERY over the indexes the path names, so each of them
    // was READ: the domain's search slow log has a record of that read where the index's own
    // threshold makes it slow, exactly as it has one for a `_search` over the same documents.
    super::record_searched(domain, request, index_name);
    let report = ByQueryReport {
        took: request.took(),
        // The write reached every document the selection named: what stopped it is the end of
        // that subset or the `max_docs` the request capped it with, and neither leaves a
        // selected document unreached.
        timed_out: false,
        total: matched,
        deleted: applied.deleted,
        // An update by query writes over documents the index already holds, so it creates
        // none.
        created: 0,
        updated: applied.updated,
        conflicts: 0,
        noops: applied.noops,
        processed: matched,
        scroll_size,
        requests_per_second: throttle,
        // Nothing padded the work: this plane never holds a caller's connection open for a
        // span.
        throttled: Duration::ZERO,
    };
    if waits {
        let mut rendered = report.rendered_update();
        if let (Some(members), false) = (rendered.as_object_mut(), applied.failures.is_empty()) {
            members.insert("failures".to_string(), Value::Array(applied.failures));
        }
        return ok(&rendered);
    }
    // The request did not wait, so what it is answered with is the HANDLE of the run — a run
    // this call has already performed, which is what a poll of the handle reports
    // ([`state::by_query_tasks::ByQueryTask::finished`]).
    let node = state::logging_node_id(domain);
    let number = domain.take_by_query_task_number();
    let task = state::ByQueryTask::finished(
        SubmittedByQuery {
            node,
            number,
            action: fgac::ACTION_UPDATE_BY_QUERY,
            description: format!("update-by-query [{index_name}]"),
            scroll_size,
            requests_per_second: throttle,
        },
        Copied {
            total: matched,
            created: 0,
            updated: applied.updated,
            deleted: applied.deleted,
        },
        request.at,
    );
    let handle = domain.register_by_query_task(task);
    ok(&json!({ delete_by_query::TASK_MEMBER: handle }))
}

/// What the write did to the documents the query selected.
struct Applied {
    /// How many it wrote back, each over the document the index already held.
    updated: usize,
    /// How many it removed, which is what a script asking for that operation does.
    deleted: usize,
    /// How many it left exactly as they were, which is what a script asking for no write
    /// does.
    noops: usize,
    /// The documents it did not write, as the report's `failures` states each.
    failures: Vec<Value>,
}

/// One selected document, as the write needs it: the index it sits in, its id, the revision
/// the search saw it at and its source.
type Selection = (String, String, u64, Value);

/// The documents the request's query selects, as the index, id, revision and source of each.
///
/// Resolved through this surface's own search, so the query vocabulary, the index resolution
/// and the analysis chains are a `_search`'s — and the `max_docs` the request capped the write
/// with keeps that many of them and no more.
fn selected(
    domain: &Domain,
    request: &Request<'_>,
    index_name: &str,
    files: &state::analysis::PackageFiles,
    limit: usize,
) -> Result<Vec<Selection>, Box<RtResponse>> {
    let sorting = super::search::Sorting::default();
    let highlighting = super::search::Highlighting::default();
    let selecting = Answering {
        from: 0,
        // One batch is the engine's own result window, which is also the most documents one
        // index of this emulator holds.
        size: MAX_RESULT_WINDOW,
        sorting: &sorting,
        highlighting: &highlighting,
        // A by-query write rewrites the documents the query selected; which of them is the
        // most relevant decides nothing about that, so none of them is ranked.
        scored: false,
        explain: false,
        // It is taken against the indexes as they stand and pages by nothing: the documents it
        // rewrites are the ones the query selects now.
        reader: None,
        after: None,
    };
    let selected = super::selected_documents(
        domain,
        request,
        index_name,
        &CrossCluster::default(),
        files,
        &selecting,
    )?;
    Ok(selected
        .1
        .into_iter()
        .take(limit)
        .map(|selection| {
            let (index_of_hit, id, source) = selection.hit;
            (index_of_hit, id, selection.version, source)
        })
        .collect())
}

/// Run the script over every selected document and write back what it left, through the ONE
/// write path every document of this service goes through — so the index's mappings judge the
/// result and a document they refuse is this write's own failure rather than a refusal of the
/// whole request.
fn applied(
    domain: &mut Domain,
    request: &Request<'_>,
    selected: Vec<Selection>,
    script: Option<&UpdateScript>,
) -> Applied {
    let domain_arn = domain.arn.clone();
    let mut done = Applied {
        updated: 0,
        deleted: 0,
        noops: 0,
        failures: Vec::new(),
    };
    for (index_of_hit, id, version, source) in selected {
        let context = document_script::context(&index_of_hit, &id, version, &source);
        // A request carrying no script leaves the context as the engine built it, which is the
        // document written back as it stands.
        let left = match script {
            Some(script) => match script.ran(request.scripts, &context) {
                Ok(left) => left,
                Err(refusal) => {
                    done.failures
                        .push(failed(&index_of_hit, &id, &Refused::of_write(&refusal)));
                    continue;
                }
            },
            None => context,
        };
        let written = match document_script::left_source(&left) {
            Ok(written) => written,
            Err(refusal) => {
                done.failures
                    .push(failed(&index_of_hit, &id, &Refused::of_write(&refusal)));
                continue;
            }
        };
        match document_script::left_op(&left) {
            // "noop: … do nothing", which leaves the document and its revision exactly as the
            // query found them.
            OP_NOOP => done.noops = done.noops.saturating_add(1),
            OP_DELETE => {
                let Some(index) = domain.indexes.get_mut(&index_of_hit) else {
                    continue;
                };
                if index.documents.remove(&id).is_some() {
                    // A delete is a write, so it takes a sequence number of its own: a client
                    // reading the index afterwards can tell the revision it is at.
                    let _seq_no = index.take_seq_no();
                    done.deleted = done.deleted.saturating_add(1);
                }
            }
            OP_INDEX => {
                let rendered = ::serde_json::to_vec(written).unwrap_or_default();
                let write = ingest::DocumentWrite {
                    domain: &domain_arn,
                    index_name: &index_of_hit,
                    document_id: Some(&id),
                    document: &rendered,
                    principal_arn: request.principal,
                    now: request.at,
                };
                match ingest::index_into(domain, &write) {
                    Ok(_) => done.updated = done.updated.saturating_add(1),
                    Err(refusal) => done.failures.push(failed(
                        &index_of_hit,
                        &id,
                        &Refused::of_write(&super::Refusal::of_write(&refusal)),
                    )),
                }
            }
            // An operation the engine registers none of is the argument failure it is, stated
            // with the operations it does register.
            other => done.failures.push(failed(
                &index_of_hit,
                &id,
                &Refused::of(
                    ingest::ILLEGAL_ARGUMENT_EXCEPTION,
                    format!(
                        "Operation type [{other}] not allowed, only [{OP_NOOP}, {OP_INDEX}, \
                         {OP_DELETE}] are allowed"
                    ),
                ),
            )),
        }
    }
    done
}

/// One document the write did not perform, as the report's `failures` states it: the index and
/// id it was about, and the refusal itself under the cause the engine states it as.
fn failed(index_name: &str, id: &str, refused: &Refused) -> Value {
    json!({
        "index": index_name,
        "id": id,
        "cause": refused.cause,
        "status": refused.status,
    })
}

/// Why ONE document of the selection was not written: the cause the engine states, as the
/// error object a failure carries, and the status that failure reports.
struct Refused {
    cause: Value,
    status: u16,
}

impl Refused {
    /// A failure this module itself decides, at the status the engine answers an argument it
    /// will not take with.
    fn of(error_type: &'static str, reason: String) -> Self {
        Self {
            cause: json!({ "type": error_type, "reason": reason }),
            status: 400,
        }
    }

    /// The refusal the ONE data-plane write path answered this document's write with, stated
    /// exactly as a bulk item states it ([`super::Refusal`]).
    fn of_write(refusal: &super::Refusal) -> Self {
        Self {
            cause: refusal.item_error(),
            status: refusal.status(),
        }
    }
}


