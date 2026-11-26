//! 内置演示设备：没有串口硬件时也能验证日志高亮 / 终端交互。

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const DEMO_PORT: &str = "demo://live";

const BANNER: &str = concat!(
    "\x1b[1;32mSerialTool demo device\x1b[0m  (emulated Linux 6.1.0)\r\n",
    "Type \x1b[36mhelp\x1b[0m to list commands.\r\n\r\n",
    "root@demo:~# "
);

const LOG_INTERVAL_MS: u64 = 1400;

pub struct DemoState {
    pub out: VecDeque<u8>,
    pub input: String,
    pub tick: u32,
    pub last_cr: bool,
    /// 输出是否停在行首，用于在内核日志前面补换行
    pub at_line_start: bool,
}

pub struct DemoWriter {
    shared: Arc<Mutex<DemoState>>,
}

pub struct DemoReader {
    shared: Arc<Mutex<DemoState>>,
    last_log: Instant,
    booted: bool,
}

pub fn create() -> (DemoReader, DemoWriter) {
    let shared = Arc::new(Mutex::new(DemoState {
        out: VecDeque::new(),
        input: String::new(),
        tick: 0,
        last_cr: false,
        at_line_start: true,
    }));
    (
        DemoReader {
            shared: shared.clone(),
            last_log: Instant::now(),
            booted: false,
        },
        DemoWriter { shared },
    )
}

impl DemoWriter {
    pub fn write(&mut self, bytes: &[u8]) {
        let mut st = self.shared.lock().unwrap();
        for &b in bytes {
            match b {
                b'\r' => {
                    st.last_cr = true;
                    exec(&mut st);
                }
                b'\n' => {
                    if st.last_cr {
                        st.last_cr = false;
                    } else {
                        exec(&mut st);
                    }
                }
                b'\t' => {
                    st.input.push('\t');
                    st.out.push_back(b);
                }
                b'\x7f' | 0x08 => {
                    if st.input.pop().is_some() {
                        st.out.extend(b"\x08 \x08");
                    }
                }
                b'\x03' => {
                    st.input.clear();
                    st.out.extend(b"^C\r\nroot@demo:~# ");
                }
                0x20..=0x7e => {
                    st.input.push(b as char);
                    st.out.push_back(b);
                }
                _ => {}
            }
        }
        if !bytes.is_empty() {
            // 回显字符或提示符结尾，都停在行中
            st.at_line_start = false;
        }
    }
}

fn exec(st: &mut DemoState) {
    let cmd = st.input.trim().to_string();
    st.input.clear();
    st.out.extend(b"\r\n");
    match cmd.as_str() {
        "" => {}
        "help" => st.out.extend(
            b"help | uname -a | ls | pwd | date | cat /proc/cpuinfo | uptime | echo <text> | clear\r\n",
        ),
        "uname" | "uname -a" => st.out.extend(
            b"Linux demo 6.1.0-serial #1 SMP PREEMPT_DYNAMIC x86_64 GNU/Linux\r\n",
        ),
        "ls" => st.out.extend(
            b"bin  boot  dev  etc  home  lib  logs  mnt  opt  proc  root  sys  tmp  usr  var\r\n",
        ),
        "pwd" => st.out.extend(b"/root\r\n"),
        "date" => {
            let now = chrono::Local::now().format("%a %b %e %H:%M:%S %Z %Y");
            st.out.extend(format!("{now}\r\n").as_bytes());
        }
        "uptime" => {
            let up = 3600 + st.tick as u64 * 7;
            st.out.extend(
                format!(
                    " {:02}:{:02}:{:02} up {} min, 1 user, load average: 0.08, 0.12, 0.09\r\n",
                    up / 3600,
                    (up % 3600) / 60,
                    up % 60,
                    up / 60
                )
                .as_bytes(),
            );
        }
        "cat /proc/cpuinfo" => st.out.extend(
            b"processor\t: 0\r\nmodel name\t: SerialTool Emulated Cortex-A53\r\nBogoMIPS\t: 48.00\r\n\r\n",
        ),
        "clear" => {
            st.out.clear();
            st.out.extend(b"\x1b[2J\x1b[H");
        }
        other if other.starts_with("echo ") => {
            let rest = &other[5..];
            st.out.extend(rest.as_bytes());
            st.out.extend(b"\r\n");
        }
        other => {
            st.out
                .extend(format!("sh: {other}: command not found\r\n").as_bytes());
        }
    }
    st.out.extend(b"root@demo:~# ");
}

impl DemoReader {
    pub fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut st = self.shared.lock().unwrap();
        if !self.booted {
            self.booted = true;
            st.out.extend(BANNER.as_bytes());
            st.at_line_start = false;
        }
        if st.out.is_empty() && self.last_log.elapsed() >= Duration::from_millis(LOG_INTERVAL_MS)
        {
            self.last_log = Instant::now();
            st.tick += 1;
            if !st.at_line_start {
                st.out.extend(b"\r\n");
            }
            let line = fake_log(st.tick);
            st.out.extend(line.as_bytes());
            st.at_line_start = true;
        }
        let n = buf.len().min(st.out.len());
        for slot in buf.iter_mut().take(n) {
            *slot = st.out.pop_front().unwrap_or(0);
        }
        Ok(n)
    }
}

fn fake_log(tick: u32) -> String {
    let t = 12.0 + tick as f64 * 0.37;
    match tick % 7 {
        0 => format!(
            "[{t:>10.3}] eth0: link up, 1000Mbps, full-duplex, ip 192.168.1.{}\r\n",
            20 + tick % 200
        ),
        1 => format!(
            "[{t:>10.3}] usb 1-1: new high-speed USB device number {} using xhci_hcd\r\n",
            tick % 9 + 2
        ),
        2 => format!(
            "[{t:>10.3}] \x1b[33mWARN\x1b[0m  battery voltage low: 3.42V (threshold 3.50V)\r\n"
        ),
        3 => format!(
            "[{t:>10.3}] \x1b[32mINFO\x1b[0m  sensor=0x{:04X} temp={:.1}C hum={}%\r\n",
            0x1000 + tick,
            24.0 + (tick % 50) as f64 / 10.0,
            40 + tick % 30
        ),
        4 => format!(
            "[{t:>10.3}] \x1b[31mERROR\x1b[0m modbus timeout after 3000ms, retry {}/3, addr=0x{:02X}\r\n",
            tick % 3 + 1,
            tick % 255
        ),
        5 => format!(
            "[{t:>10.3}] \x1b[90mDEBUG\x1b[0m rx 24 bytes: 01 03 00 00 00 0A C5 CD\r\n"
        ),
        _ => format!(
            "[{t:>10.3}] \x1b[36mINFO\x1b[0m  heartbeat seq={} uptime={}s ok\r\n",
            tick,
            3600 + tick * 2
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_available(reader: &mut DemoReader) -> String {
        let mut buf = [0u8; 4096];
        let mut out = String::new();
        for _ in 0..32 {
            let n = reader.read(&mut buf).unwrap();
            if n == 0 {
                break;
            }
            out.push_str(&String::from_utf8_lossy(&buf[..n]));
        }
        out
    }

    #[test]
    fn demo_boots_with_banner() {
        let (mut reader, _writer) = create();
        let text = read_available(&mut reader);
        assert!(text.contains("SerialTool demo device"));
        assert!(text.ends_with("root@demo:~# "));
    }

    #[test]
    fn demo_executes_help() {
        let (mut reader, mut writer) = create();
        let _ = read_available(&mut reader);
        writer.write(b"help\r");
        let text = read_available(&mut reader);
        assert!(text.contains("help | uname -a"));
        assert!(text.ends_with("root@demo:~# "));
    }

    #[test]
    fn demo_echoes_unknown_command() {
        let (mut reader, mut writer) = create();
        let _ = read_available(&mut reader);
        writer.write(b"nope\r");
        let text = read_available(&mut reader);
        assert!(text.contains("sh: nope: command not found"));
    }
}
