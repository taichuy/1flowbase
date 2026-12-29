//! Probe without changing the host; require selected controls before exec.
use runtime_core::runtime_backend::{OsIsolationCapabilities, OsIsolationMode};
use std::sync::OnceLock;

trait RuntimeProbe {
    fn probe_runtime() -> Self;
}

impl RuntimeProbe for OsIsolationCapabilities {
    fn probe_runtime() -> Self {
        #[cfg(unix)]
        {
            let mut limit = libc::rlimit {
                rlim_cur: 0,
                rlim_max: 0,
            };
            // SAFETY: each GET writes one valid rlimit, never changes the parent.
            let caps = unsafe {
                Self {
                    rlimit_as: libc::getrlimit(libc::RLIMIT_AS, &mut limit) == 0,
                    rlimit_nofile: libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) == 0,
                    rlimit_core: libc::getrlimit(libc::RLIMIT_CORE, &mut limit) == 0,
                    ..Self::default()
                }
            };
            #[cfg(target_os = "linux")]
            let caps = probe_linux(caps);
            caps
        }
        #[cfg(not(unix))]
        Self::default()
    }
}

#[cfg(target_os = "linux")]
fn probe_linux(mut caps: OsIsolationCapabilities) -> OsIsolationCapabilities {
    const VERSION: libc::c_uint = 1; // LANDLOCK_CREATE_RULESET_VERSION, not an ABI guess.
    let zero = 0 as libc::c_ulong;
    let mut signal: libc::c_int = 0;
    // SAFETY: GET_PDEATHSIG has a writable int; the Landlock version query
    // requires a null attribute and size zero and does not allocate a ruleset.
    unsafe {
        caps.pdeathsig = libc::prctl(
            libc::PR_GET_PDEATHSIG,
            std::ptr::addr_of_mut!(signal),
            zero,
            zero,
            zero,
        ) == 0;
        caps.no_new_privs = matches!(
            libc::prctl(libc::PR_GET_NO_NEW_PRIVS, zero, zero, zero, zero),
            0 | 1
        );
        caps.seccomp_filter = libc::prctl(libc::PR_GET_SECCOMP, zero, zero, zero, zero)
            == libc::SECCOMP_MODE_FILTER as libc::c_int;
        let abi = libc::syscall(
            libc::SYS_landlock_create_ruleset,
            std::ptr::null::<libc::c_void>(),
            0usize,
            VERSION,
        );
        caps.landlock_abi = u32::try_from(abi).ok().filter(|abi| *abi > 0);
    }
    caps
}

pub(crate) fn runtime() -> OsIsolationCapabilities {
    static PROBE: OnceLock<OsIsolationCapabilities> = OnceLock::new();
    *PROBE.get_or_init(OsIsolationCapabilities::probe_runtime)
}

pub(crate) fn mode(caps: OsIsolationCapabilities) -> OsIsolationMode {
    // Only the two unconditional launch requirements below count. In particular,
    // PDEATHSIG tracks the spawning *thread* and is unsafe for pooled executors.
    if caps.no_new_privs && caps.rlimit_core {
        OsIsolationMode::ProcessHardened
    } else {
        OsIsolationMode::PortableEnvOnly
    }
}

/// Runs after fork: no allocation, locks, logging or lazy initialization.
#[cfg(unix)]
pub(super) fn apply(_policy: OsIsolationMode, memory: Option<libc::rlim_t>) -> std::io::Result<()> {
    // SAFETY: only operate on this child with initialized limits. An observed
    // GET is not proof SET will work; never silently downgrade on a failed SET.
    unsafe {
        #[cfg(target_os = "linux")]
        if _policy == OsIsolationMode::ProcessHardened {
            let zero = 0 as libc::c_ulong;
            if libc::prctl(
                libc::PR_SET_NO_NEW_PRIVS,
                1 as libc::c_ulong,
                zero,
                zero,
                zero,
            ) != 0
            {
                return Err(std::io::Error::last_os_error());
            }

            let disabled = libc::rlimit {
                rlim_cur: 0,
                rlim_max: 0,
            };
            if libc::setrlimit(libc::RLIMIT_CORE, &disabled) != 0 {
                return Err(std::io::Error::last_os_error());
            }
        }
        if let Some(bytes) = memory {
            let limit = libc::rlimit {
                rlim_cur: bytes,
                rlim_max: bytes,
            };
            if libc::setrlimit(libc::RLIMIT_AS, &limit) != 0 {
                return Err(std::io::Error::last_os_error());
            }
        }
    }
    Ok(())
}
