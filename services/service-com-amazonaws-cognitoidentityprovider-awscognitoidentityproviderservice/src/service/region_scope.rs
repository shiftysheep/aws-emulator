// SPDX-License-Identifier: CC0-1.0

//! WHAT THE STORED USER POOL A REQUEST NAMES DECIDES ABOUT IT, asked in front of
//! every operation of this endpoint that names one: whether the Region the
//! request reached holds that pool, and whether the pool accepts the WRITE this
//! call would make ([`super::recovery_write_pause`]).
//!
//! Two questions, one gate and one hold of the state lock, because both are
//! answered off the SAME stored pool: a second wrapper would resolve the same
//! record again for every request of this service, and a Region that does not
//! hold the pool holds no recovery of it to pause anything either, so the order
//! between them is fixed rather than a composition of layers.
//!
//! The Region question itself:
//!
//! A user pool is a REGIONAL resource: it lives in the Region it was created in,
//! which holds its primary replica, and reaches another Region only as a replica of
//! itself added there by `CreateUserPoolReplica`
//! ([`crate::state::PoolRegionRole`]). So a Region the pool holds no replica in
//! holds no pool of that id at all, and a request naming the pool through that
//! Region's endpoint resolves nothing: Amazon Cognito answers it as the absent
//! resource it is there — `ResourceNotFoundException` "is thrown when the Amazon
//! Cognito service can't find the requested resource" (this service's model) — with
//! the sentence every lookup of an absent pool of this service carries
//! ([`crate::state::user_pool_not_found_message`]), rather than serving it from the
//! Region that does hold the pool.
//!
//! The question is asked HERE, once, rather than in each handler, for the reason
//! [`super::iam_authorization`] is: it is one question about the request — which
//! Region did it reach, and is the pool it names held there — and an operation that
//! asked it for itself could ask it differently or forget it. It is asked in FRONT
//! of the operation, so a request it refuses reaches no handler and changes
//! nothing; and only of a pool this emulator really holds somewhere, so a pool
//! nothing created is still answered by the operation's own reading of an absent
//! pool, whatever that operation makes of one.
//!
//! What the Region ROLE then allows, for a Region that does hold the pool, stays
//! each operation's own: a secondary replica "supports a limited set of end user and
//! administrator operations" (`UserPoolReplicaType.Role`), and which operations
//! those are is a per-operation reading
//! ([`crate::state::UserPool::region_withholds_pool_write`]).

use service_common::audited_operation::CallKind;

use super::*;

/// The error code Amazon Cognito answers a lookup that resolved no resource with,
/// which is the class this gate refuses under.
pub(super) const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";

/// The operations whose pool lookup answers NO SENTENCE at all, reporting the pool it
/// did not resolve by the error class and the status alone.
///
/// RECORDED behaviour: `UpdateUserPool` and the app-client WRITES answer an unresolved
/// pool that way — `tests/all/per_operation_refusal_wording.rs` pins
/// `CreateUserPoolClient` and `UpdateUserPool` to the empty message, and the corpus
/// records `UpdateUserPoolClient` answering the empty message for a pool the Region it
/// reached does not hold. The rest of this API answers a sentence
/// ([`absent_pool_sentence_of`]).
const POOL_LOOKUP_ANSWERS_NO_SENTENCE: [&str; 3] = [
    "CreateUserPoolClient",
    "UpdateUserPool",
    "UpdateUserPoolClient",
];

/// The operations whose pool lookup words the absent pool `UserPool with ID:
/// <UserPoolId>does not exist.` ([`crate::state::user_pool_with_id_not_found_message`])
/// rather than with the sentence the rest of this API answers
/// ([`crate::state::user_pool_not_found_message`]), as
/// `tests/all/per_operation_refusal_wording.rs` pins them. `CreateUserPoolReplica` words
/// it the same way and is named here for that reason, though this gate decides nothing
/// for it ([`REGION_JUDGED_BY_THE_OPERATION`]).
const POOL_LOOKUP_NAMES_THE_ID_UNSPACED: [&str; 3] = [
    "CreateUserPoolDomain",
    "CreateUserPoolReplica",
    "SetLogDeliveryConfiguration",
];

/// The operations this gate does NOT decide: the ones whose SUBJECT is the pool's
/// Region topology.
///
/// Each of them is addressed at the pool's primary Region and judges the Region the
/// request reached itself — "this operation must be called from the primary Region"
/// (`DeleteUserPoolReplica` in this service's model) — and the class such a request
/// earns is `OperationNotEnabledException`, since the pool IS reachable there and it
/// is the CALL that Region does not offer. A gate answering the absent pool for them
/// would report a pool that exists as missing, so the question stays theirs.
const REGION_JUDGED_BY_THE_OPERATION: [&str; 4] = [
    "CreateUserPoolReplica",
    "DeleteUserPoolReplica",
    "UpdateUserPoolReplica",
    "ListUserPoolReplicas",
];

/// One modelled operation, served only where the stored pool the request names
/// serves it: in the Region the request reached, and with that pool's writes not
/// paused for a point-in-time recovery (see the module docs).
pub(super) struct AsTheAddressedPoolStands<Eng> {
    /// The operation shape name, which is both this entry's routing key and what
    /// says whether each question is asked of the operation at all
    /// ([`REGION_JUDGED_BY_THE_OPERATION`],
    /// [`super::recovery_write_pause::withheld_while_paused`]).
    name: &'static str,
    /// Whether the call CHANGES the account's resources, as this service's table
    /// states it per operation: a write is what a paused pool withholds.
    kind: CallKind,
    /// The shared engine, so the pool's own Region, its replicas and its
    /// recoveries are read from the one store this service keeps them in.
    engine: Arc<Eng>,
    /// The operation this one wraps, served for every request the addressed pool
    /// serves.
    operation: Box<dyn ErasedOperation>,
}

impl<Eng> AsTheAddressedPoolStands<Eng> {
    /// Put `operation`, already constructed from the shared engine, behind what
    /// the addressed pool decides.
    pub(super) fn new(
        name: &'static str,
        kind: CallKind,
        engine: Arc<Eng>,
        operation: Box<dyn ErasedOperation>,
    ) -> Self {
        Self {
            name,
            kind,
            engine,
            operation,
        }
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for AsTheAddressedPoolStands<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The sentence of a Region refusal is the ASKING OPERATION's own: a
            // not-found refusal's text belongs to the operation that answers it
            // rather than to the resource kind ([`absent_pool_sentence_of`]), so a
            // pool absent because of the Region is refused in the very words that
            // operation answers for a pool that exists nowhere.
            if let Some(prose) = refusal_of_the_addressed_pool(&*self.engine, self, ctx, req) {
                if let Some(refused) = refusal_answer(
                    svc,
                    req,
                    Some(prose),
                    Vec::new(),
                    &::std::collections::HashMap::new(),
                ) {
                    return refused;
                }
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not
    /// change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// The refusal the STORED pool a request names owes it — the error class and the
/// whole sentence — or `None` when that pool serves the call.
///
/// `None` for every request this gate has nothing to say about: one naming no
/// pool, one naming a pool this emulator holds nowhere — which the operation
/// answers itself — one the Region does hold and whose writes are not paused.
///
/// Both questions are asked of the one record under one hold of the lock, and the
/// Region's comes first: a Region that holds no replica of the pool holds no
/// recovery of it either, so there is nothing there to be paused for.
///
/// A pure read: it resolves the pool and asks where it stands and what its stored
/// recoveries owe, and writes nothing.
fn refusal_of_the_addressed_pool<Eng: Send + Sync + 'static>(
    engine: &Eng,
    gate: &AsTheAddressedPoolStands<Eng>,
    ctx: &OperationContext<'_>,
    req: &RtRequest,
) -> Option<(&'static str, String)> {
    let user_pool_id = submitted_user_pool_id(req)?;
    let state = crate::state::service_state(engine)?;
    let now = ::std::time::SystemTime::now();
    let guard = state.lock();
    let pool = guard.pool(&user_pool_id)?;
    // The Region the request NAMES — its credential scope, else the endpoint host
    // it was addressed to. A request that names none says nothing about which
    // Region it reached, so no answer is computed from a guessed one
    // ([`crate::state::named_request_region`]).
    let region = crate::state::named_request_region(ctx.parts());
    let absent_here = !REGION_JUDGED_BY_THE_OPERATION.contains(&gate.name)
        && region.is_some_and(|region| !pool.region_holds_pool(Some(&region), now));
    if absent_here {
        return Some((
            RESOURCE_NOT_FOUND_EXCEPTION,
            absent_pool_sentence_of(gate.name, &user_pool_id),
        ));
    }
    super::recovery_write_pause::refusal_from(pool, gate.name, gate.kind, now)
}

/// The sentence the operation `name` words an unresolved user-pool lookup with, for the
/// `user_pool_id` the request carried.
///
/// A not-found sentence belongs to the OPERATION that answers it rather than to the
/// resource kind — the rule `tests/all/not_found_sentence_per_operation.rs` and
/// `tests/all/per_operation_refusal_wording.rs` hold this API to — so this gate answers
/// the sentence the named operation answers for a pool it cannot resolve: nothing for
/// the operations that report it by class alone ([`POOL_LOOKUP_ANSWERS_NO_SENTENCE`]),
/// the unspaced form for the operations that word it that way
/// ([`POOL_LOOKUP_NAMES_THE_ID_UNSPACED`]), and otherwise the sentence the rest of this
/// API answers ([`crate::state::user_pool_not_found_message`]).
fn absent_pool_sentence_of(name: &str, user_pool_id: &str) -> String {
    if POOL_LOOKUP_ANSWERS_NO_SENTENCE.contains(&name) {
        return String::new();
    }
    if POOL_LOOKUP_NAMES_THE_ID_UNSPACED.contains(&name) {
        return crate::state::user_pool_with_id_not_found_message(user_pool_id);
    }
    crate::state::user_pool_not_found_message(user_pool_id)
}

/// The `UserPoolId` the request's body names, read off the request itself exactly as
/// the authorization gate in front of this one reads it
/// ([`super::iam_authorization`]): this endpoint speaks `awsJson1_1`, whose whole
/// input is the JSON body. The member is named as the MODEL names it
/// ([`super::USER_POOL_ID_MEMBER`]), which this file's parent already holds and
/// checks against the model.
///
/// `pub(super)` is not needed beyond this module: the write pause asked beside the
/// Region question is answered off the pool this one resolves, not off a second
/// reading of the body ([`super::recovery_write_pause`]).
fn submitted_user_pool_id(req: &RtRequest) -> Option<String> {
    let submitted: serde_json::Value = serde_json::from_slice(req.body().bytes()?).ok()?;
    submitted
        .get(super::USER_POOL_ID_MEMBER)
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}
