//! SIGINT and SIGTERM (ffmpeg-skill's runner.install_signal_handlers()): the running child is
//! stopped, its partial output removed, and the run ends with a failure document (kind interrupted,
//! exit 130 or 143). The handler only notes the signal; the loop that waits for a child acts on it.
//! batch reports a table of its items instead (`report_instead`).

use std::process::Child;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::time::{Duration, Instant};

static SIGNAL: AtomicI32 = AtomicI32::new(0);
static REPORTS: AtomicBool = AtomicBool::new(false);

pub const SIGINT: i32 = 2;
pub const SIGTERM: i32 = 15;
/// How long a sibling tool gets to stop its own ffmpeg and clean up (runner.STOP_GRACE).
const STOP_GRACE: f64 = 15.0;

unsafe extern "C" {
    fn signal(signum: i32, handler: usize) -> usize;
    fn kill(pid: i32, signum: i32) -> i32;
}

extern "C" fn on_signal(signum: i32) {
    // the first one counts: a second while the stop runs changes nothing
    let _ = SIGNAL.compare_exchange(0, signum, Ordering::SeqCst, Ordering::SeqCst);
}

pub fn install() {
    let handler = on_signal as extern "C" fn(i32) as usize;
    unsafe {
        signal(SIGINT, handler);
        signal(SIGTERM, handler);
    }
}

/// The signal that arrived, 0 for none.
pub fn pending() -> i32 {
    SIGNAL.load(Ordering::SeqCst)
}

/// Forget a signal this tool acted on without ending (batch --watch, stopped between two passes).
pub fn clear() {
    SIGNAL.store(0, Ordering::SeqCst);
}

/// This tool reports what it finished itself: a stopped child is handed back as it ended.
pub fn report_instead() {
    REPORTS.store(true, Ordering::SeqCst);
}

pub fn reports() -> bool {
    REPORTS.load(Ordering::SeqCst)
}

pub fn alive(pid: i32) -> bool {
    // ESRCH (3): no such process; EPERM is someone else's running one
    unsafe { kill(pid, 0) == 0 || std::io::Error::last_os_error().raw_os_error() != Some(3) }
}

/// SIGTERM, then SIGKILL when it has not ended in time; true when it ended on the SIGTERM.
pub fn stop_child(child: &mut Child, sibling: bool) -> bool {
    let grace = if sibling { STOP_GRACE } else { 5.0 };
    unsafe { kill(child.id() as i32, SIGTERM) };
    let t0 = Instant::now();
    while t0.elapsed().as_secs_f64() < grace {
        if !matches!(child.try_wait(), Ok(None)) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}
