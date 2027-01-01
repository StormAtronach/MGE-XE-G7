//! `numidium.exe --prepare-distant-land`: the startup check of the distant land, and its generation
//! when it is out of date, as a process of its own.
//!
//! The renderer starts it at each start of a game with the automatic rebuild, and waits for its end
//! on the loader thread. The full check and the generation take gigabytes, which the allocator of a
//! process keeps: in a process of its own they go back to the system before the game is played. A
//! check that runs out of memory also leaves the renderer alone.
//!
//! It works in the current folder, the root of the game, and writes its lines on standard output:
//! the log of the renderer, which starts it. Without the renderer it does the same work, so that the
//! first start of a game after an update finds all of it done.

use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::process::{Child, Command};
use std::ptr::null;
use std::time::Instant;

use windows_sys::Win32::Foundation::{FALSE, GetLastError};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};

use crate::config::Configuration;
use crate::error::HostError;
use crate::startup_generation;
use crate::win::OwnedHandle;

/// The option that selects this mode.
pub const OPTION: &str = "--prepare-distant-land";
/// The exit code when the distant land cannot be used; its reason is on the log.
const EXIT_NOT_USABLE: i32 = 3;

/// The work of the process, in the folder of the game. Returns the exit code: 0 for a distant land
/// that may load, else [`EXIT_NOT_USABLE`].
pub fn run() -> i32 {
    let root = match std::env::current_dir() {
        Ok(root) => root,
        Err(error) => {
            println!("distant land: no folder of the game: {error}");
            return EXIT_NOT_USABLE;
        }
    };
    let _ = crate::logging::init_stdout_logger();
    let mut configuration = Configuration::load_at(&root);
    let started = Instant::now();
    let status = startup_generation::ensure_distant_land_ready(&mut configuration, &root);
    println!(
        "distant land: startup generation {status:?} in {:.1} s",
        started.elapsed().as_secs_f32()
    );
    if startup_generation::usable_or_say(status.output_usable(&root.join("Data Files"))) {
        0
    } else {
        EXIT_NOT_USABLE
    }
}

/// Starts the process for the game in `root` and waits for its end. Returns whether the distant
/// land may load. A process that did not reach its end, for example without memory, gives no answer:
/// then the output that is there decides.
pub fn prepare(root: &Path) -> bool {
    let problem = match start(root) {
        Ok((mut child, _job)) => match child.wait() {
            Ok(status) => {
                if let Some(peak) = peak_memory(&child) {
                    println!("distant land: the check took {peak:.1} GB of memory at most, which is free again");
                }
                match status.code() {
                    Some(0) => return true,
                    Some(EXIT_NOT_USABLE) => return false,
                    _ => format!("it ended with {status}"),
                }
            }
            Err(error) => error.to_string(),
        },
        Err(problem) => problem,
    };
    println!("distant land: no startup generation, the process of it failed: {problem}");
    startup_generation::usable_or_say(startup_generation::check_output(&root.join("Data Files")))
}

/// The process, in a job that ends with this program: a generation does not go on without its game.
fn start(root: &Path) -> Result<(Child, OwnedHandle), String> {
    let program = std::env::current_exe().map_err(|error| error.to_string())?;
    let job = job_of_this_program().map_err(|error| error.to_string())?;
    let child = Command::new(program)
        .arg(OPTION)
        .current_dir(root)
        .spawn()
        .map_err(|error| error.to_string())?;
    if unsafe { AssignProcessToJobObject(job.raw(), child.as_raw_handle()) } == FALSE {
        // The work is the same without the job.
        println!("distant land: the check does not end with the game: {}", unsafe {
            GetLastError()
        });
    }
    Ok((child, job))
}

/// A job whose processes end when its handle closes, at the latest with this program.
fn job_of_this_program() -> Result<OwnedHandle, HostError> {
    let job = unsafe { CreateJobObjectW(null(), null()) };
    if job.is_null() {
        return Err(HostError::win32("CreateJobObjectW failed", unsafe { GetLastError() }));
    }
    let job = OwnedHandle(job);
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let set = unsafe {
        SetInformationJobObject(
            job.raw(),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        )
    };
    if set == FALSE {
        return Err(HostError::win32("SetInformationJobObject failed", unsafe { GetLastError() }));
    }
    Ok(job)
}

/// The most memory that an ended process had committed, in GB.
fn peak_memory(child: &Child) -> Option<f64> {
    let mut counters = PROCESS_MEMORY_COUNTERS::default();
    let read = unsafe { GetProcessMemoryInfo(child.as_raw_handle(), &mut counters, size_of_val(&counters) as u32) };
    (read != FALSE).then(|| counters.PeakPagefileUsage as f64 / f64::from(1 << 30))
}

#[cfg(test)]
mod tests {
    use super::*;

    // The program of a test does not know the option and ends with an error, as a check without
    // memory does: the output that is there decides, and an empty folder has none.
    #[test]
    fn a_process_that_fails_leaves_the_answer_to_the_output() {
        let root = std::env::temp_dir().join(format!("mgehost64_land_process_{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let (mut child, _job) = start(&root).unwrap();
        assert!(!matches!(child.wait().unwrap().code(), Some(0 | EXIT_NOT_USABLE)));
        assert!(peak_memory(&child).unwrap() > 0.0);
        assert!(!prepare(&root));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
