// SPDX-License-Identifier: CC0-1.0

//! The ONE sized thread this test target assembles the router on.
//!
//! Assembling the whole emulator costs stack (see `boot_serve.rs`), so a suite that builds it
//! runs on a thread it sizes itself. `std::thread::Builder::spawn` is generic over the body
//! it is handed, so a suite spawning one inline has the whole spawn-and-join machinery
//! compiled into this target AGAIN, once per body: this target links every service crate, and
//! its compiled code has to stay inside the x86-64 link budget.
//!
//! [`on_a_sized_thread`] hands the body to a NON-GENERIC inner driver as a trait object, so
//! that machinery is compiled once for the whole target however many suites use it — the same
//! shape `zz_sdb_probe::on_a_sized_thread` already states for the Amazon SimpleDB suite.

/// Run `cases` on a thread named `name` with `stack_size` bytes of stack, and fail the test
/// with whatever it panicked with.
///
/// The generic parameter is boxed immediately, so each caller contributes only the coercion
/// and the one inner driver below is what carries the spawn, the wait and the panic.
pub(crate) fn on_a_sized_thread(
    name: &'static str,
    stack_size: usize,
    cases: impl FnOnce() + Send + 'static,
) {
    fn driven(name: &'static str, stack_size: usize, cases: Box<dyn FnOnce() + Send + 'static>) {
        std::thread::Builder::new()
            .name(name.to_string())
            .stack_size(stack_size)
            .spawn(cases)
            .expect("the sized thread spawns")
            .join()
            .expect("the suite runs to completion");
    }
    driven(name, stack_size, Box::new(cases));
}
