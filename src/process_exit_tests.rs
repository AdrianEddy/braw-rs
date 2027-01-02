// SPDX-License-Identifier: MIT OR Apache-2.0

//! What a process waits for as it ends, seen at a real exit: a test runs its own program again
//! as a child, which leaves work to a thread and exits. The GPU driver is a stand-in, an exit
//! handler that says when the driver goes and takes its time over it.

use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Set in the child's environment.
const CHILD: &str = "BRAW_PROCESS_EXIT_CHILD";
const DONE: &str = "done while the driver was there";
const TOO_LATE: &str = "in the driver after it had gone";
/// Longer than an exit takes that waits for nothing.
pub(crate) const WORK: Duration = Duration::from_millis(300);

static DRIVER_GOES: AtomicBool = AtomicBool::new(false);

unsafe extern "C" {
    fn atexit(handler: extern "C" fn()) -> core::ffi::c_int;
    fn _exit(status: core::ffi::c_int) -> !;
}

extern "C" fn driver_goes() {
    DRIVER_GOES.store(true, Ordering::SeqCst);
    std::thread::sleep(2 * WORK);
}

/// Registers the driver's exit handler, as a driver does when it is loaded.
pub(crate) fn load_driver() {
    // SAFETY: a plain function that unwinds nowhere.
    assert_eq!(unsafe { atexit(driver_goes) }, 0);
}

/// Stands for an object of the driver's, whose drop takes the driver a while.
pub(crate) struct InDriver;

impl Drop for InDriver {
    fn drop(&mut self) {
        let until = Instant::now() + WORK;
        while Instant::now() < until && !DRIVER_GOES.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(1));
        }
        println!("{}", if DRIVER_GOES.load(Ordering::SeqCst) { TOO_LATE } else { DONE });
    }
}

/// Run `child`, which leaves one [`InDriver`] to a thread, in a process of its own, and check
/// that the exit waited for it. `module` is the test's `module_path!()`, `name` its function.
pub(crate) fn driver_work_is_done_at_exit(module: &str, name: &str, child: impl FnOnce()) {
    if std::env::var_os(CHILD).is_some() {
        // One that hangs ends itself.
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(40));
            // SAFETY: ends the process as it is.
            unsafe { _exit(99) }
        });
        child();
        return;
    }
    let (_, module) = module.split_once("::").expect("a module of the crate");
    let out = Command::new(std::env::current_exe().expect("this program"))
        .args(["--exact", &format!("{module}::{name}"), "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .stdin(Stdio::null())
        .output()
        .expect("the child runs");
    let printed = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "the child failed ({}):\n{printed}", out.status);
    assert!(printed.contains(DONE) && !printed.contains(TOO_LATE), "{printed}");
}
