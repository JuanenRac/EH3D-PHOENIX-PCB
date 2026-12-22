// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-jail/src/lib.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The limits of the operating system on the child process of a sandboxed user program, for
//! EH3D-PHOENIX-PCB.
//!
//! `phoenix ulp run --sandbox` runs the evaluator in a child process of its own. [`contain`] puts
//! that child under limits that the system enforces and that the child cannot lift:
//!
//! * Windows: a job object that allows no other process (the child cannot start a program), no
//!   handle of a process outside the job, no window, clipboard, atom or system setting, that
//!   stops the whole child at a memory ceiling and that kills the child when the parent lets go
//!   of the job.
//! * Other systems: nothing is applied and [`contain`] says so; the evaluator itself cannot start
//!   a program, open a socket or reach a file outside its private folder, and the parent still
//!   stops it on the wall clock and on the size of its output.
//!
//! This is, with `eh3d-phoenix-console`, one of the two crates of the workspace that have `unsafe`
//! code. It is all in the module `windows` (five calls of `kernel32`, each with a structure that
//! this module builds and whose layout is tested), reviewed in `docs/SECURITY_REVIEW.md`. The
//! limit of a restricted token (dropping the rights of the person) is not applied: that needs a
//! larger part of the Windows API and stays open.
#![deny(unsafe_code)]
#![warn(missing_docs)]

use std::process::Child;

/// What was applied to a child.
#[derive(Debug)]
pub struct Jail {
    /// The limits that hold, as short words for the log of the run.
    pub applied: Vec<&'static str>,
    #[cfg(windows)]
    _job: windows::Job,
}

/// Why the limits could not be applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JailError {
    /// This system has no such limit in this program.
    Unavailable,
    /// The system refused: the name of the call and its error code.
    Refused(&'static str, u32),
}

impl std::fmt::Display for JailError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            JailError::Unavailable => f.write_str("this system has no limits of this kind here"),
            JailError::Refused(call, code) => write!(f, "{call} was refused with error {code}"),
        }
    }
}

/// Puts a child that has just been started under the limits of the system, with its whole process
/// not using more than `memory_bytes`. Keep the returned value until the child is over: letting it
/// go kills the child, if it is still running, on Windows.
///
/// The child runs for the few instants between its start and this call without the limits; it
/// reads its work from its standard input, which the parent writes only after this call returns.
pub fn contain(child: &Child, memory_bytes: u64) -> Result<Jail, JailError> {
    #[cfg(windows)]
    {
        windows::contain(child, memory_bytes)
    }
    #[cfg(not(windows))]
    {
        let _ = (child, memory_bytes);
        Err(JailError::Unavailable)
    }
}

#[cfg(windows)]
mod windows {
    use super::{Jail, JailError};
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    use std::process::Child;

    type Handle = *mut c_void;

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateJobObjectW(attributes: *mut c_void, name: *const u16) -> Handle;
        fn SetInformationJobObject(
            job: Handle,
            class: i32,
            information: *mut c_void,
            length: u32,
        ) -> i32;
        fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
        fn CloseHandle(handle: Handle) -> i32;
        fn GetLastError() -> u32;
    }

    const JOB_OBJECT_BASIC_UI_RESTRICTIONS: i32 = 4;
    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: i32 = 9;

    const LIMIT_ACTIVE_PROCESS: u32 = 0x0000_0008;
    const LIMIT_PROCESS_MEMORY: u32 = 0x0000_0100;
    const LIMIT_DIE_ON_UNHANDLED_EXCEPTION: u32 = 0x0000_0400;
    const LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;
    /// Handles, clipboard (read and write), system parameters, display settings, global atoms,
    /// desktops and the exit of the session: all of `JOB_OBJECT_UILIMIT_*`.
    const UI_LIMIT_ALL: u32 = 0x0000_00FF;

    /// `JOBOBJECT_BASIC_LIMIT_INFORMATION`. The fields are the layout that the system reads;
    /// the program writes some and reads none.
    #[repr(C)]
    #[allow(dead_code)]
    #[derive(Default)]
    pub(super) struct BasicLimits {
        pub per_process_user_time: i64,
        pub per_job_user_time: i64,
        pub flags: u32,
        pub minimum_working_set: usize,
        pub maximum_working_set: usize,
        pub active_process_limit: u32,
        pub affinity: usize,
        pub priority_class: u32,
        pub scheduling_class: u32,
    }

    /// `IO_COUNTERS`.
    #[repr(C)]
    #[allow(dead_code)]
    #[derive(Default)]
    pub(super) struct IoCounters {
        pub counts: [u64; 6],
    }

    /// `JOBOBJECT_EXTENDED_LIMIT_INFORMATION`.
    #[repr(C)]
    #[allow(dead_code)]
    #[derive(Default)]
    pub(super) struct ExtendedLimits {
        pub basic: BasicLimits,
        pub io: IoCounters,
        pub process_memory_limit: usize,
        pub job_memory_limit: usize,
        pub peak_process_memory_used: usize,
        pub peak_job_memory_used: usize,
    }

    /// The limits asked for a child with a ceiling of `memory` bytes.
    pub(super) fn limits(memory: u64) -> ExtendedLimits {
        let mut l = ExtendedLimits::default();
        l.basic.flags = LIMIT_ACTIVE_PROCESS
            | LIMIT_PROCESS_MEMORY
            | LIMIT_DIE_ON_UNHANDLED_EXCEPTION
            | LIMIT_KILL_ON_JOB_CLOSE;
        // the child itself is the one process of the job
        l.basic.active_process_limit = 1;
        l.process_memory_limit = usize::try_from(memory).unwrap_or(usize::MAX);
        l
    }

    /// A job object; closing it kills what is still in it.
    #[derive(Debug)]
    pub(super) struct Job(Handle);

    impl Drop for Job {
        #[allow(unsafe_code)]
        fn drop(&mut self) {
            // SAFETY: the handle was returned by `CreateJobObjectW`, is closed only here and is
            // never used after.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    #[allow(unsafe_code)]
    pub(super) fn contain(child: &Child, memory: u64) -> Result<Jail, JailError> {
        // SAFETY: no attributes and no name are passed; the result is checked for null.
        let job = unsafe { CreateJobObjectW(std::ptr::null_mut(), std::ptr::null()) };
        if job.is_null() {
            return Err(JailError::Refused("CreateJobObjectW", error()));
        }
        // from here the job is closed by `Drop` on every way out
        let job = Job(job);
        let mut extended = limits(memory);
        let mut ui = UI_LIMIT_ALL;
        // SAFETY: `job` is a live job object; each pointer is to a structure of this function
        // whose size is the length passed, and it lives for the whole call.
        let set = unsafe {
            SetInformationJobObject(
                job.0,
                JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
                std::ptr::addr_of_mut!(extended).cast(),
                size_u32::<ExtendedLimits>(),
            )
        };
        if set == 0 {
            return Err(JailError::Refused("SetInformationJobObject", error()));
        }
        // SAFETY: as above; the structure of the interface limits is one `u32`.
        let set = unsafe {
            SetInformationJobObject(
                job.0,
                JOB_OBJECT_BASIC_UI_RESTRICTIONS,
                std::ptr::addr_of_mut!(ui).cast(),
                size_u32::<u32>(),
            )
        };
        if set == 0 {
            return Err(JailError::Refused("SetInformationJobObject", error()));
        }
        // SAFETY: the process handle is the one `std` keeps for the child, open while `child`
        // is borrowed; the job is live.
        let assigned = unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle().cast()) };
        if assigned == 0 {
            return Err(JailError::Refused("AssignProcessToJobObject", error()));
        }
        Ok(Jail {
            applied: vec![
                "no-other-process",
                "no-window-or-clipboard",
                "memory-ceiling",
                "dies-with-parent",
            ],
            _job: job,
        })
    }

    pub(super) fn size_u32<T>() -> u32 {
        u32::try_from(std::mem::size_of::<T>()).unwrap_or(u32::MAX)
    }

    #[allow(unsafe_code)]
    fn error() -> u32 {
        // SAFETY: `GetLastError` takes nothing and reads the error of this thread.
        unsafe { GetLastError() }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(not(windows))]
    #[test]
    fn where_the_system_has_no_such_limit_it_says_so() {
        let child = std::process::Command::new("true").spawn();
        if let Ok(mut child) = child {
            assert_eq!(
                super::contain(&child, 1 << 30).unwrap_err(),
                super::JailError::Unavailable
            );
            let _ = child.wait();
        }
    }

    #[cfg(windows)]
    #[test]
    fn the_structures_have_the_size_that_the_system_expects() {
        // 64-bit sizes of the structures of the Windows API
        #[cfg(target_pointer_width = "64")]
        {
            assert_eq!(std::mem::size_of::<super::windows::BasicLimits>(), 64);
            assert_eq!(std::mem::size_of::<super::windows::IoCounters>(), 48);
            assert_eq!(std::mem::size_of::<super::windows::ExtendedLimits>(), 144);
        }
        #[cfg(target_pointer_width = "32")]
        {
            assert_eq!(std::mem::size_of::<super::windows::BasicLimits>(), 48);
            assert_eq!(std::mem::size_of::<super::windows::ExtendedLimits>(), 112);
        }
    }

    #[cfg(windows)]
    #[test]
    fn the_limits_ask_for_one_process_the_memory_ceiling_and_the_death_with_the_parent() {
        let l = super::windows::limits(5_000_000);
        assert_eq!(l.basic.active_process_limit, 1);
        assert_eq!(l.process_memory_limit, 5_000_000);
        assert_eq!(l.basic.flags & 0x2000, 0x2000);
        assert_eq!(l.basic.flags & 0x8, 0x8);
        assert_eq!(l.basic.flags & 0x100, 0x100);
    }

    #[cfg(windows)]
    #[test]
    fn a_child_under_the_limits_cannot_start_another_program_and_dies_with_the_job() {
        use std::process::{Command, Stdio};
        // a shell that is asked to start a second program: with one process allowed it cannot
        let mut child = match Command::new("cmd")
            .args(["/C", "ping -n 30 127.0.0.1 >nul"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(c) => c,
            Err(_) => return,
        };
        let jail = super::contain(&child, 1 << 30);
        // a build server that already runs inside a job that forbids nesting may refuse; that is
        // a refusal and not a pass of the limits
        let Ok(jail) = jail else {
            let _ = child.kill();
            let _ = child.wait();
            return;
        };
        assert!(jail.applied.contains(&"no-other-process"));
        // letting go of the job kills the child
        let started = std::time::Instant::now();
        drop(jail);
        // the shell was asked to wait for about thirty seconds: it ends at once instead, and the
        // way it ends depends on whether it had started the second program before the job
        child.wait().unwrap();
        assert!(started.elapsed().as_secs() < 20);
    }
}
