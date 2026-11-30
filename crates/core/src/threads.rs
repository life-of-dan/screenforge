//! Which CPU cores do what.
//!
//! Pictures belong to the GPU; what is left for the CPU is capture, pipes to FFmpeg, audio and
//! analysis. Intel's hybrid CPUs run those on two kinds of core, and left alone the kernel can
//! move a capture thread onto a slow one mid-recording. The work that must keep pace is kept on
//! fast cores and bulk work goes wide over all of them.

use std::path::Path;

use rayon::ThreadPool;

/// The CPUs the process may use, split by speed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Topology {
    /// Fast cores, one CPU per core: hyper-threads share a core's execution units.
    pub fast: Vec<usize>,
    /// Efficiency cores. Empty on CPUs with one kind of core.
    pub efficient: Vec<usize>,
    /// Every CPU, hyper-threads too.
    pub all: Vec<usize>,
}

/// What a thread is for, which decides where it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Takes frames as they come, on time: capture and the pointer.
    Realtime,
    /// Feeds or drains FFmpeg and the GPU.
    Pipeline,
    /// Work no one waits for, such as backups and thumbnails.
    Background,
}

impl Topology {
    pub fn detect() -> Self {
        Self::read(Path::new("/sys/devices"), allowed_cpus())
    }

    fn read(sys: &Path, allowed: Vec<usize>) -> Self {
        let list = |path: &str| {
            std::fs::read_to_string(sys.join(path))
                .map(|text| parse_cpu_list(&text))
                .unwrap_or_default()
                .into_iter()
                .filter(|cpu| allowed.contains(cpu))
                .collect::<Vec<_>>()
        };
        let efficient = list("cpu_atom/cpus");
        let fast: Vec<_> = allowed
            .iter()
            .copied()
            .filter(|cpu| !efficient.contains(cpu))
            .collect();
        // One CPU of each core: the first of its hyper-thread siblings.
        let mut cores = Vec::new();
        for cpu in &fast {
            let siblings = list(&format!(
                "system/cpu/cpu{cpu}/topology/thread_siblings_list"
            ));
            if siblings.first().is_none_or(|first| first == cpu) {
                cores.push(*cpu);
            }
        }
        Self {
            fast: cores,
            efficient,
            all: allowed,
        }
    }

    /// The CPUs a role may run on.
    pub fn cpus_for(&self, role: Role) -> &[usize] {
        match role {
            Role::Realtime if !self.fast.is_empty() => &self.fast,
            Role::Background if !self.efficient.is_empty() => &self.efficient,
            _ => &self.all,
        }
    }

    /// How many threads the bulk pool gets: every CPU but one core, which keeps the UI and
    /// capture responsive.
    pub fn bulk_threads(&self) -> usize {
        self.all.len().saturating_sub(2).max(1)
    }
}

/// "0-3,8" as [0, 1, 2, 3, 8].
fn parse_cpu_list(text: &str) -> Vec<usize> {
    text.trim()
        .split(',')
        .filter_map(|part| {
            let (first, last) = part.split_once('-').unwrap_or((part, part));
            Some(first.trim().parse::<usize>().ok()?..=last.trim().parse::<usize>().ok()?)
        })
        .flatten()
        .collect()
}

/// The CPUs the process is allowed on (`taskset`, cgroups).
fn allowed_cpus() -> Vec<usize> {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let allowed = status
        .lines()
        .find_map(|line| line.strip_prefix("Cpus_allowed_list:"))
        .map(parse_cpu_list)
        .unwrap_or_default();
    if allowed.is_empty() {
        let count = std::thread::available_parallelism().map_or(1, |count| count.get());
        return (0..count).collect();
    }
    allowed
}

/// Settles the calling thread on the cores for its role.
///
/// Best effort: a sandbox that forbids it costs speed, not correctness.
pub fn settle(topology: &Topology, role: Role) {
    #[cfg(target_os = "linux")]
    {
        // SAFETY: `set` is a plain bit set owned by this frame; CPU_SET writes inside it for
        // indexes under CPU_SETSIZE, which the filter guarantees. Thread id 0 is the caller.
        unsafe {
            let mut set: libc::cpu_set_t = std::mem::zeroed();
            for cpu in topology.cpus_for(role) {
                if *cpu < libc::CPU_SETSIZE as usize {
                    libc::CPU_SET(*cpu, &mut set);
                }
            }
            libc::sched_setaffinity(0, size_of::<libc::cpu_set_t>(), &set);
            let nice = match role {
                Role::Realtime => -5,
                Role::Pipeline => 0,
                Role::Background => 10,
            };
            let thread = libc::syscall(libc::SYS_gettid) as libc::id_t;
            libc::setpriority(libc::PRIO_PROCESS, thread, nice);
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (topology, role);
}

/// Starts a named thread on the cores for its role.
pub fn spawn<T: Send + 'static>(
    name: &str,
    role: Role,
    work: impl FnOnce() -> T + Send + 'static,
) -> std::io::Result<std::thread::JoinHandle<T>> {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            settle(&Topology::detect(), role);
            work()
        })
}

/// The pool for work that splits into pieces, such as analyzing audio or converting frames
/// without a GPU.
pub fn bulk_pool() -> Result<ThreadPool, rayon::ThreadPoolBuildError> {
    let topology = Topology::detect();
    rayon::ThreadPoolBuilder::new()
        .num_threads(topology.bulk_threads())
        .thread_name(|index| format!("sf-bulk-{index}"))
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn reads_cpu_lists() {
        assert_eq!(parse_cpu_list("0-3,8\n"), [0, 1, 2, 3, 8]);
        assert_eq!(parse_cpu_list(""), Vec::<usize>::new());
    }

    #[test]
    fn a_hybrid_cpu_is_split_by_speed() {
        let sys = tempfile::tempdir().unwrap();
        fs::create_dir_all(sys.path().join("cpu_atom")).unwrap();
        fs::write(sys.path().join("cpu_atom/cpus"), "4-5\n").unwrap();
        for cpu in 0..4 {
            let dir = sys.path().join(format!("system/cpu/cpu{cpu}/topology"));
            fs::create_dir_all(&dir).unwrap();
            let pair = cpu / 2 * 2;
            fs::write(
                dir.join("thread_siblings_list"),
                format!("{pair}-{}", pair + 1),
            )
            .unwrap();
        }
        let topology = Topology::read(sys.path(), (0..6).collect());
        assert_eq!(topology.fast, [0, 2]);
        assert_eq!(topology.efficient, [4, 5]);
        assert_eq!(topology.cpus_for(Role::Realtime), [0, 2]);
        assert_eq!(topology.cpus_for(Role::Background), [4, 5]);
        assert_eq!(topology.cpus_for(Role::Pipeline).len(), 6);
        assert_eq!(topology.bulk_threads(), 4);
    }

    #[test]
    fn a_plain_cpu_uses_every_core_for_everything() {
        let sys = tempfile::tempdir().unwrap();
        let topology = Topology::read(sys.path(), vec![0, 1]);
        assert_eq!(topology.cpus_for(Role::Realtime), [0, 1]);
        assert_eq!(topology.cpus_for(Role::Background), [0, 1]);
        assert_eq!(topology.bulk_threads(), 1);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_thread_stays_on_its_cores() {
        let topology = Topology::detect();
        let expected = topology.cpus_for(Role::Realtime).to_vec();
        let allowed = spawn("test", Role::Realtime, || {
            let status = fs::read_to_string("/proc/thread-self/status").unwrap();
            status
                .lines()
                .find_map(|line| line.strip_prefix("Cpus_allowed_list:").map(parse_cpu_list))
                .unwrap()
        })
        .unwrap()
        .join()
        .unwrap();
        assert_eq!(allowed, expected);
    }
}
