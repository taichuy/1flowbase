use super::{invalid, LoadedManagedBinding};
use crate::worker_supervisor::{spawn_worker, Worker, WorkerSpawnSpec};
use extension_package_runtime::FrameworkResult;
use std::process::Stdio;

pub(super) fn spawn(
    binding: &LoadedManagedBinding,
    stderr: Stdio,
    family: &str,
) -> FrameworkResult<Worker> {
    spawn_worker(WorkerSpawnSpec {
        executable: &binding.runtime_executable,
        protocol: binding.protocol.as_str(),
        memory_bytes: binding.limits.memory_bytes,
        stderr,
        args: &[],
    })
    .map_err(|_| invalid(&format!("managed {family} worker could not start")))
}
