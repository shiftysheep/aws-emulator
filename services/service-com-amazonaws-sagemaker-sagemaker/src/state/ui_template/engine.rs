// SPDX-License-Identifier: CC0-1.0

//! The ENGINE one worker UI template is rendered by, and every bound that render is given.
//!
//! The rendering itself — what the content means, which objects it grants a worker read access
//! to, and who those reads are made as — is [`super::ui_template`]'s; this module is only the
//! substrate and its ceilings, so the bounds live in ONE place and a reader can see the whole
//! containment argument at once.
//!
//! # What the template may do
//!
//! A worker UI template is CALLER-SUPPLIED TEXT this process evaluates, so the engine it runs
//! on is handed as little as the rendering needs:
//!
//! * no builtin filter, function or test is registered ([`Environment::new`] without the
//!   engine's builtins, which this crate's `Cargo.toml` turns off), so the ONLY callables are
//!   the ones [`super::WorkerUiFilters::register`] registers — each answers from the task
//!   the request carried or from this service's own store, and each caps the string it returns
//!   ([`FILTER_VALUE_LIMIT`]);
//! * no template loader and no second template: `{% include %}`, `{% extends %}` and
//!   `{% macro %}` are not part of the engine at all (the `multi_template` and `macros`
//!   features are off), so no file of the host and no other template is reachable;
//! * nothing escapes of its own accord ([`::minijinja::AutoEscape::None`]), because a worker UI
//!   template IS the markup a worker's browser is served;
//! * the engine opens no socket, no process and no host library, and reads no environment
//!   variable or file: it computes over the values it is handed.
//!
//! # Every bound lives here, in host code no template can reach
//!
//! * STEPS: the engine's own instruction budget ([`RENDER_FUEL`]), charged per instruction and
//!   checked by the engine itself — so a template that loops while emitting NOTHING is stopped
//!   just as one that fills the output is;
//! * DEPTH: the engine's recursion limit ([`RENDER_RECURSION_LIMIT`]);
//! * SIZE: the content one render may produce ([`RENDERED_CONTENT_LIMIT`]), enforced by the
//!   sink it fills;
//! * TIME: a wall clock the sink checks as the render fills it ([`RENDER_DEADLINE`]), beside
//!   the step budget that bounds a render emitting nothing;
//! * MEMORY: a template may not BUILD a value ([`builds_a_value`]) — the assignment and the
//!   concatenation, repetition and arithmetic operators of the engine's own dialect are refused
//!   before the engine is stood up — so everything a render can allocate is what it was handed:
//!   the task (whose `@length` the model caps), the template's own literals (likewise) and the
//!   values this service's filters return ([`FILTER_VALUE_LIMIT`]). That refusal is the memory
//!   bound, because the engine offers no seam at which the SIZE of a value it builds could be
//!   capped, and one such instruction allocates without reference to the step budget, the output
//!   cap or the wall clock;
//! * CONCURRENCY: a render holds one of [`CONCURRENT_RENDERS`] slots ([`super::run_slots`]),
//!   taken before it starts and given back when its THREAD ends, so the ceilings above are not
//!   multiplied by however many calls arrive at once and a render whose caller has already been
//!   answered still holds its slot until it really finishes;
//! * THREAD: the render happens on a blocking thread rather than on the async executor, and the
//!   caller waits [`RENDER_WAIT_CEILING`] for it at most.

use super::*;

use ::minijinja::{AutoEscape, Environment, Error as EngineError, ErrorKind, Value as EngineValue};
use ::std::time::{Duration, Instant};

/// The most content one render may produce, after which the render is stopped and the call
/// answers with the bound it breached rather than with content.
const RENDERED_CONTENT_LIMIT: usize = 1 << 20;

/// How long one render may take before the sink it fills stops it.
const RENDER_DEADLINE: Duration = Duration::from_secs(5);

/// How long the CALLER waits for a render that is still going: the render's own wall clock and
/// the grace its stop needs, so no request is held open for the life of a render.
const RENDER_WAIT_CEILING: Duration = Duration::from_secs(10);

/// The engine instructions one render may execute, charged by the engine itself per
/// instruction. It is what bounds a template that loops without producing any output: such a
/// render fills the sink never, so only a budget the ENGINE checks can end it.
///
/// Generous beside what a worker UI template needs (one substitution and one loop iteration
/// cost a handful of instructions), and far below what a divergent loop would spend.
const RENDER_FUEL: u64 = 500_000;

/// How deeply one render may nest.
const RENDER_RECURSION_LIMIT: usize = 32;

/// The longest string a filter this service registers may answer with, so no chain of them can
/// grow a value without end.
pub const FILTER_VALUE_LIMIT: usize = 128 * 1024;

/// How many worker UI templates this process renders at once, and how long a render waits for
/// one of those slots before it is not performed at all.
const CONCURRENT_RENDERS: usize = 4;
const RENDER_SLOT_WAIT: Duration = Duration::from_secs(2);

/// The slots those concurrent renders are counted out of.
static RENDER_SLOTS: crate::state::run_slots::RunSlots = crate::state::run_slots::RunSlots::new();

/// What one render answered.
pub enum RenderOutcome {
    /// The content the template rendered to.
    Rendered(String),
    /// The template could not be rendered, with what the engine said about it.
    Failed(RenderingFailure),
}

/// Parse and render `template` once over the globals `globals`, with the filters `filters`
/// registers, on a blocking thread and under every bound this module's docs state.
pub async fn render_once(
    template: &str,
    globals: EngineValue,
    filters: WorkerUiFilters,
) -> RenderOutcome {
    let source = template.to_string();
    let rendering = ::tokio::task::spawn_blocking(move || {
        // The slot is taken INSIDE the thread and dropped with it, so a render the caller has
        // given up waiting for still holds its slot until the thread really ends.
        let Some(slot) = RENDER_SLOTS.take(CONCURRENT_RENDERS, RENDER_SLOT_WAIT) else {
            return RenderOutcome::Failed(RenderingFailure {
                code: RENDER_BOUND_CODE.to_string(),
                message: TOO_MANY_RENDERS.to_string(),
            });
        };
        let outcome = render_blocking(&source, &globals, &filters);
        drop(slot);
        outcome
    });
    match ::tokio::time::timeout(RENDER_WAIT_CEILING, rendering).await {
        Ok(Ok(outcome)) => outcome,
        // The render panicked, or it outlasted the wait a caller is held for: no content is
        // claimed for it, and its slot stays taken until its thread ends.
        Ok(Err(error)) => RenderOutcome::Failed(RenderingFailure {
            code: RENDER_BOUND_CODE.to_string(),
            message: format!("the template could not be rendered: {error}"),
        }),
        Err(_) => RenderOutcome::Failed(RenderingFailure {
            code: RENDER_BOUND_CODE.to_string(),
            message: RENDER_TOOK_TOO_LONG.to_string(),
        }),
    }
}

/// Why `template` is one this renderer will not perform at all, and `None` for one it will.
///
/// # The MEMORY bound, and why it is stated over the template rather than over the run
///
/// A worker UI template SUBSTITUTES the values the task carried, loops over them and pipes them
/// through this service's filters. It does not BUILD new ones, and it does not CAPTURE what it
/// renders — the statements that would (an assignment, a scope, a block whose output is
/// captured and re-filtered) and the operators that would (concatenation, repetition,
/// arithmetic) are of the engine's own dialect rather than of the worker-UI one, where the same
/// work is spelled as filters this renderer does not offer, so a worker UI template never
/// carries them.
///
/// They are refused because they are the ONE thing no bound of this module could cap: the
/// engine gives no seam at which the SIZE of a value it builds or captures can be capped, and a
/// single instruction of that kind — a value repeated a million times, or doubled under an
/// assignment — allocates without reference to the step budget, the output cap or the wall
/// clock, all of which bound what is EMITTED into the sink and how MANY instructions run rather
/// than how large one value gets. With them refused, everything a render can allocate is
/// bounded by what it was handed: the task (whose `@length` the model caps), the template's own
/// literals (likewise) and the values this service's filters return, which are capped AS THEY
/// ARE WRITTEN ([`FILTER_VALUE_LIMIT`]).
///
/// The STATEMENTS are decided by an ALLOW-LIST ([`WORKER_UI_STATEMENTS`]) rather than by a list
/// of refusals, so a construct this engine gains later is refused until it is considered, and
/// the operators by the list of those that build a value. The reading is the ENGINE's OWN: the
/// template is tokenized by the engine's tokenizer and the tokens are matched in that stream,
/// so nothing here parses the template language a second time. A template the tokenizer cannot
/// read at all is left to the parse below, which reports the engine's own diagnostic for it.
fn builds_a_value(template: &str) -> Option<String> {
    use ::minijinja::machinery::{tokenize, Token};

    let mut tokens = tokenize(template, false, Default::default(), Default::default());
    // The first identifier after a statement's opening delimiter is the statement's own
    // keyword; the identifiers after it name the values it is about.
    let mut statement_keyword = false;
    while let Some(Ok((token, _span))) = tokens.next() {
        let refused = match &token {
            Token::BlockStart => {
                statement_keyword = true;
                None
            }
            Token::Tilde => Some("~".to_string()),
            Token::Plus => Some("+".to_string()),
            Token::Mul => Some("*".to_string()),
            Token::Pow => Some("**".to_string()),
            Token::Ident(name) if statement_keyword => {
                statement_keyword = false;
                (!WORKER_UI_STATEMENTS.contains(name)).then(|| format!("{{% {name} %}}"))
            }
            _ => {
                statement_keyword = false;
                None
            }
        };
        if let Some(refused) = refused {
            return Some(format!("{TEMPLATE_BUILDS_A_VALUE}: {refused}"));
        }
    }
    None
}

/// The statements a worker UI template is made of: the branch and the loop, which decide WHICH
/// of the values the task carried are rendered and in what order, and the escape of a literal
/// block, which renders text as it stands.
///
/// Everything else the engine's own dialect offers is refused ([`builds_a_value`]): an
/// assignment and a scope bind a value a later statement can grow, and a block whose rendered
/// output is captured (a filter block) fills a value instead of the sink, so neither the output
/// cap nor the wall clock would see it.
const WORKER_UI_STATEMENTS: [&str; 8] = [
    "for", "endfor", "if", "elif", "else", "endif", "raw", "endraw",
];

/// What a template that would build or capture a value is refused with: the rule, then the
/// construct that broke it.
const TEMPLATE_BUILDS_A_VALUE: &str =
    "a worker UI template substitutes, loops over and filters the values its task carried; it \
     may not build new ones or capture what it renders, so this renderer does not perform a \
     template carrying";

/// The render itself: stand the engine up with this service's filter set and its ceilings, and
/// fill the bounded sink with what the template renders to.
fn render_blocking(
    template: &str,
    globals: &EngineValue,
    filters: &WorkerUiFilters,
) -> RenderOutcome {
    // What a render may ALLOCATE is the data it was handed, so a template that would BUILD a
    // value is refused before the engine is stood up at all (see [`builds_a_value`]).
    if let Some(refused) = builds_a_value(template) {
        return RenderOutcome::Failed(RenderingFailure {
            code: RENDER_BOUND_CODE.to_string(),
            message: refused,
        });
    }
    // A fresh engine per render, with NOTHING of the engine's own in it: no filter, no
    // function, no test and no global but the ones registered below, which is the whole
    // callable surface a template has. It holds this render's own grants and nothing of any
    // other call's.
    let mut engine = Environment::empty();
    // A worker UI template IS the markup a worker is served, so nothing is escaped on its way
    // out; what the task supplied reaches the content as the task carried it.
    engine.set_auto_escape_callback(|_name| AutoEscape::None);
    engine.set_fuel(Some(RENDER_FUEL));
    engine.set_recursion_limit(RENDER_RECURSION_LIMIT);
    filters.register(&mut engine);
    let parsed = match engine.template_from_str(template) {
        Ok(parsed) => parsed,
        Err(error) => return engine_failure(&error),
    };
    let mut sink = BoundedOutput::new();
    match parsed.render_to_write(globals.clone(), &mut sink) {
        Ok(_rendered) => RenderOutcome::Rendered(sink.content),
        Err(_) if sink.stopped => RenderOutcome::Failed(RenderingFailure {
            code: RENDER_BOUND_CODE.to_string(),
            message: sink.breach.to_string(),
        }),
        Err(error) => engine_failure(&error),
    }
}

/// What the engine said about a template it could not parse or could not render, as the output's
/// own error: a BOUND the engine itself enforced is reported as the bound it is, and everything
/// else is the template's own failure, relayed rather than reworded.
fn engine_failure(error: &EngineError) -> RenderOutcome {
    let bound = matches!(error.kind(), ErrorKind::OutOfFuel) || is_too_deep(error);
    RenderOutcome::Failed(RenderingFailure {
        code: if bound {
            RENDER_BOUND_CODE.to_string()
        } else {
            TEMPLATE_ERROR_CODE.to_string()
        },
        message: error.to_string(),
    })
}

/// Whether `error` is the engine's own recursion bound rather than a fault of the template's
/// own text. The kind is matched by name so a renamed variant cannot silently become a
/// template error.
fn is_too_deep(error: &EngineError) -> bool {
    format!("{:?}", error.kind()).contains("Recursion")
}

/// What a render stopped by [`RENDER_DEADLINE`] or by the wait a caller is held for reports.
const RENDER_TOOK_TOO_LONG: &str =
    "the template did not finish rendering within the time one render is given";

/// What a render stopped by [`RENDERED_CONTENT_LIMIT`] reports.
const CONTENT_TOO_LARGE: &str = "the template rendered more content than one render may produce";

/// What a render reports that was never performed, because this process was already rendering
/// as many templates at once as it may.
const TOO_MANY_RENDERS: &str =
    "this emulator is rendering as many worker UI templates at once as it may; try again";

/// The sink one render fills, which is where its SIZE and TIME bounds are enforced: it stops the
/// render once the content reaches [`RENDERED_CONTENT_LIMIT`] or the render outlasts
/// [`RENDER_DEADLINE`].
///
/// The step budget is what bounds a render that fills this sink never (see the module docs).
struct BoundedOutput {
    /// What has been rendered so far.
    content: String,
    /// When the render stops being allowed to continue.
    deadline: Instant,
    /// Whether a BOUND is what ended the render, rather than the template itself.
    stopped: bool,
    /// Which bound it was, for the error the call reports.
    breach: &'static str,
}

impl BoundedOutput {
    fn new() -> Self {
        Self {
            content: String::new(),
            deadline: Instant::now() + RENDER_DEADLINE,
            stopped: false,
            breach: "",
        }
    }
}

impl ::std::io::Write for BoundedOutput {
    fn write(&mut self, buf: &[u8]) -> ::std::io::Result<usize> {
        if Instant::now() >= self.deadline {
            self.stopped = true;
            self.breach = RENDER_TOOK_TOO_LONG;
            return Err(::std::io::Error::other(RENDER_TOOK_TOO_LONG));
        }
        if self.content.len().saturating_add(buf.len()) > RENDERED_CONTENT_LIMIT {
            self.stopped = true;
            self.breach = CONTENT_TOO_LARGE;
            return Err(::std::io::Error::other(CONTENT_TOO_LARGE));
        }
        self.content.push_str(&String::from_utf8_lossy(buf));
        Ok(buf.len())
    }

    fn flush(&mut self) -> ::std::io::Result<()> {
        Ok(())
    }
}

/// The value a filter of this service answers with, written through a sink that caps it AS IT
/// IS WRITTEN ([`FILTER_VALUE_LIMIT`]), so no filter and no chain of them can materialise a
/// value larger than one may be — not even for the instant before it is measured.
pub fn filter_value(written: impl ::std::fmt::Display) -> Result<EngineValue, EngineError> {
    let mut capped = CappedValue::default();
    match ::std::fmt::Write::write_fmt(&mut capped, format_args!("{written}")) {
        Ok(()) => Ok(EngineValue::from(capped.text)),
        Err(_) => Err(EngineError::new(ErrorKind::InvalidOperation, VALUE_TOO_LARGE)),
    }
}

/// The sink a filter's value is written through, which refuses the write that would take it
/// past [`FILTER_VALUE_LIMIT`] rather than growing to hold it.
#[derive(Debug, Default)]
struct CappedValue {
    text: String,
}

impl ::std::fmt::Write for CappedValue {
    fn write_str(&mut self, written: &str) -> ::std::fmt::Result {
        if self.text.len().saturating_add(written.len()) > FILTER_VALUE_LIMIT {
            return Err(::std::fmt::Error);
        }
        self.text.push_str(written);
        Ok(())
    }
}

/// What a filter answers when the value it would return is larger than one may be.
const VALUE_TOO_LARGE: &str = "the value is larger than a worker UI template's filter may answer \
                               with";

/// The engine's reading of one JSON value the task carried: an object's fields, a list's
/// elements and a scalar as the engine's own values, so a template reads `task.input.<field>`
/// and loops over `task.input.<list>` the way it reads any value.
///
/// The walk follows the DOCUMENT's own shape, whose depth the JSON reader that parsed it has
/// already bounded, and it copies nothing the document does not hold.
pub fn engine_value(json: &::serde_json::Value) -> EngineValue {
    match json {
        ::serde_json::Value::Null => EngineValue::from(()),
        ::serde_json::Value::Bool(held) => EngineValue::from(*held),
        ::serde_json::Value::Number(held) => held
            .as_i64()
            .map(EngineValue::from)
            .or_else(|| held.as_f64().map(EngineValue::from))
            .unwrap_or_else(|| EngineValue::from(held.to_string())),
        ::serde_json::Value::String(held) => EngineValue::from(held.as_str()),
        ::serde_json::Value::Array(held) => {
            EngineValue::from(held.iter().map(engine_value).collect::<Vec<EngineValue>>())
        }
        ::serde_json::Value::Object(held) => EngineValue::from(
            held.iter()
                .map(|(name, held)| (name.clone(), engine_value(held)))
                .collect::<::std::collections::BTreeMap<String, EngineValue>>(),
        ),
    }
}
