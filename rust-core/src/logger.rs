use std::backtrace::Backtrace;
use std::ffi::CString;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::raw::{c_char, c_int};
use std::panic;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const ANDROID_LOG_INFO: c_int = 4;
const ANDROID_LOG_WARN: c_int = 5;
const ANDROID_LOG_ERROR: c_int = 6;
const ANDROID_LOG_FATAL: c_int = 7;

#[link(name = "log")]
extern "C" {
    fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

static LOG_FILE_PATH: Mutex<Option<PathBuf>> = Mutex::new(None);
static LAST_FATAL_ERROR: Mutex<Option<String>> = Mutex::new(None);
static HOOK_INSTALLED: AtomicBool = AtomicBool::new(false);

fn logcat(prio: c_int, msg: &str) {
    if let (Ok(tag), Ok(text)) = (CString::new("fnf_logger"), CString::new(msg)) {
        unsafe {
            __android_log_write(prio, tag.as_ptr(), text.as_ptr());
        }
    }
}

fn epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn append_to_file(line: &str) {
    let path_opt = LOG_FILE_PATH.lock().ok().and_then(|g| g.clone());
    let path = match path_opt {
        Some(p) => p,
        None => return,
    };

    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }

    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "[{}] {}", epoch_secs(), line);
    }
}

/// Inisialisasi file `crash_log.txt` dan pasang panic hook global Rust.
pub fn init(log_file_path: PathBuf) {
    if let Some(parent) = log_file_path.parent() {
        let _ = fs::create_dir_all(parent);
    }

    if let Ok(mut guard) = LOG_FILE_PATH.lock() {
        *guard = Some(log_file_path.clone());
    }

    append_to_file(&format!(
        "[INFO] === Logger started ({}) ===",
        log_file_path.display()
    ));
    logcat(ANDROID_LOG_INFO, &format!("Logger file: {}", log_file_path.display()));

    if HOOK_INSTALLED
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
    {
        panic::set_hook(Box::new(|info| {
            let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
                (*s).to_string()
            } else if let Some(s) = info.payload().downcast_ref::<String>() {
                s.clone()
            } else {
                "Unknown Rust panic".to_string()
            };

            let location = info
                .location()
                .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
                .unwrap_or_else(|| "unknown location".to_string());

            let bt = Backtrace::force_capture();
            let summary = format!("RUST PANIC di {}: {}", location, payload);
            let full_entry = format!("[FATAL] {}
Backtrace:
{}", summary, bt);

            logcat(ANDROID_LOG_FATAL, &full_entry);
            append_to_file(&full_entry);

            if let Ok(mut guard) = LAST_FATAL_ERROR.lock() {
                *guard = Some(summary);
            }
        }));
    }
}

#[allow(dead_code)]
pub fn log_info(msg: &str) {
    logcat(ANDROID_LOG_INFO, msg);
    append_to_file(&format!("[INFO] {}", msg));
}

pub fn log_warn(msg: &str) {
    logcat(ANDROID_LOG_WARN, msg);
    append_to_file(&format!("[WARN] {}", msg));
}

pub fn log_error(msg: &str) {
    logcat(ANDROID_LOG_ERROR, msg);
    append_to_file(&format!("[ERROR] {}", msg));
}

#[allow(dead_code)]
pub fn log_fatal(msg: &str) {
    let bt = Backtrace::force_capture();
    let full = format!("[FATAL] {}
Backtrace:
{}", msg, bt);
    logcat(ANDROID_LOG_FATAL, &full);
    append_to_file(&full);
    if let Ok(mut guard) = LAST_FATAL_ERROR.lock() {
        *guard = Some(msg.to_string());
    }
}

/// Ambil & bersihkan error fatal terakhir agar ditampilkan Kotlin dalam AlertDialog.
pub fn take_fatal_error() -> Option<String> {
    LAST_FATAL_ERROR.lock().ok().and_then(|mut g| g.take())
}
