//! Windows Job Object RAII wrapper ensuring `run_command` kills entire child process trees.

#[cfg(windows)]
mod win_impl {
    use std::mem::size_of;
    use std::ptr::null_mut;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE,
    };

    /// RAII handle to a Windows Job Object configured with `KILL_ON_JOB_CLOSE`.
    /// Dropping this guard instructs the Windows kernel to terminate every process in the tree.
    pub struct JobObjectGuard {
        handle: HANDLE,
    }

    // SAFETY: Windows Job Object handles are kernel objects safe to close from any thread.
    unsafe impl Send for JobObjectGuard {}
    // SAFETY: Guard holds exclusive ownership and exposes no interior mutability across threads.
    unsafe impl Sync for JobObjectGuard {}

    impl JobObjectGuard {
        /// Creates a new anonymous Job Object that kills all assigned processes on close.
        pub fn new() -> std::io::Result<Self> {
            // SAFETY: Null security attributes and null name create a valid anonymous job object.
            let handle = unsafe { CreateJobObjectW(null_mut(), std::ptr::null()) };
            if handle.is_null() || handle == INVALID_HANDLE_VALUE {
                return Err(std::io::Error::last_os_error());
            }

            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;

            // SAFETY: `info` is properly initialized and sized for `JobObjectExtendedLimitInformation`.
            let ok = unsafe {
                SetInformationJobObject(
                    handle,
                    JobObjectExtendedLimitInformation,
                    std::ptr::addr_of!(info).cast(),
                    u32::try_from(size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>())
                        .expect("JOBOBJECT_EXTENDED_LIMIT_INFORMATION fits in u32"),
                )
            };

            if ok == 0 {
                let err = std::io::Error::last_os_error();
                // SAFETY: `handle` is a valid open handle returned by `CreateJobObjectW`.
                unsafe { CloseHandle(handle) };
                return Err(err);
            }

            Ok(Self { handle })
        }

        /// Assigns a running child process (by PID) to this Job Object.
        pub fn assign_pid(&self, pid: u32) -> std::io::Result<()> {
            // SAFETY: Requesting only quota and terminate rights for our own spawned child PID.
            let proc_handle = unsafe { OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid) };
            if proc_handle.is_null() {
                return Err(std::io::Error::last_os_error());
            }

            // SAFETY: Both `self.handle` and `proc_handle` are valid kernel handles.
            let ok = unsafe { AssignProcessToJobObject(self.handle, proc_handle) };
            let err = if ok == 0 {
                Some(std::io::Error::last_os_error())
            } else {
                None
            };
            // SAFETY: `proc_handle` was opened above and is not used after closing.
            unsafe { CloseHandle(proc_handle) };

            if let Some(e) = err {
                return Err(e);
            }
            Ok(())
        }
    }

    impl Drop for JobObjectGuard {
        fn drop(&mut self) {
            if !self.handle.is_null() && self.handle != INVALID_HANDLE_VALUE {
                // SAFETY: `self.handle` is uniquely owned by this guard and closed exactly once.
                unsafe { CloseHandle(self.handle) };
            }
        }
    }
}

#[cfg(not(windows))]
mod win_impl {
    /// Non-Windows no-op placeholder so the crate remains portable.
    pub struct JobObjectGuard;

    impl JobObjectGuard {
        pub fn new() -> std::io::Result<Self> {
            Ok(Self)
        }

        pub fn assign_pid(&self, _pid: u32) -> std::io::Result<()> {
            Ok(())
        }
    }
}

pub use win_impl::JobObjectGuard;
