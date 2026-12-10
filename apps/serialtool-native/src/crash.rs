//! 崩溃记录：Rust panic 写文本日志，原生异常写 minidump。

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use chrono::Local;

#[cfg(windows)]
use std::os::windows::io::AsRawHandle;

#[cfg(windows)]
use windows_sys::Win32::Foundation::HANDLE;
#[cfg(windows)]
use windows_sys::Win32::System::Diagnostics::Debug::{
    MiniDumpNormal, MiniDumpWriteDump, SetUnhandledExceptionFilter, EXCEPTION_EXECUTE_HANDLER,
    EXCEPTION_POINTERS, MINIDUMP_EXCEPTION_INFORMATION,
};
#[cfg(windows)]
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId,
};

static CRASH_LOG: OnceLock<PathBuf> = OnceLock::new();

#[cfg(windows)]
struct DumpTarget {
    path: PathBuf,
}

#[cfg(windows)]
static DUMP_TARGET: OnceLock<DumpTarget> = OnceLock::new();

/// 安装崩溃记录；文件写到 `<base_dir>/crash/`。
pub fn install(base_dir: &Path) {
    let dir = base_dir.join("crash");
    let _ = fs::create_dir_all(&dir);
    let log_path = dir.join("crash.log");
    let _ = CRASH_LOG.set(log_path.clone());
    install_panic_hook(log_path);
    #[cfg(windows)]
    install_exception_filter(dir.join(format!(
        "crash-{}.dmp",
        Local::now().format("%Y%m%d-%H%M%S")
    )));
}

/// 记录启动失败等非 panic 错误。
pub fn record_error(message: &str) {
    let text = format!(
        "\n===== {} =====\n运行失败: {message}\n",
        Local::now().format("%Y-%m-%d %H:%M:%S%.3f")
    );
    if let Some(path) = CRASH_LOG.get() {
        append(path, &text);
    }
    eprintln!("{text}");
}

fn install_panic_hook(log_path: PathBuf) {
    std::panic::set_hook(Box::new(move |info| {
        let payload = info.payload();
        let message = payload
            .downcast_ref::<&str>()
            .map(|value| (*value).to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "非字符串 panic".to_string());
        let location = info
            .location()
            .map(|value| {
                format!(
                    "{}:{}:{}",
                    value.file(),
                    value.line(),
                    value.column()
                )
            })
            .unwrap_or_else(|| "未知位置".to_string());
        let thread = std::thread::current()
            .name()
            .map(str::to_string)
            .unwrap_or_else(|| format!("{:?}", std::thread::current().id()));
        let text = format!(
            "\n===== {} =====\n线程: {thread}\npanic: {message}\n位置: {location}\nbacktrace:\n{}\n",
            Local::now().format("%Y-%m-%d %H:%M:%S%.3f"),
            std::backtrace::Backtrace::force_capture(),
        );
        append(&log_path, &text);
        eprintln!("{text}");
    }));
}

fn append(path: &Path, text: &str) {
    let result = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut file| file.write_all(text.as_bytes()));
    if let Err(error) = result {
        eprintln!("写崩溃日志失败: {error}");
    }
}

#[cfg(windows)]
fn install_exception_filter(dump_path: PathBuf) {
    if DUMP_TARGET.set(DumpTarget { path: dump_path }).is_err() {
        return;
    }
    unsafe {
        SetUnhandledExceptionFilter(Some(handle_exception));
    }
}

#[cfg(windows)]
unsafe extern "system" fn handle_exception(info: *const EXCEPTION_POINTERS) -> i32 {
    if let Some(target) = DUMP_TARGET.get() {
        write_dump(&target.path, info);
    }
    EXCEPTION_EXECUTE_HANDLER
}

#[cfg(windows)]
unsafe fn write_dump(path: &Path, exception: *const EXCEPTION_POINTERS) -> bool {
    let Ok(file) = File::create(path) else {
        return false;
    };
    let exception_info = MINIDUMP_EXCEPTION_INFORMATION {
        ThreadId: GetCurrentThreadId(),
        ExceptionPointers: exception as *mut EXCEPTION_POINTERS,
        ClientPointers: 0,
    };
    let exception_param = if exception.is_null() {
        std::ptr::null()
    } else {
        &exception_info
    };
    let result = MiniDumpWriteDump(
        GetCurrentProcess(),
        GetCurrentProcessId(),
        file.as_raw_handle() as HANDLE,
        MiniDumpNormal,
        exception_param,
        std::ptr::null(),
        std::ptr::null(),
    );
    result != 0
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn writes_minidump() {
        let path = std::env::temp_dir()
            .join(format!("serialtool-dump-test-{}.dmp", std::process::id()));
        let ok = unsafe { write_dump(&path, std::ptr::null()) };
        let size = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        let _ = std::fs::remove_file(&path);
        assert!(ok, "MiniDumpWriteDump 返回失败");
        assert!(size > 0, "dump 文件为空");
    }
}
