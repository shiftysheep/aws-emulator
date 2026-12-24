// SPDX-License-Identifier: CC0-1.0

//! This emulator's own runtime source COMPILED, held apart from the interpreters that run it.
//!
//! The source ([`super::super::bootstrap`]'s `RUNTIME_SOURCE`) is a constant of this crate and the
//! compiler is deterministic, so what it compiles to is the same bytecode for every execution
//! environment — while compiling it is a tenth of a second of this HOST per environment, which an
//! estate standing one environment up per container or per cold start pays once per environment.
//! So the compilation happens once for this process and each environment is handed a code object
//! of its own built from that one compilation.
//!
//! What a run observes is unchanged: the code object a `VirtualMachine` is given belongs to that
//! interpreter, built from the same bytecode the compiler produced, and nothing of one environment
//! is shared with another.

use super::*;

/// What compiling this emulator's own runtime source answers: the bytecode of one unit, held apart
/// from any interpreter so that one compilation serves every environment.
type CompiledUnit = ::rustpython_vm::bytecode::CodeObject<::rustpython_vm::bytecode::ConstantData>;

/// This emulator's own runtime source as the code object `vm` runs, compiled once for this process.
///
/// The compilation's own failure is kept as well as its success, so a source this build cannot
/// compile is reported to every environment rather than being attempted again per environment.
pub(super) fn runtime_code(
    vm: &VirtualMachine,
) -> PyResult<PyRef<::rustpython_vm::builtins::PyCode>> {
    static COMPILED: ::std::sync::OnceLock<Result<CompiledUnit, String>> =
        ::std::sync::OnceLock::new();
    let compiled = COMPILED.get_or_init(|| {
        ::rustpython_vm::compiler::compile(
            super::super::bootstrap::RUNTIME_SOURCE,
            ::rustpython_vm::compiler::Mode::Exec,
            super::RUNTIME_UNIT,
            ::rustpython_vm::compiler::CompileOpts::default(),
        )
        .map_err(|error| error.to_string())
    });
    match compiled {
        Ok(code) => Ok(vm.ctx.new_code(code.clone())),
        Err(why) => Err(vm.new_runtime_error(format!(
            "the Lambda runtime source does not compile: {why}"
        ))),
    }
}
