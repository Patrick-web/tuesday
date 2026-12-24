//! CPU time and memory, for benchmarks and the status bar. Kept apart because it needs one `unsafe`
//! libc call, and every other crate forbids `unsafe`.

/// CPU time used by the calling thread so far, in milliseconds (0 off Unix).
#[cfg(not(unix))]
pub fn thread_cpu_ms() -> f64 {
    0.0
}

/// CPU time used by the calling thread so far, in milliseconds.
#[cfg(unix)]
pub fn thread_cpu_ms() -> f64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: clock_gettime only writes into the timespec we pass it.
    let ok = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) } == 0;
    if !ok {
        return 0.0;
    }
    ts.tv_sec as f64 * 1000.0 + ts.tv_nsec as f64 / 1e6
}

/// The whole app's CPU time and resident memory at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage {
    /// CPU time used by every thread so far (user plus system), in milliseconds.
    pub cpu_ms: f64,
    /// Memory in RAM right now, in bytes.
    pub resident_bytes: u64,
}

/// Off Unix the status bar shows no CPU or memory figures (zeros).
#[cfg(not(unix))]
pub fn process_usage() -> Usage {
    Usage::default()
}

/// The app's CPU time and resident memory: two cheap system calls, no new process.
#[cfg(unix)]
pub fn process_usage() -> Usage {
    // SAFETY: an all-zero rusage is valid, and getrusage only writes into it.
    let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
    let cpu_ms = if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut ru) } == 0 {
        let ms = |t: libc::timeval| t.tv_sec as f64 * 1000.0 + t.tv_usec as f64 / 1000.0;
        ms(ru.ru_utime) + ms(ru.ru_stime)
    } else {
        0.0
    };
    Usage {
        cpu_ms,
        resident_bytes: resident_bytes(),
    }
}

#[cfg(target_os = "macos")]
fn resident_bytes() -> u64 {
    // SAFETY: an all-zero proc_taskinfo is valid; proc_pidinfo writes at most `size`
    // bytes into it and returns how many it wrote.
    let mut info: libc::proc_taskinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_taskinfo>() as libc::c_int;
    let wrote = unsafe {
        libc::proc_pidinfo(
            std::process::id() as libc::c_int,
            libc::PROC_PIDTASKINFO,
            0,
            (&mut info as *mut libc::proc_taskinfo).cast(),
            size,
        )
    };
    if wrote == size {
        info.pti_resident_size
    } else {
        0
    }
}

#[cfg(target_os = "linux")]
fn resident_bytes() -> u64 {
    // Resident pages are the second number in /proc/self/statm.
    let pages = std::fs::read_to_string("/proc/self/statm")
        .ok()
        .and_then(|s| s.split_whitespace().nth(1)?.parse::<u64>().ok())
        .unwrap_or(0);
    // SAFETY: sysconf only reads a system value.
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(0) as u64;
    pages * page
}

#[cfg(all(unix, not(any(target_os = "macos", target_os = "linux"))))]
fn resident_bytes() -> u64 {
    0
}

/// CPU use in percent of one core between two samples taken `wall_ms` apart.
pub fn cpu_percent(before: Usage, after: Usage, wall_ms: f64) -> f64 {
    if wall_ms <= 0.0 {
        return 0.0;
    }
    ((after.cpu_ms - before.cpu_ms) / wall_ms * 100.0).max(0.0)
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    #[test]
    fn grows_with_work() {
        let a = super::thread_cpu_ms();
        let mut x = 0u64;
        for i in 0..20_000_000u64 {
            x = x.wrapping_add(i * i);
        }
        std::hint::black_box(x);
        assert!(super::thread_cpu_ms() > a);
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn process_usage_reads_memory_and_cpu() {
        let a = super::process_usage();
        let mut x = 0u64;
        for i in 0..20_000_000u64 {
            x = x.wrapping_add(i * i);
        }
        std::hint::black_box(x);
        let b = super::process_usage();
        assert!(b.resident_bytes > 1_000_000, "{b:?}");
        assert!(b.cpu_ms > a.cpu_ms);
    }

    #[test]
    fn percent_from_two_samples() {
        let at = |cpu_ms| super::Usage {
            cpu_ms,
            resident_bytes: 0,
        };
        assert_eq!(super::cpu_percent(at(100.0), at(150.0), 1000.0), 5.0);
        assert_eq!(super::cpu_percent(at(100.0), at(100.0), 0.0), 0.0);
    }
}
