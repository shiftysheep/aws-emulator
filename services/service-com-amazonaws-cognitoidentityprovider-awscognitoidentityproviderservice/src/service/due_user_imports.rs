// SPDX-License-Identifier: CC0-1.0

//! The layer that PLACES the users of a started user import job once the clock has made
//! that job's import due ([`crate::state::place_due_user_imports`]).
//!
//! `StartUserImportJob` accepts the file at the job's upload target and leaves the job
//! `Pending` — "you have started the job, but it has not begun importing users yet"
//! (`UserImportJobStatusType` in this service's model) — with the instant the clock owes
//! the import's end stored on it rather than slept on. The rows of that file are placed
//! at that instant, which is owed then whether or not anybody calls, so the placement
//! happens where every request of this service passes: one wrapper round each operation
//! rather than a line in each handler, because the users the import placed are read
//! through every operation that reads a user, not only through the import's own.
//!
//! It is the OUTERMOST layer of the operation chain but one, so a request is served
//! against the state the clock already owed at the instant it arrived. The per-line
//! reports of the run it completes are delivered through the job's own CloudWatch Logs
//! role, exactly as the run that placed them inside the start handler used to deliver
//! them ([`crate::state::deliver_user_import_log`]).

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};
use ::std::sync::Arc;

/// Serves one operation of this service, with the imports the clock has made due placed
/// first.
pub struct AfterDueUserImports<Eng> {
    /// The shared engine, so the placement reaches the one store this service holds.
    engine: Arc<Eng>,
    /// What serves the call once the due imports are placed.
    inner: Box<dyn ErasedOperation>,
}

impl<Eng> AfterDueUserImports<Eng> {
    /// Serve `inner` with every due user import placed first.
    pub fn new(engine: Arc<Eng>, inner: Box<dyn ErasedOperation>) -> Self {
        Self { engine, inner }
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for AfterDueUserImports<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            place_due_imports(&*self.engine, ctx).await;
            self.inner.run(svc, req, ctx).await
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The wrapped operation's own answer: wrapping must not change which schemes sign
        // an operation.
        self.inner.auth_schemes()
    }
}

/// Place the rows of every user import job whose import the clock has made due, and
/// deliver what each run did to each LINE of its file through the job's logging role.
///
/// A non-generic body, so the work is compiled once however many operations this layer
/// wraps.
async fn place_due_imports<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
) {
    let Some(state) = crate::state::service_state(engine) else {
        return;
    };
    let now = ::std::time::SystemTime::now();
    for run in crate::state::place_due_user_imports(&state, now).await {
        // Best effort, and awaited with no state guard held: the rows are placed, and a
        // delivery the logs service does not take costs the job's report rather than the
        // import.
        crate::state::deliver_user_import_log(
            ctx,
            &run.log_region,
            &run.log_group,
            &run.log_stream,
            &run.records,
        )
        .await;
    }
}
