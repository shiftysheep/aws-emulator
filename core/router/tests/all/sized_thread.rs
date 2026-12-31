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
//!
//! [`driving`] is the same shape for the OTHER machinery a suite instantiates once per body:
//! `tokio::runtime::Runtime::block_on` is generic over the future it drives, so every
//! `runtime.block_on(async { … })` written inline compiles the whole current-thread scheduler
//! entry into this target again, once per `async` block — and this target holds hundreds of
//! them. Driving the body as a pinned trait object compiles that entry once instead.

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

/// Drive `body` to completion on `runtime`, exactly as `runtime.block_on(body)` does.
///
/// The future is pinned onto the heap and handed to a NON-GENERIC inner driver, so the
/// current-thread scheduler entry `Runtime::block_on` expands to is compiled ONCE for this
/// whole test target rather than once per `async` block a suite writes. Each caller
/// contributes only the coercion.
///
/// A suite whose body yields a VALUE keeps `runtime.block_on` — the shared driver answers for
/// the bodies that yield nothing, which is what a suite driving the emulator and asserting as
/// it goes writes.
pub(crate) fn driving(
    runtime: &::tokio::runtime::Runtime,
    body: impl std::future::Future<Output = ()>,
) {
    fn driven(
        runtime: &::tokio::runtime::Runtime,
        body: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + '_>>,
    ) {
        runtime.block_on(body);
    }
    driven(runtime, Box::pin(body));
}
