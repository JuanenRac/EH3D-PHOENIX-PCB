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
//! * Linux (x86-64, AArch64 and RISC-V, 64 bits) and macOS (64 bits): the child puts the limits on
//!   itself with [`enter`], before it reads anything to run, because the system gives no way to do
//!   it from the parent without a window in which the child runs free. It sets a ceiling on its
//!   address space, no core file, a largest file it may write, a largest number of open files and
//!   a ceiling of processor time; on Linux it also forbids itself, for good, to gain rights
//!   (`no_new_privs`) and installs a filter of system calls that refuses `execve`, `execveat`,
//!   `ptrace`, `socket`, `socketpair` and `io_uring_setup` (the child cannot start a program or
//!   open a socket, and cannot lift the filter). On macOS the system has no filter that a program can put on itself
//!   without a deprecated interface, so only the ceilings apply, and the ceiling on the address
//!   space is not enforced by the system: that is said in `docs/ULP.md`.
//! * Other systems: nothing can be applied, [`supported`] says so and the caller refuses to run
//!   unless the person turns the limits off; the run never goes on in silence without them.
//!
//! This is, with `eh3d-phoenix-console`, one of the two crates of the workspace that have `unsafe`
//! code. It is all in two modules, `windows` (five calls of `kernel32`, each with a structure that
//! this module builds and whose layout is tested) and `unix` (the calls `setrlimit` and `prctl`,
//! and the filter of system calls built as plain data), reviewed in `docs/SECURITY_REVIEW.md`.
//! The limit of a restricted token (dropping the rights of the person) is not applied on Windows:
//! that needs the child to be started with `CreateProcessAsUser`, which `std::process` does not
//! do, and stays open.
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

/// Whether this program can put limits of the system on a sandboxed child: on Windows by the
/// parent ([`contain`]), on Linux and macOS by the child itself ([`enter`]). Where it cannot, the
/// caller refuses to run the child with the limits asked for.
pub const fn supported() -> bool {
    cfg!(windows) || unix::SUPPORTED
}

/// The limits that the child puts on itself, at the start, on the systems that have no way to put
/// them from the parent (see the crate documentation). `memory_bytes` is the ceiling on the
/// address space. Returns the short words of what holds, for the log of the run. On Windows it
/// does nothing and returns an empty list: the parent holds the job. Where the system has no such
/// limit it is an error ([`JailError::Unavailable`]), never a silent success.
pub fn enter(memory_bytes: u64) -> Result<Vec<&'static str>, JailError> {
    #[cfg(windows)]
    {
        let _ = memory_bytes;
        Ok(Vec::new())
    }
    #[cfg(not(windows))]
    {
        unix::enter(&Limits::with_memory(memory_bytes))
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

/// The limits that a child of a sandboxed run puts on itself on Linux and macOS (see [`enter`]).
/// Every figure is a setting of `config/ulp.cfg`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The ceiling on the address space, in bytes.
    pub memory_bytes: u64,
    /// The largest file the child may write, in bytes.
    pub max_file_bytes: u64,
    /// The most files the child may have open.
    pub max_open_files: u64,
    /// The ceiling of processor time, in seconds.
    pub cpu_seconds: u64,
}

impl Limits {
    /// The limits for a ceiling of `memory_bytes`, with the other figures of `config/ulp.cfg`.
    pub fn with_memory(memory_bytes: u64) -> Limits {
        Limits {
            memory_bytes,
            max_file_bytes: 64 << 20,
            max_open_files: 64,
            cpu_seconds: 300,
        }
    }
}

/// The same as [`enter`], with every limit given.
pub fn enter_with(limits: &Limits) -> Result<Vec<&'static str>, JailError> {
    #[cfg(windows)]
    {
        let _ = limits;
        Ok(Vec::new())
    }
    #[cfg(not(windows))]
    {
        unix::enter(limits)
    }
}

/// The part for Linux and macOS: the limits that the process puts on itself.
mod unix {
    /// Whether this build can apply the limits (64-bit Linux on x86-64, AArch64 or RISC-V, and
    /// 64-bit macOS). The values of the constants below are those of these systems only.
    pub(super) const SUPPORTED: bool = cfg!(all(
        target_pointer_width = "64",
        any(
            all(
                target_os = "linux",
                any(
                    target_arch = "x86_64",
                    target_arch = "aarch64",
                    target_arch = "riscv64"
                )
            ),
            target_os = "macos"
        )
    ));

    /// The filter of system calls, as plain data; built on Linux and in the tests of any system.
    #[cfg(any(target_os = "linux", test))]
    pub(crate) mod data {
        /// One instruction of a filter of system calls (`struct sock_filter`).
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        #[repr(C)]
        #[allow(dead_code)]
        pub(crate) struct SockFilter {
            pub code: u16,
            pub jt: u8,
            pub jf: u8,
            pub k: u32,
        }

        pub(crate) const BPF_LD_W_ABS: u16 = 0x20;
        pub(crate) const BPF_JMP_JEQ_K: u16 = 0x15;
        pub(crate) const BPF_JMP_JGE_K: u16 = 0x35;
        pub(crate) const BPF_RET_K: u16 = 0x06;
        pub(crate) const RET_ALLOW: u32 = 0x7fff_0000;
        pub(crate) const RET_ERRNO_PERM: u32 = 0x0005_0000 | 1;
        pub(crate) const RET_KILL_PROCESS: u32 = 0x8000_0000;
        /// The offset of the number of the call and of the architecture in `struct seccomp_data`.
        pub(crate) const OFFSET_NR: u32 = 0;
        pub(crate) const OFFSET_ARCH: u32 = 4;
        /// Calls made with this bit are those of the 32-bit interface of an x86-64 kernel.
        pub(crate) const X32_BIT: u32 = 0x4000_0000;

        /// `execve`, `execveat`, `ptrace`, `socket`, `socketpair` and `io_uring_setup` on x86-64.
        #[allow(dead_code)]
        pub(crate) const DENIED_X86_64: &[u32] = &[59, 322, 101, 41, 53, 425];
        /// The same calls on the architectures of the generic table (ARM64 and RISC-V).
        #[allow(dead_code)]
        pub(crate) const DENIED_GENERIC: &[u32] = &[221, 281, 117, 198, 199, 425];

        /// The filter that lets every call through but those in `denied`, which fail with
        /// `EPERM`; a call made for another architecture than `arch` ends the process, and on
        /// x86-64 so does a call of the 32-bit interface (the numbers of `denied` would not match
        /// it).
        pub(crate) fn filter(arch: u32, x86_64: bool, denied: &[u32]) -> Vec<SockFilter> {
            let step = |code, jt, jf, k| SockFilter { code, jt, jf, k };
            let extra = usize::from(x86_64);
            let first = 4 + extra;
            let allow = first + denied.len();
            let errno = allow + 1;
            let kill = errno + 1;
            let jump = |from: usize, to: usize| u8::try_from(to - from - 1).unwrap_or(u8::MAX);
            let mut out = vec![
                step(BPF_LD_W_ABS, 0, 0, OFFSET_ARCH),
                step(BPF_JMP_JEQ_K, 1, 0, arch),
                step(BPF_RET_K, 0, 0, RET_KILL_PROCESS),
                step(BPF_LD_W_ABS, 0, 0, OFFSET_NR),
            ];
            if x86_64 {
                out.push(step(BPF_JMP_JGE_K, jump(4, kill), 0, X32_BIT));
            }
            for (i, number) in denied.iter().enumerate() {
                out.push(step(BPF_JMP_JEQ_K, jump(first + i, errno), 0, *number));
            }
            out.push(step(BPF_RET_K, 0, 0, RET_ALLOW));
            out.push(step(BPF_RET_K, 0, 0, RET_ERRNO_PERM));
            out.push(step(BPF_RET_K, 0, 0, RET_KILL_PROCESS));
            out
        }
    }

    #[cfg(all(
        not(windows),
        not(all(
            target_pointer_width = "64",
            any(
                all(
                    target_os = "linux",
                    any(
                        target_arch = "x86_64",
                        target_arch = "aarch64",
                        target_arch = "riscv64"
                    )
                ),
                target_os = "macos"
            )
        ))
    ))]
    pub(super) fn enter(_limits: &super::Limits) -> Result<Vec<&'static str>, super::JailError> {
        Err(super::JailError::Unavailable)
    }

    #[cfg(all(
        target_pointer_width = "64",
        any(
            all(
                target_os = "linux",
                any(
                    target_arch = "x86_64",
                    target_arch = "aarch64",
                    target_arch = "riscv64"
                )
            ),
            target_os = "macos"
        )
    ))]
    pub(super) use real::enter;

    #[cfg(all(
        target_pointer_width = "64",
        any(
            all(
                target_os = "linux",
                any(
                    target_arch = "x86_64",
                    target_arch = "aarch64",
                    target_arch = "riscv64"
                )
            ),
            target_os = "macos"
        )
    ))]
    mod real {
        use super::super::{JailError, Limits};
        use std::os::raw::{c_int, c_ulong};

        /// `struct rlimit` with `rlim_t` of 64 bits (`unsigned long` on LP64 Linux, `uint64_t` on
        /// macOS).
        #[repr(C)]
        struct Rlimit {
            current: c_ulong,
            maximum: c_ulong,
        }

        extern "C" {
            fn setrlimit(resource: c_int, limit: *const Rlimit) -> c_int;
            #[cfg(target_os = "linux")]
            fn prctl(option: c_int, ...) -> c_int;
        }

        #[cfg(target_os = "linux")]
        mod numbers {
            pub const CPU: i32 = 0;
            pub const FSIZE: i32 = 1;
            pub const CORE: i32 = 4;
            pub const NOFILE: i32 = 7;
            pub const AS: i32 = 9;
        }
        #[cfg(target_os = "macos")]
        mod numbers {
            pub const CPU: i32 = 0;
            pub const FSIZE: i32 = 1;
            pub const CORE: i32 = 4;
            pub const AS: i32 = 5;
            pub const NOFILE: i32 = 8;
        }

        /// Sets a limit, soft and hard together, so that the child cannot raise it. A limit above
        /// what the process has already is not an error of the program: the system refuses to
        /// raise a hard limit and the call says so.
        #[allow(unsafe_code)]
        fn set(resource: i32, value: u64, name: &'static str) -> Result<(), JailError> {
            let value = c_ulong::try_from(value).unwrap_or(c_ulong::MAX);
            let limit = Rlimit {
                current: value,
                maximum: value,
            };
            // SAFETY: `limit` is a live structure with the layout of `struct rlimit` on these
            // systems (two unsigned 64-bit integers) and is only read by the call.
            let done = unsafe { setrlimit(resource, &limit) };
            if done == 0 {
                Ok(())
            } else {
                let code = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
                Err(JailError::Refused(name, u32::try_from(code).unwrap_or(0)))
            }
        }

        #[cfg(target_os = "linux")]
        const PR_SET_NO_NEW_PRIVS: c_int = 38;
        #[cfg(target_os = "linux")]
        const PR_SET_SECCOMP: c_int = 22;
        #[cfg(target_os = "linux")]
        const SECCOMP_MODE_FILTER: c_ulong = 2;
        #[cfg(target_os = "linux")]
        const ONE: c_ulong = 1;
        #[cfg(target_os = "linux")]
        const ZERO: c_ulong = 0;

        /// `struct sock_fprog`.
        #[cfg(target_os = "linux")]
        #[repr(C)]
        #[allow(dead_code)]
        struct SockFprog {
            len: u16,
            filter: *const super::data::SockFilter,
        }

        /// The calls that the child may not make: starting a program, tracing, sockets.
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        const ARCH: (u32, bool, &[u32]) = (0xC000_003E, true, super::data::DENIED_X86_64);
        #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
        const ARCH: (u32, bool, &[u32]) = (0xC000_00B7, false, super::data::DENIED_GENERIC);
        #[cfg(all(target_os = "linux", target_arch = "riscv64"))]
        const ARCH: (u32, bool, &[u32]) = (0xC000_00F3, false, super::data::DENIED_GENERIC);

        #[cfg(target_os = "linux")]
        #[allow(unsafe_code)]
        fn seccomp() -> Result<(), JailError> {
            let program = super::data::filter(ARCH.0, ARCH.1, ARCH.2);
            let fprog = SockFprog {
                len: u16::try_from(program.len()).unwrap_or(u16::MAX),
                filter: program.as_ptr(),
            };
            let err = |name| {
                let code = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
                JailError::Refused(name, u32::try_from(code).unwrap_or(0))
            };
            // SAFETY: `prctl` with these options takes integers; the arguments that the option
            // does not use are zero.
            let done = unsafe { prctl(PR_SET_NO_NEW_PRIVS, ONE, ZERO, ZERO, ZERO) };
            if done != 0 {
                return Err(err("prctl(no_new_privs)"));
            }
            // SAFETY: `fprog` points to `program`, which lives for the whole call, and its length
            // is that of `program`; the system copies the filter before the call returns.
            let done = unsafe {
                prctl(
                    PR_SET_SECCOMP,
                    SECCOMP_MODE_FILTER,
                    std::ptr::addr_of!(fprog) as c_ulong,
                    ZERO,
                    ZERO,
                )
            };
            if done != 0 {
                return Err(err("prctl(seccomp)"));
            }
            Ok(())
        }

        pub(in super::super) fn enter(limits: &Limits) -> Result<Vec<&'static str>, JailError> {
            let mut applied = Vec::new();
            set(numbers::CORE, 0, "setrlimit(core)")?;
            applied.push("no-core-file");
            set(numbers::AS, limits.memory_bytes, "setrlimit(address space)")?;
            applied.push("memory-ceiling");
            set(
                numbers::FSIZE,
                limits.max_file_bytes,
                "setrlimit(file size)",
            )?;
            applied.push("file-size-ceiling");
            set(
                numbers::NOFILE,
                limits.max_open_files,
                "setrlimit(open files)",
            )?;
            applied.push("open-files-ceiling");
            set(
                numbers::CPU,
                limits.cpu_seconds,
                "setrlimit(processor time)",
            )?;
            applied.push("processor-time-ceiling");
            #[cfg(target_os = "linux")]
            {
                seccomp()?;
                applied.push("no-new-privileges");
                applied.push("no-program-no-socket");
            }
            Ok(applied)
        }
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

    mod filter_tests {
        use crate::unix::data::*;

        const ARCH: u32 = 0xC000_003E;

        /// Follows the jumps of a filter for a call number and says its answer.
        fn run(f: &[SockFilter], arch: u32, nr: u32) -> u32 {
            let mut acc = 0;
            let mut pc = 0usize;
            loop {
                let s = f[pc];
                match s.code {
                    BPF_LD_W_ABS => acc = if s.k == OFFSET_ARCH { arch } else { nr },
                    BPF_JMP_JEQ_K => {
                        pc += 1 + usize::from(if acc == s.k { s.jt } else { s.jf });
                        continue;
                    }
                    BPF_JMP_JGE_K => {
                        pc += 1 + usize::from(if acc >= s.k { s.jt } else { s.jf });
                        continue;
                    }
                    _ => return s.k,
                }
                pc += 1;
            }
        }

        #[test]
        fn the_filter_checks_the_architecture_first_and_ends_with_the_three_answers() {
            let f = filter(ARCH, false, &[10, 20]);
            assert_eq!(f[0].k, OFFSET_ARCH);
            assert_eq!(f[1].k, ARCH);
            assert_eq!(f[2].k, RET_KILL_PROCESS);
            assert_eq!(f[3].k, OFFSET_NR);
            let n = f.len();
            assert_eq!(n, 4 + 2 + 3);
            assert_eq!(f[n - 3].k, RET_ALLOW);
            assert_eq!(f[n - 2].k, RET_ERRNO_PERM);
            assert_eq!(f[n - 1].k, RET_KILL_PROCESS);
        }

        #[test]
        fn a_denied_call_fails_every_other_call_passes_and_a_foreign_one_ends_the_process() {
            for x86_64 in [false, true] {
                let f = filter(ARCH, x86_64, &[59, 322, 41]);
                for denied in [59, 322, 41] {
                    assert_eq!(run(&f, ARCH, denied), RET_ERRNO_PERM, "{denied}");
                }
                for allowed in [0, 1, 2, 60, 202, 435] {
                    assert_eq!(run(&f, ARCH, allowed), RET_ALLOW, "{allowed}");
                }
                assert_eq!(run(&f, 0x4000_0003, 59), RET_KILL_PROCESS);
                // the 32-bit interface of an x86-64 kernel ends the process on x86-64 only
                let wanted = if x86_64 { RET_KILL_PROCESS } else { RET_ALLOW };
                assert_eq!(run(&f, ARCH, X32_BIT | 202), wanted);
            }
        }

        #[test]
        fn the_jumps_of_a_long_list_stay_inside_the_filter() {
            let list: Vec<u32> = (100..140).collect();
            let f = filter(ARCH, true, &list);
            for (i, s) in f.iter().enumerate() {
                if s.code == BPF_JMP_JEQ_K || s.code == BPF_JMP_JGE_K {
                    assert!(i + 1 + usize::from(s.jt) < f.len(), "{i}");
                    assert!(i + 1 + usize::from(s.jf) < f.len(), "{i}");
                }
            }
            assert_eq!(run(&f, ARCH, 139), RET_ERRNO_PERM);
            assert_eq!(run(&f, ARCH, 140), RET_ALLOW);
        }

        #[test]
        fn the_lists_of_the_child_deny_the_setting_up_of_io_uring() {
            for list in [DENIED_X86_64, DENIED_GENERIC] {
                assert_eq!(run(&filter(ARCH, false, list), ARCH, 425), RET_ERRNO_PERM);
            }
        }
    }

    #[test]
    fn the_support_is_known_without_trying() {
        assert_eq!(
            super::supported(),
            cfg!(any(
                windows,
                all(
                    target_pointer_width = "64",
                    target_os = "linux",
                    any(
                        target_arch = "x86_64",
                        target_arch = "aarch64",
                        target_arch = "riscv64"
                    )
                ),
                all(target_pointer_width = "64", target_os = "macos")
            ))
        );
        assert_eq!(super::Limits::with_memory(7).memory_bytes, 7);
    }

    /// The child of this test: it puts the limits on itself and tries what they forbid.
    #[cfg(all(
        target_os = "linux",
        target_pointer_width = "64",
        any(
            target_arch = "x86_64",
            target_arch = "aarch64",
            target_arch = "riscv64"
        )
    ))]
    #[test]
    fn a_child_that_enters_cannot_start_a_program_or_open_a_socket() {
        use std::process::Command;
        const NAME: &str = "tests::a_child_that_enters_cannot_start_a_program_or_open_a_socket";
        if std::env::var_os("EH3D_JAIL_TEST_CHILD").is_some() {
            let applied = super::enter(1 << 30).expect("the limits are applied");
            let program = Command::new("/bin/true").spawn();
            let socket = std::net::TcpStream::connect(("127.0.0.1", 9));
            // what the child still may do: allocate, make threads and write to its output
            let thread = std::thread::spawn(|| vec![0u8; 1 << 20].len()).join();
            println!(
                "RESULT applied={} program_refused={} socket_refused={} thread_ok={}",
                applied.contains(&"no-program-no-socket"),
                program.is_err(),
                socket.is_err(),
                matches!(thread, Ok(n) if n == 1 << 20)
            );
            return;
        }
        let out = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", NAME, "--nocapture", "--test-threads=1"])
            .env("EH3D_JAIL_TEST_CHILD", "1")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            text.contains(
                "RESULT applied=true program_refused=true socket_refused=true thread_ok=true"
            ),
            "{text} {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
