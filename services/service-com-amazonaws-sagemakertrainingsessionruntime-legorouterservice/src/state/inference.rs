// SPDX-License-Identifier: CC0-1.0

//! The INFERENCE REQUEST both inference operations serve, and the chat completion they
//! answer it with.
//!
//! `SampleTrainingSession` and `SampleTrainingSessionWithResponseStream` "pass the request
//! body to the model without modification", so the body is the MODEL's to accept or refuse
//! and not this service's: what the session's lifecycle decides is only whether the request
//! reaches the model at all ([`super::SessionAdmission`]). What the MODEL then refuses is a
//! body it cannot serve, before it generates anything ([`inference_request`]): a body that
//! is not JSON, one that names no `model`, one asking for a number of completions this path
//! does not serve and one whose token ceiling is outside the range it serves. Everything
//! else the body carries is served, including the per-token scores it asks for
//! ([`super::completion_logprobs`]).
//!
//! The answer is the one the chat completion protocol defines, which is what
//! `SampleResponseStream` describes for the streaming surface: "Each event is a
//! `data: {JSON}` line containing a chat completion chunk, and the stream is terminated by
//! `data: [DONE]`." So the streaming surface frames the completion as those chunks
//! ([`chat_completion_stream_body`]) and the synchronous one as the single completion object
//! they add up to ([`chat_completion_body`]), from one computed answer
//! ([`chat_completion`]).
//!
//! NO LANGUAGE MODEL RUNS IN THIS EMULATOR, and nothing here pretends otherwise: the text
//! of every completion is [`NO_COMPLETION_MODEL_NOTICE`], a sentence that says in so many
//! words that no model generated it. It is never the request's own content answered back,
//! nor a continuation invented for a vocabulary this emulator does not hold.
//!
//! Everything AROUND that text is real and computed from the request that was served:
//! `prompt_tokens` is the count a real byte-pair encoder gives the prompt the body carried,
//! `completion_tokens` the count of the tokens actually served, the completion is cut to the
//! body's own `max_tokens` and reports `length` exactly when that cut is what ended it, and
//! the deltas of a streamed completion are the pieces those very tokens decode to, so a
//! client that concatenates them reads exactly the text the synchronous surface answers.

use ::std::sync::atomic::{AtomicU64, Ordering};
use ::std::time::{SystemTime, UNIX_EPOCH};

use ::serde_json::{json, Value};

use super::completion_logprobs::{
    sample_logprobs_over_limit, token_logprob_entries, MAX_TOP_LOGPROBS,
};
use super::sampled_tokens::{decode_bytes, encode};
use super::{SampleRefusal, STOP_REASON_LENGTH, STOP_REASON_STOP};

/// What every completion this emulator serves says, in the words of the sibling surface's
/// own notice ([`super::NO_LANGUAGE_MODEL_NOTICE`]): no model generated it.
///
/// A token ceiling is a CUT on the completion rather than a target, so this is the whole
/// text and a ceiling below its length is what ends the completion early.
pub const NO_COMPLETION_MODEL_NOTICE: &str =
    "This SageMaker training-session runtime emulator runs no language model, so no text \
     was generated for this inference request.";

/// The member of a chat completion request that names the model to serve it: the one thing
/// the model needs before it can generate anything, and so the one member whose absence is
/// refused rather than served.
pub const MODEL_MEMBER: &str = "model";

/// The member that caps how many tokens may be generated for the request.
const MAX_TOKENS_MEMBER: &str = "max_tokens";

/// The member that asks for how many completions to generate for the request.
const COMPLETIONS_MEMBER: &str = "n";

/// The member that asks for the score of every token that is served.
const LOGPROBS_MEMBER: &str = "logprobs";

/// The member that asks how many ranked alternatives each served token is reported beside.
const TOP_LOGPROBS_MEMBER: &str = "top_logprobs";

/// How many completions one request of this path is served.
///
/// A request is answered as ONE completion — the synchronous surface answers a single
/// `chat.completion` object and the streaming one frames a single choice — so a body asking
/// for any other number of them is asking for something this path does not serve.
const SERVED_COMPLETIONS: i64 = 1;

/// The fewest tokens a body may ask to have generated.
///
/// A ceiling of zero (or below) asks for a completion with nothing in it, which is not a
/// completion the model can serve.
pub const MIN_MAX_TOKENS: i64 = 1;

/// The most tokens a body may ask to have generated: the cap this service's inference path
/// serves a single request under, stated once here rather than at each use.
pub const MAX_MAX_TOKENS: i64 = 131_072;

/// `object` of the single completion the synchronous surface answers.
const COMPLETION_OBJECT: &str = "chat.completion";

/// `object` of each chunk the streaming surface frames: "Each event is a `data: {JSON}`
/// line containing a chat completion chunk" — `SampleResponseStream`.
const COMPLETION_CHUNK_OBJECT: &str = "chat.completion.chunk";

/// The role a generated message carries.
const ASSISTANT_ROLE: &str = "assistant";

/// The Server-Sent Events marker that terminates a streamed completion: "the stream is
/// terminated by `data: [DONE]`" — `SampleResponseStream`.
const STREAM_TERMINATOR: &[u8] = b"data: [DONE]\n\n";

/// The prefix of one Server-Sent Event, and the blank line that ends it.
const EVENT_PREFIX: &[u8] = b"data: ";
/// See [`EVENT_PREFIX`].
const EVENT_SEPARATOR: &[u8] = b"\n\n";

/// How a request that names no member the model needs is worded: the member that is
/// missing, then the fixed text.
///
/// The member name is the body field that is absent, so the same sentence states whichever
/// one it is.
pub fn member_is_required(member: &str) -> String {
    format!("{member} is required")
}

/// How a body that is not a request at all is refused: a body the chat completion protocol
/// cannot be read from is reported as the body it is, not as a member of it.
#[must_use]
pub fn invalid_request_body() -> String {
    "Invalid request body".to_string()
}

/// How a body asking for a number of completions this path does not serve is refused.
#[must_use]
pub fn single_completion_only() -> String {
    format!(
        "{COMPLETIONS_MEMBER} must be {SERVED_COMPLETIONS} on this path; request multiple \
         completions as separate calls"
    )
}

/// How a body whose token ceiling is outside what the path serves is refused: the bounds
/// are the service's own ([`MIN_MAX_TOKENS`] and [`MAX_MAX_TOKENS`]) and no value of the
/// request is quoted back.
#[must_use]
pub fn max_tokens_out_of_range() -> String {
    format!(
        "{MAX_TOKENS_MEMBER} must be an integer between {MIN_MAX_TOKENS} and {MAX_MAX_TOKENS}"
    )
}

/// Why an inference call whose completion could not be encoded is reported as a server
/// error: the vocabulary every served completion is tokenized with could not be built, so
/// this emulator has nothing to serve for the request.
pub fn no_inference_vocabulary() -> String {
    "This SageMaker training-session runtime emulator could not build the vocabulary an \
     inference completion is tokenized with, so no completion was served."
        .to_string()
}

/// One inference request, as the model reads it off the body that arrived.
#[derive(Debug, Clone)]
pub struct InferenceRequest {
    /// The model the body named ([`MODEL_MEMBER`]).
    pub model: String,
    /// How many tokens the prompt the body carried encodes to, which is what the prefill
    /// phase of a completion is given.
    pub prompt_tokens: i32,
    /// The ceiling the body put on how many tokens may be generated, and `None` for a body
    /// that named none.
    pub max_tokens: Option<i32>,
    /// Whether the body asked for the score of every token that is served
    /// ([`LOGPROBS_MEMBER`]).
    pub logprobs: bool,
    /// How many ranked alternatives per served token the body asked for
    /// ([`TOP_LOGPROBS_MEMBER`]), as the body stated it, and `None` for a body that asked
    /// for none.
    pub top_logprobs: Option<i64>,
}

impl InferenceRequest {
    /// How many ranked alternatives each served token is reported beside, and `None` when
    /// the body asked for no per-token scores at all — in which case the completion carries
    /// no scores either.
    ///
    /// A body that asks for scores without saying how many candidates to report them beside
    /// is served the scores alone, which is what asking for none of them means.
    #[must_use]
    pub fn logprob_alternatives(&self) -> Option<usize> {
        if !self.logprobs {
            return None;
        }
        let requested = self.top_logprobs.unwrap_or(0).clamp(0, MAX_TOP_LOGPROBS);
        Some(usize::try_from(requested).unwrap_or(0))
    }

    /// Why the number of alternatives the body asked for cannot be served, and `None` when
    /// it is within the protocol's maximum.
    ///
    /// The bound is on the MEMBER, so a body that states a number above it is refused
    /// whatever else it asked for.
    #[must_use]
    pub fn logprobs_over_limit(&self) -> Option<String> {
        self.top_logprobs
            .filter(|requested| *requested > MAX_TOP_LOGPROBS)
            .map(sample_logprobs_over_limit)
    }
}

/// The inference request `body` carries, or the refusal the model answers it with.
///
/// The body is passed to the model "without modification", and the model refuses a body it
/// cannot serve before it generates anything — which is what this answers, with the modelled
/// `ValidationException`:
///
/// * a body that is not JSON at all is not a request ([`invalid_request_body`]);
/// * a chat completion request is served FOR a model, so a parseable body that names no
///   `model` is refused with the member that is missing ([`member_is_required`]);
/// * a body asking for a number of completions this path does not serve
///   ([`single_completion_only`]) or for a token ceiling outside the range it serves
///   ([`max_tokens_out_of_range`]) asks for something no completion of this path can be,
///   and is refused against the bound rather than quietly served as something else.
///
/// A member set to JSON `null` states no value, exactly as an absent member does, so it is
/// read as the member being unset rather than as a value outside the bound.
pub fn inference_request(body: Option<&[u8]>) -> Result<InferenceRequest, SampleRefusal> {
    let document = body.and_then(|bytes| ::serde_json::from_slice::<Value>(bytes).ok());
    let Some(document) = document else {
        return Err(SampleRefusal::Validation(invalid_request_body()));
    };
    let model = document
        .get(MODEL_MEMBER)
        .and_then(Value::as_str)
        .filter(|model| !model.is_empty());
    let Some(model) = model else {
        return Err(SampleRefusal::Validation(member_is_required(MODEL_MEMBER)));
    };
    if let Some(completions) = stated(&document, COMPLETIONS_MEMBER) {
        if completions.as_i64() != Some(SERVED_COMPLETIONS) {
            return Err(SampleRefusal::Validation(single_completion_only()));
        }
    }
    let max_tokens = match stated(&document, MAX_TOKENS_MEMBER) {
        None => None,
        Some(value) => {
            let cap = value
                .as_i64()
                .filter(|cap| (MIN_MAX_TOKENS..=MAX_MAX_TOKENS).contains(cap));
            let Some(cap) = cap else {
                return Err(SampleRefusal::Validation(max_tokens_out_of_range()));
            };
            Some(i32::try_from(cap).unwrap_or(i32::MAX))
        }
    };
    Ok(InferenceRequest {
        model: model.to_string(),
        prompt_tokens: prompt_token_count(&document),
        max_tokens,
        logprobs: stated(&document, LOGPROBS_MEMBER)
            .and_then(Value::as_bool)
            .unwrap_or(false),
        top_logprobs: stated(&document, TOP_LOGPROBS_MEMBER).and_then(Value::as_i64),
    })
}

/// The value `member` states on `document`, and `None` when it states none: a member set to
/// JSON `null` carries no value, which is the same thing an absent member says.
fn stated<'a>(document: &'a Value, member: &str) -> Option<&'a Value> {
    document.get(member).filter(|value| !value.is_null())
}

/// The text the prompt of a chat completion request carries: the content of every message,
/// in order, and the plain `prompt` member a completion request carries instead.
///
/// A message's content is either one string or the ordered parts of a multi-part message,
/// whose text parts are the text of it.
fn prompt_text(document: &Value) -> String {
    let mut text = String::new();
    let mut push = |piece: &str| {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(piece);
    };
    if let Some(prompt) = document.get("prompt").and_then(Value::as_str) {
        push(prompt);
    }
    let messages = document
        .get("messages")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    for message in messages {
        match message.get("content") {
            Some(Value::String(content)) => push(content),
            Some(Value::Array(parts)) => {
                for part in parts {
                    if let Some(piece) = part.get("text").and_then(Value::as_str) {
                        push(piece);
                    }
                }
            }
            _ => {}
        }
    }
    text
}

/// How many tokens the prompt of `document` encodes to, counted with the same byte-pair
/// encoder every token this service serves is drawn from, and `0` for a request that
/// carried no prompt text at all.
fn prompt_token_count(document: &Value) -> i32 {
    let text = prompt_text(document);
    if text.is_empty() {
        return 0;
    }
    encode(&text).map_or(0, |tokens| {
        i32::try_from(tokens.len()).unwrap_or(i32::MAX)
    })
}

/// One computed completion: what was generated, how it ended, and the tokens it accounts
/// for.
#[derive(Debug, Clone)]
pub struct ChatCompletion {
    /// The completion's own id, minted per answer.
    pub id: String,
    /// `created`: the instant the completion was served, in whole seconds since the epoch,
    /// as the chat completion protocol carries it.
    pub created: i64,
    /// The model that SERVED the request: the checkpoint the call resolved to, or the base
    /// model of the session when it holds no checkpoint yet.
    pub model: String,
    /// The pieces the generated tokens decode to, in order — the deltas a streamed
    /// completion carries, and the text of the completion when joined.
    pub pieces: Vec<ServedPiece>,
    /// `finish_reason`: [`STOP_REASON_STOP`] for a completion that finished inside its
    /// token ceiling, [`STOP_REASON_LENGTH`] for one that ceiling cut.
    pub finish_reason: &'static str,
    /// `usage.prompt_tokens`: the tokens the prompt was prefilled with.
    pub prompt_tokens: i32,
    /// `usage.completion_tokens`: the tokens that were generated.
    pub completion_tokens: i32,
    /// How many ranked alternatives each served token is reported beside, as the body asked
    /// ([`InferenceRequest::logprob_alternatives`]), and `None` for a completion whose
    /// request asked for no per-token scores — which then carries no `logprobs` at all.
    pub logprob_alternatives: Option<usize>,
}

/// One piece of a generated completion: the text it carries and the vocabulary tokens it
/// is.
///
/// A vocabulary token is a sequence of BYTES, so one token need not be whole text on its
/// own and a piece is the smallest run of tokens that is: the piece's text is what a stream
/// delivers as one delta, and its tokens are what the completion accounts for and scores.
#[derive(Debug, Clone)]
pub struct ServedPiece {
    /// The text this piece decodes to.
    pub text: String,
    /// The tokens it is, in the order they were served.
    pub tokens: Vec<i32>,
}

impl ChatCompletion {
    /// The whole generated text: the pieces in the order they were served.
    #[must_use]
    pub fn text(&self) -> String {
        self.pieces.iter().map(|piece| piece.text.as_str()).collect()
    }

    /// Every token the completion served, in order — one per token `usage.completion_tokens`
    /// accounts for.
    fn served_tokens(&self) -> Vec<i32> {
        self.pieces
            .iter()
            .flat_map(|piece| piece.tokens.iter().copied())
            .collect()
    }

    /// The `logprobs` block reported for `tokens` — one scored entry per token — and `None`
    /// when the request asked for no per-token scores, in which case no choice carries the
    /// member at all.
    fn logprobs_block(&self, tokens: &[i32]) -> Option<Value> {
        let alternatives = self.logprob_alternatives?;
        Some(json!({"content": token_logprob_entries(tokens, alternatives)}))
    }

    /// `usage`, as both surfaces report it.
    fn usage(&self) -> Value {
        json!({
            "prompt_tokens": self.prompt_tokens,
            "completion_tokens": self.completion_tokens,
            "total_tokens": i64::from(self.prompt_tokens) + i64::from(self.completion_tokens),
        })
    }

    /// One chunk of the streamed completion, carrying `delta`, `finish_reason` and the
    /// scores of the tokens that chunk delivered.
    fn chunk(&self, delta: Value, finish_reason: Option<&str>, logprobs: Option<Value>) -> Value {
        let mut choice = json!({"index": 0, "delta": delta, "finish_reason": finish_reason});
        if let (Some(choice), Some(logprobs)) = (choice.as_object_mut(), logprobs) {
            choice.insert("logprobs".to_string(), logprobs);
        }
        json!({
            "id": self.id,
            "object": COMPLETION_CHUNK_OBJECT,
            "created": self.created,
            "model": self.model,
            "choices": [choice],
        })
    }
}

/// The completion served for `request` by the model `served_model`, at `now`.
///
/// `None` when the vocabulary the completion is tokenized with could not be built: there is
/// then nothing to serve, and the call reports that ([`no_inference_vocabulary`]) rather
/// than an empty completion dressed as a generated one.
pub fn chat_completion(
    request: &InferenceRequest,
    served_model: &str,
    now: SystemTime,
) -> Option<ChatCompletion> {
    let mut tokens = encode(NO_COMPLETION_MODEL_NOTICE)?;
    // A ceiling the body set is a CUT on what is generated, and that cut is what ended the
    // completion; a body that named none is served whole. A ceiling below zero allows no
    // token, which is the same cut.
    let finish_reason = match request.max_tokens {
        Some(cap) if tokens.len() > usize::try_from(cap).unwrap_or(0) => {
            tokens.truncate(usize::try_from(cap).unwrap_or(0));
            STOP_REASON_LENGTH
        }
        _ => STOP_REASON_STOP,
    };
    let completion_tokens = i32::try_from(tokens.len()).unwrap_or(i32::MAX);
    let created = now
        .duration_since(UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0);
    Some(ChatCompletion {
        id: completion_id(served_model, now),
        created,
        model: served_model.to_string(),
        pieces: served_pieces(&tokens),
        finish_reason,
        prompt_tokens: request.prompt_tokens,
        completion_tokens,
        logprob_alternatives: request.logprob_alternatives(),
    })
}

/// The pieces `tokens` decode to, in order, each carrying the tokens it is.
///
/// A vocabulary token is a sequence of BYTES, so one token need not be whole text on its
/// own: bytes are accumulated until they are text, which is what makes the pieces join back
/// into exactly the text the tokens encode — and every token stays accounted for on the
/// piece that delivered it, so the pieces hold exactly the tokens that were served.
fn served_pieces(tokens: &[i32]) -> Vec<ServedPiece> {
    let mut pieces: Vec<ServedPiece> = Vec::with_capacity(tokens.len());
    let mut pending: Vec<u8> = Vec::new();
    let mut pending_tokens: Vec<i32> = Vec::new();
    for token in tokens {
        match decode_bytes(&[*token]) {
            Some(bytes) => pending.extend_from_slice(&bytes),
            None => continue,
        }
        pending_tokens.push(*token);
        match String::from_utf8(::std::mem::take(&mut pending)) {
            Ok(text) => pieces.push(ServedPiece {
                text,
                tokens: ::std::mem::take(&mut pending_tokens),
            }),
            // Not text yet: the next token's bytes finish it.
            Err(incomplete) => pending = incomplete.into_bytes(),
        }
    }
    if !pending.is_empty() {
        pieces.push(ServedPiece {
            text: String::from_utf8_lossy(&pending).into_owned(),
            tokens: pending_tokens,
        });
    }
    pieces
}

/// The id one completion is served under, in the `chatcmpl-` form the chat completion
/// protocol uses.
///
/// Minted per answer from the serving instant and a process counter, so no two completions
/// share an id and the id is not a guessable sequence; nothing of the caller's request goes
/// into it.
fn completion_id(served_model: &str, now: SystemTime) -> String {
    use ::sha2::{Digest, Sha256};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let millis = now
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_millis())
        .unwrap_or(0);
    let seed = format!(
        "{served_model}:{millis}:{}",
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let digest = Sha256::digest(seed.as_bytes());
    format!("chatcmpl-{}", &::hex::encode(digest)[..24])
}

/// The body the SYNCHRONOUS inference surface answers: the one completion object the
/// chunks below add up to.
pub fn chat_completion_body(completion: &ChatCompletion) -> Vec<u8> {
    let mut choice = json!({
        "index": 0,
        "message": {"role": ASSISTANT_ROLE, "content": completion.text()},
        "finish_reason": completion.finish_reason,
    });
    // One entry per token the completion served, when the body asked for them.
    if let (Some(object), Some(logprobs)) = (
        choice.as_object_mut(),
        completion.logprobs_block(&completion.served_tokens()),
    ) {
        object.insert("logprobs".to_string(), logprobs);
    }
    let body = json!({
        "id": completion.id,
        "object": COMPLETION_OBJECT,
        "created": completion.created,
        "model": completion.model,
        "choices": [choice],
        "usage": completion.usage(),
    });
    ::serde_json::to_vec(&body).unwrap_or_else(|_| b"{}".to_vec())
}

/// The body the STREAMING inference surface answers: the completion as Server-Sent Events.
///
/// The order is the order a chat completion is streamed in — the role the generated message
/// carries, then one event per piece of generated text, then the event that states why
/// generation finished, then the one that accounts the tokens — and the stream is terminated
/// by `data: [DONE]`, as `SampleResponseStream` documents.
pub fn chat_completion_stream_body(completion: &ChatCompletion) -> Vec<u8> {
    let mut body = Vec::new();
    push_event(
        &mut body,
        &completion.chunk(json!({"role": ASSISTANT_ROLE, "content": ""}), None, None),
    );
    // Each piece carries the scores of the very tokens it delivered, so the stream's entries
    // add up to one per token the completion accounts for.
    for piece in &completion.pieces {
        push_event(
            &mut body,
            &completion.chunk(
                json!({"content": piece.text}),
                None,
                completion.logprobs_block(&piece.tokens),
            ),
        );
    }
    push_event(
        &mut body,
        &completion.chunk(json!({}), Some(completion.finish_reason), None),
    );
    // The accounting chunk carries no choice of its own: it reports the usage of the
    // completion that was just served.
    push_event(
        &mut body,
        &json!({
            "id": completion.id,
            "object": COMPLETION_CHUNK_OBJECT,
            "created": completion.created,
            "model": completion.model,
            "choices": [],
            "usage": completion.usage(),
        }),
    );
    body.extend_from_slice(STREAM_TERMINATOR);
    body
}

/// The body a stream that cannot be served carries: the single `data: {"error": {...}}`
/// event the chat completion protocol delivers a fault as, and no completion chunk.
///
/// "If an error occurs after streaming has started, it is delivered as a
/// `data: {\"error\": {...}}` event" — so this body carries that one event in place of the
/// chunks a served completion would frame. It is still closed by the `data: [DONE]`
/// terminator every stream this surface answers ends with, so a client that reads events up
/// to the terminator reads the error rather than waiting on a stream that never ends. The
/// error object is the chat completion protocol's own: the sentence that states the fault,
/// the class of request fault it is, the parameter it is about and the status that class is.
pub fn stream_error_event_body(message: &str, param: &str) -> Vec<u8> {
    let mut body = Vec::new();
    push_event(
        &mut body,
        &json!({
            "error": {
                "message": message,
                "type": BAD_REQUEST_ERROR_TYPE,
                "param": param,
                "code": BAD_REQUEST_ERROR_CODE,
            }
        }),
    );
    body.extend_from_slice(STREAM_TERMINATOR);
    body
}

/// The in-band error event of a request fault the stream reports after it has started: the
/// class the chat completion protocol names it, and the status that class carries.
const BAD_REQUEST_ERROR_TYPE: &str = "BadRequestError";
/// See [`BAD_REQUEST_ERROR_TYPE`].
const BAD_REQUEST_ERROR_CODE: u16 = 400;

/// Frame one `data: {JSON}` event onto `body`.
fn push_event(body: &mut Vec<u8>, event: &Value) {
    body.extend_from_slice(EVENT_PREFIX);
    match ::serde_json::to_vec(event) {
        Ok(json) => body.extend_from_slice(&json),
        Err(_) => body.extend_from_slice(b"{}"),
    }
    body.extend_from_slice(EVENT_SEPARATOR);
}
