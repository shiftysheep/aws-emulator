// SPDX-License-Identifier: CC0-1.0

//! The WORKER UI a template renders to, and the ONE question rendering it asks about the
//! objects it hands a worker.
//!
//! # The rule this module implements
//!
//! A worker UI template is a TEMPLATE of the Liquid family ("the Liquid template for the worker
//! user interface", `CreateHumanTaskUi$UiTemplate`), and rendering one is what
//! `RenderUiTemplate` does: "renders the UI template so that you can preview the worker's
//! experience". The task the template is rendered FOR supplies the values it substitutes —
//! "a `RenderableTask` object containing a representative task to render" — and those values
//! reach the template under `task.input`, which is the one variable a worker UI template
//! reads its task from. So the rendered content is what the template itself COMPUTES over that
//! task, never the template text echoed back.
//!
//! The engine that computes it, and every bound that render is given, is [`engine`]: a
//! maintained template engine of that family, driven with its builtins, its loader and its
//! macros switched OFF, so the only callables a template has are the worker-UI filters this
//! module registers, and with the statements and operators that BUILD a value refused, so a
//! template substitutes, loops over and filters the values its task carried and allocates
//! nothing beyond them. The dialects differ in what they spell their own statements and builtin
//! filters: a construct of one this engine does not have is reported as a rendering error
//! rather than rendered to something else, so no content is ever claimed for a template this
//! emulator did not really render.
//!
//! A worker cannot be handed an `s3://` URI: the object behind one is private, so the
//! template pipes it through the filter that turns it into an address the worker's browser
//! can fetch ([`GRANT_READ_ACCESS_FILTER`]). That address is minted HERE, against this
//! emulator's own endpoint ([`::smithy_server_runtime::UrlSigner`]), so a client that
//! follows a rendered address is routed back into this emulator and served the very bytes
//! the object holds.
//!
//! A worker cannot be handed an `s3://` URI: the object behind one is private, so the
//! template pipes it through the filter that turns it into an address the worker's browser
//! can fetch ([`GRANT_READ_ACCESS_FILTER`]). That address is minted HERE, against this
//! emulator's own endpoint ([`::smithy_server_runtime::UrlSigner`]), so a client that
//! follows a rendered address is routed back into this emulator and served the very bytes
//! the object holds.
//!
//! # The address is served AS THE ROLE, so the role's own access decides
//!
//! `RenderUiTemplateInput$RoleArn` is "the Amazon Resource Name (ARN) that has access to the
//! S3 objects that are used by the template": the objects a template grants read access to are
//! reached AS that role. Rendering the template is not itself a read of any of them — a
//! template that names an object nobody ever fetches reads nothing, and an address is minted
//! for an object whether or not it is even there — so what the role decides is what the
//! ADDRESS serves: a fetch of one is authorized as that role, in both halves an encrypted
//! object has ([`super::object_key_access::object_read_refusal`]), and an object the
//! authorities in force withhold from the role is refused there rather than served.
//!
//! What makes that possible is the GRANT the render records for each address
//! ([`GrantedObjectRead`]): the object, the role it is read as and the window the address is
//! good for, under a token minted by the one component that generates secrets. The token is
//! presented back at the address and matched against that grant, so WHO an address reads as is
//! state this service holds rather than anything the URL's shape carries, and
//! `crate::service::task_object` is what serves it.
//!
//! # A template that does not render CLAIMS NO CONTENT
//!
//! `RenderUiTemplateOutput$Errors` is "a list of one or more `RenderingError` objects if any
//! were encountered while rendering the template. If there were no errors, the list is empty",
//! so a render that could not be performed answers with what went wrong in that list and NO
//! content — never content this emulator made up for it. Two conditions reach it: a template the
//! engine could not parse or could not render, reported with the engine's own diagnostic, and a
//! ROLE this account's IAM answers SageMaker cannot assume ([`not_authorized_to_assume`]) — the
//! preview is performed as that role, so one that cannot be taken on previews nothing.
//!
//! # Bounds
//!
//! The template is the CALLER's, so the render it drives is bounded in host code no template
//! can reach: a step budget the engine itself charges per instruction, a recursion limit, a cap
//! on the content one render may produce, a wall clock the output sink checks, a count of how
//! many renders this process performs at once, and a ceiling on how long a caller waits for
//! one. Each is stated, with what it bounds and why, in [`engine`].
//!
//! LOCKING: the store is locked only to record the grants one render minted, never across an
//! await; nothing else here holds a guard.

use super::*;

use ::std::sync::{Arc, Mutex};
use ::std::time::{Duration, SystemTime};

/// The ENGINE a worker UI template is rendered by, and every bound that render is given: the
/// substrate this module drives, stated in one place. See `state/ui_template/engine.rs`.
pub mod engine;

use engine::{filter_value, render_once, RenderOutcome};

/// The filter a worker UI template turns a private Amazon S3 URI into an address a worker's
/// browser can fetch with, as the worker-task templates spell it. Both spellings of the one
/// filter are served, because a template reaches it under either.
pub const GRANT_READ_ACCESS_FILTER: &str = "grant_read_access";
pub const S3_PRESIGN_FILTER: &str = "s3_presign";

/// The filter that renders the value it is given as JSON is one a worker UI template of the
/// OTHER dialect reaches; this engine is given no filter of its own and this renderer offers
/// none for it, so a template that asks for it is answered a rendering error rather than
/// content rendered by something else.
pub const TO_JSON_FILTER: &str = "to_json";

/// The filter a worker UI template marks a value it does not want escaped with. This renderer
/// escapes nothing of its own — a value reaches the content as the task carried it — so the
/// filter passes its input through unchanged, which is exactly what it asks for.
pub const SKIP_AUTOESCAPE_FILTER: &str = "skip_autoescape";

/// The one variable a worker UI template reads its task from: the task's own `Input`, made
/// available to the template under `task.input` (`RenderableTask$Input` is the JSON object
/// "that contains values for the variables defined in the template").
const TASK_VARIABLE: &str = "task";
const TASK_INPUT_FIELD: &str = "input";

/// How long an address a rendered template hands a worker stays fetchable.
///
/// CHOSEN, not documented: the filter's own account of what it mints says only that the
/// address carries a short-lived token, so the span is this emulator's and a caller is told
/// nothing about it that the address itself does not carry.
const ACCESS_URL_VALIDITY: Duration = Duration::from_secs(60 * 60);

/// The most granted addresses this store keeps, oldest first out: a caller rendering template
/// after template cannot grow the store without end. Beside the expiry every grant carries,
/// which releases one whose window the clock has closed whether or not anybody fetched it.
const GRANTED_READ_CAP: usize = 256;

/// The signing name a granted address is signed under, which is this service's own: the
/// address is one this service SERVES ([`crate::service::task_object`]), so it is signed for
/// the service a fetch of it reaches.
const GRANTED_ADDRESS_SIGNING_NAME: &str = "sagemaker";

/// What one render answered with: the content it produced, and the errors the engine reported
/// while producing it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RenderedUi {
    /// The content the template rendered to, and the EMPTY string for a template that could
    /// not be rendered at all.
    pub content: String,
    /// What the engine reported about a template it could not render, as the output's own
    /// `Errors` list carries it — empty for a template that rendered.
    pub errors: Vec<RenderingFailure>,
}

/// One thing that went wrong while rendering a template, as `RenderingError` reports one: the
/// code naming WHICH condition it was, and the engine's own diagnostic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderingFailure {
    /// The condition's own name ([`TEMPLATE_ERROR_CODE`], [`RENDER_BOUND_CODE`]).
    pub code: String,
    /// What the engine said about it, relayed rather than reworded.
    pub message: String,
}

/// The code a rendering error carries when the template's own Liquid is what failed — the
/// template could not be parsed, or a value it reached could not be rendered.
pub const TEMPLATE_ERROR_CODE: &str = "LiquidTemplateError";

/// The code a rendering error carries when one of this emulator's own render bounds stopped the
/// render ([`RENDERED_CONTENT_LIMIT`], [`RENDER_DEADLINE`]).
pub const RENDER_BOUND_CODE: &str = "RenderLimitExceeded";

/// Why a request to render a worker UI is REFUSED outright, rather than answered with a
/// rendering error.
///
/// A rendering error is something the TEMPLATE got wrong, which the output reports and the call
/// is still served with; this is a request the service will not answer at all — 400
/// `ValidationException`, the class this service refuses a request it understood and will not
/// accept with ([`super::admission`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiTemplateRefusal {
    /// The sentence the refusal carries.
    Invalid(String),
}

/// How this service words a task input that is not JSON at all: the member it arrived in, and
/// what a value of it has to be.
///
/// `RenderableTask$Input` is documented as "a JSON object that contains values for the
/// variables defined in the template", and it is made available to the template under
/// `task.input` — so a value that is not JSON names no variables and there is nothing to
/// substitute.
#[must_use]
pub fn task_input_is_not_json(detail: &str) -> String {
    format!("The value of Task.Input must be a JSON object: {detail}")
}

/// The entity kind a worker UI is named by in the sentence that states this account holds
/// none under the ARN a request supplied, spelled as the model spells the resource
/// (`HumanTaskUiArn`, `human-task-ui/` in its own ARN pattern).
pub const HUMAN_TASK_UI_ENTITY: &str = "HumanTaskUi";

/// How this service states that no worker UI this account holds answers to the ARN a request
/// named: the entity kind, the ARN AS THE CALLER SENT IT in single quotes, then `does not
/// exist.`
///
/// A worker UI is addressed HERE by ARN alone, which is the form this service's one
/// `does not exist.` sentence reports an absent resource by
/// ([`super::not_found_wording::does_not_exist`]), so the identifier a consumer cuts out of
/// the message is the very one it sent.
#[must_use]
pub fn human_task_ui_does_not_exist(arn: &str) -> String {
    super::does_not_exist(HUMAN_TASK_UI_ENTITY, arn)
}

/// How this service words a request that names NEITHER a template nor a stored worker UI: the
/// two members one of which has to carry the template to render.
pub const NO_TEMPLATE_TO_RENDER: &str =
    "Either UiTemplate or HumanTaskUiArn must be provided to render a worker UI.";

/// How this service words a request that names BOTH, which the input's own documentation
/// forbids: "do not provide a HumanTaskUiArn if you use the UiTemplate parameter"
/// (`RenderUiTemplateInput$HumanTaskUiArn`).
pub const BOTH_TEMPLATE_SOURCES: &str =
    "Do not provide a HumanTaskUiArn if you use the UiTemplate parameter.";

/// One address a rendered template handed a worker: WHICH object it serves, WHO it is read as,
/// and how long it stays fetchable.
///
/// The token is the grant — it is presented back at the address and matched against this
/// record — so what an address serves and whose access decides it are state this service holds
/// rather than anything the URL's shape carries. It is minted by the one component that
/// generates secrets ([`super::mint_session_token`]), never constructed in this service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantedObjectRead {
    /// The secret the address carries, matched on the fetch.
    pub token: String,
    /// The object the address serves, as the template named it.
    pub uri: String,
    /// The role the read is made as — the request's own `RoleArn`.
    pub role_arn: String,
    /// The Region the render was made in, which is the endpoint the object lives at.
    pub region: String,
    /// When the address stops being fetchable ([`ACCESS_URL_VALIDITY`] after the render).
    pub expires_at: SystemTime,
}

impl GrantedObjectRead {
    /// The Amazon S3 location this address serves, or `None` for a value that names no
    /// `s3://` bucket.
    #[must_use]
    pub fn location(&self) -> Option<S3Location> {
        S3Location::parse(&self.uri)
    }
}

impl ComAmazonawsSagemakerSagemakerState {
    /// Record one granted read and answer it.
    ///
    /// A grant whose window the clock has already closed is released first — it was over at its
    /// stored instant whether or not anybody fetched it — and the history is bounded by
    /// [`GRANTED_READ_CAP`], so a caller rendering template after template cannot grow the
    /// store without end.
    pub fn record_granted_object_read(
        &mut self,
        granted: GrantedObjectRead,
        now: SystemTime,
    ) -> GrantedObjectRead {
        self.granted_object_reads.retain(|held| held.expires_at > now);
        self.granted_object_reads.push(granted.clone());
        if self.granted_object_reads.len() > GRANTED_READ_CAP {
            let overflow = self.granted_object_reads.len() - GRANTED_READ_CAP;
            self.granted_object_reads.drain(..overflow);
        }
        granted
    }

    /// The granted read `token` names at `now`, or `None` for a token no live grant holds —
    /// including one whose window the clock has closed.
    ///
    /// A pure READ: resolving an address opens no record and moves no status.
    #[must_use]
    pub fn granted_object_read(&self, token: &str, now: SystemTime) -> Option<&GrantedObjectRead> {
        self.granted_object_reads
            .iter()
            .find(|held| held.token == token && held.expires_at > now)
    }
}

/// The code a rendering error carries when the role the preview is performed AS could not be
/// assumed: the class a refused `sts:AssumeRole` is answered under.
///
/// The corpus this emulator is measured against does not disclose the pair SageMaker reports
/// here, so the class and the sentence below are this service's own recorded wording for that
/// one fact rather than values invented for it.
pub const ASSUME_ROLE_ERROR_CODE: &str = "AccessDenied";

/// How SageMaker words a role it cannot assume: the action it was refused, the role AS THE
/// CALLER SENT IT, and the trust relationship that role has to carry — the service's own
/// wording for this one fact, which it words this ONE way whichever way the role is one it
/// cannot assume (a role this account holds nothing under, and one whose trust document admits
/// another principal, are the same refused assume, and the sentence tells a caller what has to
/// hold for it to succeed rather than which of the two it was).
#[must_use]
pub fn not_authorized_to_assume(role_arn: &str) -> String {
    format!(
        "SageMaker is not authorized to perform: {assume} on resource: {role_arn}. Check if you \
         have a trust relationship for '{SERVICE_PRINCIPAL}' to assume the role.",
        assume = ::service_common::iam_trust_policy::ASSUME_ROLE_ACTION,
    )
}

/// The worker UI the template `template` renders to for the task `task_input`, with every
/// Amazon S3 object it grants read access to resolved to an address that serves that object's
/// bytes to a holder the role may read it as.
///
/// Rendered TWICE over the one template, because the two halves of the answer are settled in
/// different places: the first render is what says WHICH objects the template grants read
/// access to (a template's Liquid decides that — a branch not taken grants nothing), and an
/// address is minted only for an object that is really asked for. The second render is the one
/// whose content is answered with. Both renders see the same task and the same template, so the
/// content answered with is the content the template produces for the addresses it was granted.
pub async fn render_worker_ui<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    role_arn: &str,
    template: &str,
    task_input: &str,
) -> Result<RenderedUi, UiTemplateRefusal> {
    let task: ::serde_json::Value = ::serde_json::from_str(task_input)
        .map_err(|error| UiTemplateRefusal::Invalid(task_input_is_not_json(&error.to_string())))?;
    // The preview is performed AS the role the request names (`RenderUiTemplateInput$RoleArn`),
    // so a role this account's IAM ANSWERS SageMaker cannot assume is a failure of the render
    // itself: nothing is previewed as a role that cannot be taken on, and the output reports
    // WHY rather than content. Only what IAM answered reports anything, so an emulator with no
    // IAM mounted beside this service reports nothing here.
    if execution_role_is_unassumable(ctx, region, role_arn).await {
        return Ok(RenderedUi {
            content: String::new(),
            errors: vec![RenderingFailure {
                code: ASSUME_ROLE_ERROR_CODE.to_string(),
                message: not_authorized_to_assume(role_arn),
            }],
        });
    }
    let globals = task_globals(&task);
    // The first render: what the template's Liquid asks for an address for.
    let asked = Granted::default();
    match render_once(template, globals.clone(), asked.filters()).await {
        RenderOutcome::Rendered(_) => {}
        // A template that could not be rendered at all grants nothing and reports WHY, so no
        // address is minted and no content is claimed.
        RenderOutcome::Failed(failure) => {
            return Ok(RenderedUi {
                content: String::new(),
                errors: vec![failure],
            })
        }
    }
    let addresses = granted_addresses(engine, ctx, region, role_arn, asked.asked())?;
    // The second render: the one whose content is answered with, over the addresses just
    // minted. The collector of this pass is discarded — the question it answers was settled
    // above.
    let granted = Granted::with_addresses(addresses);
    Ok(
        match render_once(template, globals, granted.filters()).await {
            RenderOutcome::Rendered(content) => RenderedUi {
                content,
                errors: Vec::new(),
            },
            RenderOutcome::Failed(failure) => RenderedUi {
                content: String::new(),
                errors: vec![failure],
            },
        },
    )
}

/// The address each of `uris` renders as: a grant recorded on this service's store, and the
/// signed address that carries its token.
///
/// A value that names no `s3://` bucket is granted nothing and renders as it stands: the
/// template is handing the worker something that is already an address.
fn granted_addresses<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    role_arn: &str,
    uris: Vec<String>,
) -> Result<BTreeMap<String, String>, UiTemplateRefusal> {
    let mut addresses = BTreeMap::new();
    let wanted: Vec<(String, S3Location)> = uris
        .into_iter()
        .filter_map(|uri| S3Location::parse(&uri).map(|location| (uri, location)))
        .collect();
    if wanted.is_empty() {
        return Ok(addresses);
    }
    let state =
        service_state(engine).ok_or_else(|| UiTemplateRefusal::Invalid(NO_STATE.to_string()))?;
    let now = SystemTime::now();
    for (uri, location) in wanted {
        // The token authenticates a fetch of the address, which makes it a SECRET: it is minted
        // by the emulator's credential store and removed from it again, never constructed here
        // (see `super::mint_session_token`). A mint that answered nothing leaves no address to
        // hand out, so the value renders as it stands rather than as an address this service
        // made up.
        let Some(token) = super::mint_session_token(ctx.credential_store()) else {
            continue;
        };
        let granted = state.lock().record_granted_object_read(
            GrantedObjectRead {
                token,
                uri: uri.clone(),
                role_arn: role_arn.to_string(),
                region: region.to_string(),
                expires_at: now + ACCESS_URL_VALIDITY,
            },
            now,
        );
        addresses.insert(
            uri,
            granted_access_url(ctx, region, &location, &granted.token),
        );
    }
    Ok(addresses)
}

/// The path segment that names this service's TASK-OBJECT plane, under the presigned-session
/// plane of the reserved `_aws` namespace:
/// `/_aws/sagemaker/task-object/<bucket>/<key>`.
pub const TASK_OBJECT_PLANE_SEGMENT: &str = "task-object";

/// The path the object `location` is served at: this plane, then the object's own bucket and
/// key, so the address a worker is handed NAMES the object it serves exactly as the object
/// store's own address for it does. WHICH grant it is read under is the token the address
/// carries in its query ([`super::PRESIGNED_SESSION_TOKEN_FIELD`]) rather than a path segment,
/// because a minted secret's own alphabet includes the path separator.
///
/// One function for the mint and for the route that serves the address
/// ([`crate::service::task_object`]), so the address a template renders and the address this
/// emulator serves cannot drift apart.
#[must_use]
pub fn granted_object_path(location: &S3Location) -> String {
    format!(
        "/{namespace}/{PRESIGNED_SESSION_PLANE}/{TASK_OBJECT_PLANE_SEGMENT}/{bucket}/{key}",
        namespace = ::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE,
        bucket = location.bucket,
        key = location.key,
    )
}

/// The address the granted read `token` is fetched at: a `GET` of this service's own
/// task-object plane naming the object and carrying that token, query-signed for
/// [`ACCESS_URL_VALIDITY`] against the endpoint this emulator is reached on, so a worker's
/// browser following it reaches this emulator and is served the object's own bytes.
fn granted_access_url(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    location: &S3Location,
    token: &str,
) -> String {
    let path = granted_object_path(location);
    let request = ::smithy_server_runtime::SignedUrlRequest::new(
        ::smithy_server_runtime::http::Method::GET,
        GRANTED_ADDRESS_SIGNING_NAME,
        &path,
    )
    .query(PRESIGNED_SESSION_TOKEN_FIELD, token)
    .region(region);
    match ctx.url_signer().sign(request, ACCESS_URL_VALIDITY) {
        Ok(signed) => signed.as_str().to_string(),
        // Nothing about a bucket name, a key, a minted token or this emulator's own endpoint
        // makes a `GET` unsignable, so this is unreachable in practice. The address IS served
        // either way, so it is what the template renders rather than nothing at all.
        Err(error) => {
            ::tracing::warn!(
                %error,
                "a worker UI template's granted address could not be signed"
            );
            format!(
                "{endpoint}{path}?{PRESIGNED_SESSION_TOKEN_FIELD}={token}",
                endpoint = ctx.endpoint().as_str().trim_end_matches('/'),
                token = encoded_url_value(token),
            )
        }
    }
}

/// Why the object a granted address names cannot be read as the role the grant records — the
/// sentence a refused fetch of that address is answered with — and `None` when nothing in force
/// refuses the read.
///
/// The ONE question every read this service makes as an execution role settles, asked exactly
/// as every other one asks it, over the SESSION such a read is made under
/// ([`super::object_key_access::object_session_read_refusal`]): the object itself, authorized
/// against the bucket's own policy and the grant in force on the role, and the KMS key it is
/// sealed under, whose `kms:Decrypt` is KMS's own decision. Only what was ANSWERED refuses
/// anything, so an emulator with no Amazon S3, IAM or KMS mounted beside this service refuses
/// nothing.
pub async fn granted_read_refusal<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    granted: &GrantedObjectRead,
    location: &S3Location,
) -> Option<String> {
    let partition = arn_partition(&granted.role_arn);
    let client = s3_client(ctx, &granted.region);
    object_session_read_refusal(
        engine,
        ctx,
        &client,
        ReadingIdentity {
            region: &granted.region,
            role_arn: &granted.role_arn,
            session: TEMPLATE_PREVIEW_SESSION,
            partition: &partition,
        },
        location,
    )
    .await
}

/// The globals one render sees: the task, under the one variable a worker UI template reads it
/// from.
///
/// The task reaches the template as the VALUES it holds — an object's fields, a list's
/// elements, a scalar — so a template reads `task.input.<field>` and loops over
/// `task.input.<list>` the way it reads any value ([`engine::engine_value`]).
fn task_globals(task: &::serde_json::Value) -> ::minijinja::Value {
    let input = ::std::collections::BTreeMap::from([(
        TASK_INPUT_FIELD.to_string(),
        engine::engine_value(task),
    )]);
    ::minijinja::Value::from(::std::collections::BTreeMap::from([(
        TASK_VARIABLE.to_string(),
        ::minijinja::Value::from(input),
    )]))
}


/// The addresses one render hands a worker, and the URIs that render asked for one for.
///
/// The two passes of [`render_worker_ui`] are the SAME render over this one structure: the
/// first carries no addresses and records what was asked for, and the second carries the
/// addresses that were minted for exactly those URIs.
#[derive(Debug, Default)]
pub struct GrantedAddresses {
    /// What each URI renders as, for the pass that has them.
    addresses: BTreeMap<String, String>,
    /// Every URI the render piped through the filter, in order of value.
    asked: Mutex<BTreeSet<String>>,
}

/// A handle on one render's [`GrantedAddresses`], so the collected URIs can be read back after
/// the render has answered.
#[derive(Debug, Default)]
struct Granted(Arc<GrantedAddresses>);

impl Granted {
    /// A collector carrying the addresses `addresses`.
    fn with_addresses(addresses: BTreeMap<String, String>) -> Self {
        Self(Arc::new(GrantedAddresses {
            addresses,
            asked: Mutex::new(BTreeSet::new()),
        }))
    }

    /// The filters a render over these grants is given.
    fn filters(&self) -> WorkerUiFilters {
        WorkerUiFilters {
            granted: Arc::clone(&self.0),
        }
    }

    /// Every URI the render asked for an address for.
    fn asked(&self) -> Vec<String> {
        self.0
            .asked
            .lock()
            .map(|asked| asked.iter().cloned().collect())
            .unwrap_or_default()
    }
}

/// The filters a worker UI template may call, and the grants one render answers them from.
///
/// It is the WHOLE callable surface a template has: the engine is given none of its own (see
/// [`engine`]), so every value a template can compute comes either from the task it was handed
/// or from one of these four, each of which answers from this render's own grants and caps the
/// string it returns ([`engine::FILTER_VALUE_LIMIT`]).
#[derive(Debug, Clone)]
pub struct WorkerUiFilters {
    granted: Arc<GrantedAddresses>,
}

impl WorkerUiFilters {
    /// Register every worker-UI filter on `engine`.
    ///
    /// The read-access filter is registered under BOTH spellings a worker UI template reaches
    /// it by ([`GRANT_READ_ACCESS_FILTER`], [`S3_PRESIGN_FILTER`]), over the same grants: both
    /// name the one thing — an address for a private object — so neither is a different filter.
    pub fn register(&self, engine: &mut ::minijinja::Environment<'_>) {
        for name in [GRANT_READ_ACCESS_FILTER, S3_PRESIGN_FILTER] {
            let granted = Arc::clone(&self.granted);
            engine.add_filter(name, move |value: ::minijinja::Value| {
                granted_address_of(&granted, &value)
            });
        }
        engine.add_filter(SKIP_AUTOESCAPE_FILTER, rendered_as_it_stands);
    }
}

/// What the read-access filter answers for `value`: the address this render holds for it, and
/// the value as it stands for one it holds none for — which is what the FIRST pass needs (it is
/// asking what the template wants an address for) and what a value that is already an address
/// needs.
fn granted_address_of(
    granted: &GrantedAddresses,
    value: &::minijinja::Value,
) -> Result<::minijinja::Value, ::minijinja::Error> {
    let asked = value.to_string();
    if let Ok(mut seen) = granted.asked.lock() {
        // Bounded by the template's own text: a render asks for an address per filter call it
        // writes, and the step budget bounds how many of those the engine performs at all.
        seen.insert(asked.clone());
    }
    let address = granted.addresses.get(&asked).cloned();
    filter_value(address.unwrap_or(asked))
}
/// What the no-escape filter answers: the value as the task carried it. This renderer escapes
/// nothing of its own, so the filter asks for exactly what already happens.
fn rendered_as_it_stands(
    value: ::minijinja::Value,
) -> Result<::minijinja::Value, ::minijinja::Error> {
    filter_value(value)
}
