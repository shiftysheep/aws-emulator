// SPDX-License-Identifier: CC0-1.0

//! The `Buffer` BUILT-IN the later function runtime provides: the byte container the stored
//! code reads and writes binary with.
//!
//! `FunctionRuntime`'s two values differ in the globals a run is prepared with, and `Buffer` is
//! one of the later runtime's: code stored against it reaches `Buffer.from(text, encoding)`,
//! whose result carries the BYTES of that text (so its `length` is the byte count, not the
//! character count) and renders them back under `toString(encoding)`. Code stored against the
//! earlier runtime reaches no such global, so the same statement is a read of something that
//! does not exist — which is what tells the two runtimes apart.
//!
//! # What it is made of
//!
//! Nothing of the container is written here. It is the ONE byte container this emulator keeps
//! for every service that runs guest JavaScript
//! ([`::service_common::node_guest_modules::BUFFER_SOURCE`]), so this runtime and the ones the
//! function services run cannot answer a guest differently about the same documented behaviour.
//! The two codings that are coding rather than language — hex and base64, in both its alphabets
//! — are not in that container either: it requires them as the seam module its runtime mounts
//! ([`::service_common::node_guest_modules::CODINGS_MODULE`]), and this module's own part is
//! that seam, bound to the shared computations the crates this emulator links state
//! ([`::service_common::node_guest_modules::text_codings`]).
//!
//! Those two host functions take a coding name and bytes and answer bytes or text; neither
//! opens a file, a socket, an environment or a thread. Each is handed to the engine as a global
//! that [`CODINGS_SOURCE`] captures and then DELETES, inside the one host call that builds the
//! seam, so the running code reaches them only through the container's own closures — the way
//! the console's writer and the built-in modules' computations are handed over.
//!
//! # What bounds it
//!
//! The bytes one call is handed are the RUN's own: the code assembles them inside the engine,
//! so the memory ceiling of the run ([`super::function_runtime`]) caps what can reach a host
//! call, and a buffer past that ceiling ends the run as the memory stop it is. The host copy of
//! one call's data is proportional to that bounded text and lives only for the call.

use ::rquickjs::{CatchResultExt, Ctx, Value};
use ::rquickjs::function::Func;

use ::service_common::node_guest_modules::{text_codings, BUFFER_SOURCE};

/// The seam module the shared container requires its text codings under, re-exported so the
/// `require` of this runtime serves that one name ([`super::function_builtin_modules`]).
pub use ::service_common::node_guest_modules::CODINGS_MODULE as TEXT_CODINGS_MODULE;

/// Install the `Buffer` built-in, before any of the caller's code is compiled.
///
/// Called only for a run whose stored runtime provides it
/// ([`super::function_environment::FunctionEnvironment::later_runtime`]), so code stored
/// against the earlier runtime finds no such global. The container is evaluated as the module
/// it is written as and the global is bound to the container it exported — the global is what
/// the runtime documents, so no module name of its own is served for it.
pub fn install_buffer(ctx: &Ctx<'_>) -> Result<(), String> {
    ctx.eval::<Value<'_>, _>(super::function_builtin_modules::core_module_source(&format!(
        "{BUFFER_SOURCE}\n;globalThis.Buffer = module.exports.Buffer;\n"
    )))
    .catch(ctx)
    .map(|_| ())
    .map_err(|caught| format!("the Buffer could not be installed: {caught}"))
}

/// Hand the text codings the container converts bytes with to the engine, as the globals
/// [`CODINGS_SOURCE`] captures and then removes.
pub fn install_text_codings(ctx: &Ctx<'_>) -> ::rquickjs::Result<()> {
    let globals = ctx.globals();
    globals.set(
        HOST_ENCODE_NAME,
        Func::from(|coding: String, bytes: Vec<u8>| text_codings::encode(&coding, bytes)),
    )?;
    globals.set(
        HOST_DECODE_NAME,
        Func::from(|coding: String, text: String| text_codings::decode(&coding, &text)),
    )
}

/// The globals the two shared computations are handed to the engine as, and which
/// [`CODINGS_SOURCE`] removes again once the seam holds them.
const HOST_ENCODE_NAME: &str = "__cfHostCodingEncode";
const HOST_DECODE_NAME: &str = "__cfHostCodingDecode";

/// The seam module the shared container requires its codings under
/// ([`TEXT_CODINGS_MODULE`]): this runtime's binding of that module to the shared computations,
/// which it captures and then deletes from the global object.
pub const CODINGS_SOURCE: &str = r##"
var hostEncode = globalThis.__cfHostCodingEncode;
var hostDecode = globalThis.__cfHostCodingDecode;
delete globalThis.__cfHostCodingEncode;
delete globalThis.__cfHostCodingDecode;
exports.encode = function (coding, bytes) { return hostEncode(coding, bytes); };
exports.decode = function (coding, text) { return hostDecode(coding, text); };
"##;
