//! The tests of MGE XE's request of the game's Pixelshader setting through MWSE's native ABI
//! (`d3d8/cpp/mwse/mwsenative.cpp`, W780), against a stub table of MWSE. An accepted request
//! sends the packet of request 8. A refused request (an older MWSE without it, a call from the
//! wrong thread, a request after the game read its settings) gives false and one log line, and
//! the start goes on. Without the table no request goes out.

#[cfg(test)]
mod tests {
    use std::ffi::CString;
    use std::os::raw::{c_char, c_int};

    unsafe extern "C" {
        fn mge_native_test_pixel_shader(
            path: *const c_char,
            bind: c_int,
            status: c_int,
            enabled: c_int,
            seen: *mut u32,
        ) -> c_int;
    }

    /// MWSENativeApi.h: MWSE_NATIVE_REQUEST_PIXEL_SHADER, and the size of its packet.
    const REQUEST_PIXEL_SHADER: u32 = 8;
    const PACKET_SIZE: u32 = 8;

    /// MWSENativeApi.h: the statuses of the refusals.
    const OK: c_int = 0;
    const UNKNOWN_ID: c_int = 1;
    const TOO_LATE: c_int = 4;
    const WRONG_THREAD: c_int = 5;

    /// The log and the table are of the process: the tests take turns.
    static ONE_LOG: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// What one request did: its result, the packet that the stub saw, and the log text.
    struct Outcome {
        accepted: bool,
        id: u32,
        size: u32,
        enabled: u32,
        module_is_mge: bool,
        log: String,
    }

    fn request(bind: bool, status: c_int, enabled: bool) -> Outcome {
        let _turn = ONE_LOG.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let path = std::env::temp_dir().join(format!("mge-native-request-test-{}.log", std::process::id()));
        let path_text = CString::new(path.to_str().unwrap()).unwrap();
        let mut seen = [0u32; 4];
        // SAFETY: a NUL-terminated path that lives through the call, and room for 4 numbers.
        let result = unsafe {
            mge_native_test_pixel_shader(path_text.as_ptr(), bind as c_int, status, enabled as c_int, seen.as_mut_ptr())
        };
        assert_ne!(result, -1, "the log at {} or the stub table did not open", path.display());
        let log = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("log.1"));
        Outcome {
            accepted: result == 1,
            id: seen[0],
            size: seen[1],
            enabled: seen[2],
            module_is_mge: seen[3] == 1,
            log,
        }
    }

    fn refusal_line(status: c_int) -> String {
        format!(
            "!! MWSE native ABI: the request of the game's Pixelshader setting was refused (status {status}, see MWSE.log): the game keeps its registry value"
        )
    }

    #[test]
    fn an_accepted_request_sends_request_8_with_the_value() {
        for enabled in [true, false] {
            let outcome = request(true, OK, enabled);
            assert!(outcome.accepted);
            assert_eq!(
                (outcome.id, outcome.size, outcome.enabled),
                (REQUEST_PIXEL_SHADER, PACKET_SIZE, enabled as u32)
            );
            assert!(outcome.module_is_mge);
            assert!(!outcome.log.contains("!!"), "{}", outcome.log);
        }
    }

    /// The null test of verdict 1081's C2: a stub that refuses. Each refusal gives false and its
    /// one log line with the status.
    #[test]
    fn a_refused_request_gives_false_and_one_log_line() {
        for status in [UNKNOWN_ID, TOO_LATE, WRONG_THREAD] {
            let outcome = request(true, status, true);
            assert!(!outcome.accepted, "status {status}");
            assert_eq!(outcome.id, REQUEST_PIXEL_SHADER);
            assert_eq!(outcome.log.matches(&refusal_line(status)).count(), 1, "{}", outcome.log);
        }
    }

    #[test]
    fn without_the_table_no_request_goes_out() {
        let outcome = request(false, OK, true);
        assert!(!outcome.accepted);
        assert_eq!(outcome.id, 0, "the stub saw a request");
        assert!(!outcome.log.contains("!!"), "{}", outcome.log);
    }
}
