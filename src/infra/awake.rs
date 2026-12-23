//! Keeps the computer from going to sleep while something long is running. The screen may
//! still turn off. Everything goes back to normal when the value is dropped, or if the app
//! is closed.

use std::marker::PhantomData;

/// Windows ties the request to the thread that made it: this value stays on it.
pub struct Awake {
    #[cfg(unix)]
    helper: Option<std::process::Child>,
    _same_thread: PhantomData<*const ()>,
}

#[cfg(windows)]
fn request(flags: u32) {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetThreadExecutionState(flags: u32) -> u32;
    }
    // SAFETY: takes flags by value and only changes the power state of this thread.
    unsafe {
        SetThreadExecutionState(flags);
    }
}

#[cfg(windows)]
const CONTINUOUS: u32 = 0x8000_0000;
#[cfg(windows)]
const SYSTEM_REQUIRED: u32 = 1;

pub fn keep() -> Awake {
    #[cfg(windows)]
    request(CONTINUOUS | SYSTEM_REQUIRED);
    Awake {
        #[cfg(unix)]
        helper: helper(),
        _same_thread: PhantomData,
    }
}

/// A system tool that blocks sleep until it is stopped or this app ends.
#[cfg(unix)]
fn helper() -> Option<std::process::Child> {
    use std::process::Stdio;
    let pid = std::process::id().to_string();
    let mut command;
    if cfg!(target_os = "macos") {
        command = crate::infra::process::command("caffeinate");
        command.args(["-i", "-w", &pid]);
    } else {
        command = crate::infra::process::command("systemd-inhibit");
        command.args([
            "--what=idle:sleep",
            "--who=Nexora IA",
            "--why=Creando clips",
        ]);
        command.args(["tail", &format!("--pid={pid}"), "-f", "/dev/null"]);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()
}

impl Drop for Awake {
    fn drop(&mut self) {
        #[cfg(windows)]
        request(CONTINUOUS);
        #[cfg(unix)]
        if let Some(mut helper) = self.helper.take() {
            let _ = helper.kill();
            let _ = helper.wait();
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use std::ffi::c_void;

    #[link(name = "powrprof")]
    unsafe extern "system" {
        fn CallNtPowerInformation(
            level: i32,
            input: *const c_void,
            input_len: u32,
            output: *mut c_void,
            output_len: u32,
        ) -> i32;
    }

    /// What Windows says is being asked of it by every program.
    fn sleep_blocked() -> bool {
        const SYSTEM_EXECUTION_STATE: i32 = 16;
        let mut state = 0u32;
        // SAFETY: the output is a u32 and its size is passed.
        let status = unsafe {
            CallNtPowerInformation(
                SYSTEM_EXECUTION_STATE,
                std::ptr::null(),
                0,
                (&raw mut state).cast(),
                4,
            )
        };
        status == 0 && state & super::SYSTEM_REQUIRED != 0
    }

    #[test]
    fn windows_knows_it_must_not_sleep() {
        let before = sleep_blocked();
        let awake = super::keep();
        assert!(sleep_blocked());
        drop(awake);
        // Another program may be asking for the same.
        if !before {
            assert!(!sleep_blocked());
        }
    }
}
