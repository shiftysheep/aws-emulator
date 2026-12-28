// SPDX-License-Identifier: CC0-1.0

//! The UPDATE SCRIPT a request runs over ONE document: the context the engine puts the
//! document in, the compile of the caller's own source, and what the run leaves behind.
//!
//! Two surfaces ask for it and one rule answers both — `POST /{index}/_update/{id}` with a
//! `script` ([`super::document_update`], on its own and as an `update` action of a bulk stream)
//! and `POST /{index}/_update_by_query` ([`super::update_by_query`]) — so a document rewritten
//! on its own and one rewritten by a query are put in the same context, compiled by the same
//! engine and refused by the same sentences.
//!
//! # The script is EXECUTED
//!
//! Nothing here reads the script's text. The source is compiled by the bounded engine embedded
//! in this process ([`crate::state::scripting`]) and run over the context, and what the run
//! LEFT in that context is what the surface acts on: the document in `ctx._source` is what is
//! stored, and the operation in `ctx.op` is what decides whether there is a write at all. A
//! source the cluster cannot compile refuses the request rather than leaving the document as
//! though the script had done nothing.
//!
//! What a script sees is what the engine's own prelude binds: `ctx`, the document's own
//! context, and `params`, the parameters the script declared.
//!
//! # What bounds it
//!
//! The ONE engine of the REQUEST runs it ([`super::pipeline::Run`], which every caller script
//! of a request is compiled into): one memory ceiling, one step budget, one compile count and a
//! clock per phase for all of them together, so a stream carrying a script on every item cannot
//! add the engine's ceilings up — and once one of those bounds is breached, no further script of
//! that request runs at all. Each source is compiled ONCE per request however many items reach
//! it. Compiling and running both perform the caller's own source, so both happen off the async
//! worker serving the request ([`super::monitor_run::off_the_async_worker`]).

use std::cell::RefCell;

use ::serde_json::{json, Value};

use crate::state::ingest;

use super::pipeline::{ProcessorError, Run};
use super::Refusal;

/// The member a request carries the script to run in.
pub(super) const SCRIPT: &str = "script";

/// The members a script names its source, its language, its parameters and the stored script
/// it is instead.
pub(super) const SOURCE: &str = "source";
pub(super) const LANG: &str = "lang";
pub(super) const PARAMS: &str = "params";
pub(super) const ID: &str = "id";

/// The language this cluster's script engine registers, which is also the one a script that
/// names no language is read as: "Painless is the default language for scripts". The one
/// spelling of it this crate holds, so the surfaces that run a script cannot disagree about
/// which language they register.
pub(super) const PAINLESS_LANG: &str = crate::state::alerting::PAINLESS_LANG;

/// The name the document is in scope under inside the script: the update's own context, with
/// the document's source under [`SOURCE_MEMBER`].
pub(super) const CTX: &str = "ctx";

/// The members the context carries, which are the ones the engine puts in it.
pub(super) const INDEX_MEMBER: &str = "_index";
pub(super) const ID_MEMBER: &str = "_id";
pub(super) const VERSION_MEMBER: &str = "_version";
pub(super) const SOURCE_MEMBER: &str = "_source";

/// The member of the context that says what the write WILL be.
///
/// Which operations it takes is each surface's own — a by-query write takes "one of index, noop
/// or delete" and the update API's own `ctx.op` takes `none` beside them — so the operations
/// are read where they are acted on and only the member is named here.
pub(super) const OP: &str = "op";
pub(super) const OP_INDEX: &str = "index";
pub(super) const OP_NOOP: &str = "noop";
pub(super) const OP_DELETE: &str = "delete";

/// The script a request carries: the source it runs and the parameters it declared.
///
/// It holds no engine of its own — the engine is the REQUEST's ([`Run`]) — so a stream carrying
/// a script on every item compiles each source once and spends one budget over all of them.
#[derive(Debug)]
pub(super) struct UpdateScript {
    source: String,
    params: Value,
}

impl UpdateScript {
    /// The script `body` carries, read — or the refusal the engine answers a script it cannot
    /// read. `None` for a body carrying none.
    pub(super) fn of(body: &Value) -> Result<Option<Self>, Refusal> {
        let Some(script) = body.get(SCRIPT) else {
            return Ok(None);
        };
        Self::read(script).map(Some)
    }

    /// The one script `script` states. A script is written either as its source alone or as an
    /// object naming that source.
    fn read(script: &Value) -> Result<Self, Refusal> {
        let (source, lang, params) = match script {
            Value::String(source) => (source.clone(), PAINLESS_LANG.to_string(), Value::Null),
            Value::Object(members) => {
                // "id: the ID of a stored script": this cluster stores no script, so a request
                // naming one names a script its cluster state does not hold.
                if let Some(id) = members.get(ID).and_then(Value::as_str) {
                    let lang = members
                        .get(LANG)
                        .and_then(Value::as_str)
                        .unwrap_or(PAINLESS_LANG);
                    return Err(Refusal::of_illegal_argument(&format!(
                        "unable to find script [{id}] using lang [{lang}] in cluster state"
                    )));
                }
                let Some(source) = members
                    .get(SOURCE)
                    .and_then(Value::as_str)
                    .filter(|source| !source.is_empty())
                else {
                    return Err(no_source());
                };
                (
                    source.to_string(),
                    members
                        .get(LANG)
                        .and_then(Value::as_str)
                        .unwrap_or(PAINLESS_LANG)
                        .to_string(),
                    members.get(PARAMS).cloned().unwrap_or(Value::Null),
                )
            }
            _ => return Err(no_source()),
        };
        // The engine compiles a script with the engine its language names, and it registers
        // one: a script naming another language is one no engine of this cluster can compile.
        if lang != PAINLESS_LANG {
            return Err(Refusal::of_illegal_argument(&format!(
                "script_lang not supported [{lang}]"
            )));
        }
        Ok(Self { source, params })
    }

    /// Compile this script into `scripts`, the request's own engine, without running it over
    /// anything.
    ///
    /// For the surface that compiles BEFORE it selects what to run over, which is where the
    /// engine compiles a shard's scripts: a source this cluster cannot compile then refuses the
    /// request rather than leaving part of an index rewritten.
    pub(super) fn compiled(&self, scripts: &RefCell<Run>) -> Result<(), Refusal> {
        scripts
            .borrow_mut()
            .compile(&self.source)
            .map_err(|failed| refused(&failed))
    }

    /// Run the script over `context` in the request's own engine and answer the CONTEXT it
    /// left, or why this document's run is a failure of its own.
    pub(super) fn ran(
        &self,
        scripts: &RefCell<Run>,
        context: &Value,
    ) -> Result<Value, Refusal> {
        scripts
            .borrow_mut()
            .ran(&self.source, context, &self.params)
            .map_err(|failed| refused(&failed))
    }
}

/// The refusal the engine's own failure comes to on this surface: the type and the sentence it
/// states, at the status the engine answers a script failure with.
fn refused(failed: &ProcessorError) -> Refusal {
    Refusal::stated(400, failed.error_type, &failed.reason)
}

/// The context ONE document is put in: where it lives, the revision it is at, and its source,
/// with the operation the write WILL be unless the script changes it.
pub(super) fn context(index_name: &str, id: &str, version: u64, source: &Value) -> Value {
    json!({
        INDEX_MEMBER: index_name,
        ID_MEMBER: id,
        VERSION_MEMBER: version,
        SOURCE_MEMBER: source,
        OP: OP_INDEX,
    })
}

/// The document the context `left` holds, or the argument failure a context holding none is.
pub(super) fn left_source(left: &Value) -> Result<&Value, Refusal> {
    left.get(SOURCE_MEMBER)
        .filter(|source| source.is_object())
        .ok_or_else(|| {
            Refusal::of_illegal_argument(&format!(
                "field [{CTX}.{SOURCE_MEMBER}] must hold the document the script leaves"
            ))
        })
}

/// The operation the context `left` asks for, which is `index` where the script named none.
pub(super) fn left_op(left: &Value) -> &str {
    left.get(OP).and_then(Value::as_str).unwrap_or(OP_INDEX)
}

/// The engine's refusal of a script carrying no source at all.
fn no_source() -> Refusal {
    Refusal::stated(
        400,
        ingest::ILLEGAL_ARGUMENT_EXCEPTION,
        &format!("must provide [{SOURCE}] for an inline script"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One request's engine, as a test stands it up.
    fn engine() -> RefCell<Run> {
        RefCell::new(Run::new())
    }

    /// RULE: the script MUTATES the context it is handed and the run answers the context it
    /// left — the document under `_source` and the operation under `op`.
    #[test]
    fn the_run_answers_the_context_the_script_left() {
        // (the case, the source, the document held, the document it leaves, the operation)
        let rows: [(&str, Value, Value, Value, &str); 5] = [
            (
                "a field incremented by a parameter",
                json!({ "source": "ctx._source.n += params.by", "params": { "by": 2 } }),
                json!({ "n": 1 }),
                json!({ "n": 3 }),
                OP_INDEX,
            ),
            (
                "a field set to a constant",
                json!({ "source": "ctx._source.state = 'done'" }),
                json!({ "state": "pending" }),
                json!({ "state": "done" }),
                OP_INDEX,
            ),
            (
                "a member added to the document",
                json!({ "source": "ctx._source.added = true" }),
                json!({ "n": 1 }),
                json!({ "n": 1, "added": true }),
                OP_INDEX,
            ),
            (
                "a script that asks for no write at all",
                json!({ "source": "ctx.op = 'none'" }),
                json!({ "n": 1 }),
                json!({ "n": 1 }),
                "none",
            ),
            (
                "a script written as its source alone",
                json!("ctx._source.n++"),
                json!({ "n": 7 }),
                json!({ "n": 8 }),
                OP_INDEX,
            ),
        ];
        for (case, script, held, expected, op) in rows {
            let scripts = engine();
            let read = UpdateScript::read(&script).unwrap_or_else(|refusal| {
                panic!("case {case:?}: expected the script to be read, got {refusal:?}")
            });
            let left = read
                .ran(&scripts, &context("ledger", "entry", 1, &held))
                .unwrap_or_else(|refusal| {
                    panic!("case {case:?}: expected the script to run, got {refusal:?}")
                });
            let source = left_source(&left).unwrap_or_else(|refusal| {
                panic!("case {case:?}: expected a document in the context, got {refusal:?}")
            });
            assert_eq!(
                (source, left_op(&left)),
                (&expected, op),
                "case {case:?}: expected {expected:?} and op {op:?}, got {left:?}"
            );
        }
    }

    /// RULE: a script the cluster cannot read or cannot compile refuses the request, and so
    /// does one written in a language this cluster registers no engine for.
    #[test]
    fn a_script_the_cluster_cannot_run_is_refused() {
        // (the case, the script, the error type the refusal carries)
        let rows: [(&str, Value, &str); 5] = [
            (
                "a script naming no source",
                json!({ "lang": PAINLESS_LANG }),
                ingest::ILLEGAL_ARGUMENT_EXCEPTION,
            ),
            (
                "a script that is neither text nor an object",
                json!(7),
                ingest::ILLEGAL_ARGUMENT_EXCEPTION,
            ),
            (
                "a stored script this cluster holds none of",
                json!({ "id": "held-elsewhere" }),
                ingest::ILLEGAL_ARGUMENT_EXCEPTION,
            ),
            (
                "a language no engine of this cluster registers",
                json!({ "source": "1", "lang": "expression" }),
                ingest::ILLEGAL_ARGUMENT_EXCEPTION,
            ),
            (
                "a source the engine cannot compile",
                json!({ "source": "this is not a script" }),
                "script_exception",
            ),
        ];
        for (case, script, expected) in rows {
            let scripts = engine();
            // A source is refused where it is READ or where it is COMPILED, and both are this
            // surface's refusal of the script.
            let refused = UpdateScript::read(&script)
                .and_then(|read| read.compiled(&scripts).map(|()| read));
            match refused {
                Ok(_) => panic!("case {case:?}: expected the script to be refused"),
                Err(refusal) => assert_eq!(
                    (refusal.status(), refusal.error_type()),
                    (400, expected),
                    "case {case:?}: expected 400 {expected}, got {refusal:?}"
                ),
            }
        }
    }

    /// RULE: a script that raises while running is this document's own failure, reported as the
    /// engine's runtime error rather than as a document the script changed.
    #[test]
    fn a_script_that_raises_is_reported_as_the_runtime_error_it_is() {
        let scripts = engine();
        let read = UpdateScript::read(&json!({ "source": "ctx._source.n = missing.member" }))
            .expect("case \"a source that compiles\": expected it to be read");
        let ran = read.ran(&scripts, &context("ledger", "entry", 1, &json!({ "n": 1 })));
        match ran {
            Ok(left) => panic!("case \"a script that raises\": expected a failure, got {left:?}"),
            Err(refusal) => assert_eq!(
                (refusal.status(), refusal.error_type(), refusal.reason()),
                (400, "script_exception", "runtime error"),
                "case \"a script that raises\": expected the engine's runtime error, got \
                 {refusal:?}"
            ),
        }
    }

    /// RULE: the ceilings are the whole REQUEST's — a script with no exit spends them, and once
    /// they are spent no further script of that request runs, however many a stream carries.
    #[test]
    fn one_requests_engine_bounds_every_script_that_request_carries() {
        let scripts = engine();
        let runaway = UpdateScript::read(&json!({ "source": "while (true) {}" }))
            .expect("case \"a loop with no exit\": expected it to be read");
        let stopped = runaway.ran(&scripts, &context("ledger", "entry", 1, &json!({ "n": 1 })));
        assert!(
            stopped.is_err(),
            "case \"a loop with no exit\": expected the run to be stopped, got {stopped:?}"
        );
        // The next item of the same request meets the bound the first one spent.
        let after = UpdateScript::read(&json!({ "source": "ctx._source.n += 1" }))
            .expect("case \"the next script of the request\": expected it to be read");
        let refused = after.ran(&scripts, &context("ledger", "entry", 1, &json!({ "n": 1 })));
        assert!(
            refused.is_err(),
            "case \"the next script of the request\": expected the latched stop, got {refused:?}"
        );
    }
}
