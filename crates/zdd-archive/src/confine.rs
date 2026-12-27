use std::path::{Path, PathBuf};

#[cfg(target_os = "linux")]
pub(crate) fn confine(readable: &[PathBuf], writable: &Path) -> Result<(), Box<dyn std::error::Error>> {
    use landlock::{
        ABI, Access, AccessFs, AccessNet, CompatLevel, Compatible, Ruleset, RulesetAttr, RulesetCreatedAttr, Scope,
        path_beneath_rules,
    };
    use rustix::process::{Resource, Rlimit, Signal, set_parent_process_death_signal, setrlimit};

    set_parent_process_death_signal(Some(Signal::KILL))?;
    let most = |limit| Rlimit { current: Some(limit), maximum: Some(limit) };
    setrlimit(Resource::Core, most(0))?;
    setrlimit(Resource::As, most(crate::unpack::MEMORY * 4))?;

    let abi = ABI::V6;
    let time_zone = ["/etc/localtime", "/usr/share/zoneinfo"].map(PathBuf::from);
    Ruleset::default()
        .set_compatibility(CompatLevel::BestEffort)
        .handle_access(AccessFs::from_all(abi))?
        .handle_access(AccessNet::from_all(abi))?
        .scope(Scope::from_all(abi))?
        .create()?
        .add_rules(path_beneath_rules(readable.iter().chain(&time_zone), AccessFs::ReadFile | AccessFs::ReadDir))?
        .add_rules(path_beneath_rules([writable], AccessFs::from_all(abi) & !AccessFs::Execute))?
        .restrict_self()?;
    forbid_calls()
}

#[cfg(target_os = "linux")]
fn forbid_calls() -> Result<(), Box<dyn std::error::Error>> {
    use rustix::io::Errno;
    use seccompiler::{BpfProgram, SeccompAction, SeccompFilter, apply_filter_all_threads};

    let mut calls: Vec<i64> = vec![
        libc::SYS_socket,
        libc::SYS_socketpair,
        libc::SYS_connect,
        libc::SYS_bind,
        libc::SYS_execve,
        libc::SYS_execveat,
        libc::SYS_ptrace,
        libc::SYS_process_vm_readv,
        libc::SYS_process_vm_writev,
        libc::SYS_kill,
        libc::SYS_tkill,
        libc::SYS_mount,
        libc::SYS_umount2,
        libc::SYS_unshare,
        libc::SYS_setns,
        libc::SYS_bpf,
        libc::SYS_perf_event_open,
        libc::SYS_keyctl,
        libc::SYS_add_key,
        libc::SYS_request_key,
        libc::SYS_userfaultfd,
        libc::SYS_io_uring_setup,
    ];
    calls.sort_unstable();
    let rules = calls.into_iter().map(|call| (call, Vec::new())).collect();
    let denied = SeccompAction::Errno(u32::try_from(Errno::PERM.raw_os_error())?);
    let program: BpfProgram =
        SeccompFilter::new(rules, SeccompAction::Allow, denied, std::env::consts::ARCH.try_into()?)?.try_into()?;
    apply_filter_all_threads(&program)?;
    Ok(())
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn confine(_readable: &[PathBuf], _writable: &Path) -> Result<(), Box<dyn std::error::Error>> {
    Ok(())
}

#[cfg(windows)]
pub(crate) struct Limited(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
unsafe impl Send for Limited {}

#[cfg(windows)]
impl Drop for Limited {
    fn drop(&mut self) {
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
    }
}

#[cfg(windows)]
pub(crate) fn limit(child: &tokio::process::Child) -> Option<Limited> {
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectExtendedLimitInformation, SetInformationJobObject,
    };

    let process = child.raw_handle()?;
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags =
        JOB_OBJECT_LIMIT_ACTIVE_PROCESS | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
    limits.BasicLimitInformation.ActiveProcessLimit = 1;
    limits.ProcessMemoryLimit = usize::try_from(crate::unpack::MEMORY * 2).unwrap_or(usize::MAX);
    let size = u32::try_from(size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>()).ok()?;
    let job = Limited(unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) });
    let set = unsafe {
        SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, std::ptr::from_ref(&limits).cast(), size)
    };
    let assigned = set != 0 && unsafe { AssignProcessToJobObject(job.0, process) } != 0;
    if !assigned {
        tracing::warn!("the unpacker runs without a memory limit");
    }
    Some(job)
}
