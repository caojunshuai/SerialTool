use chrono::{Local, TimeZone};
use encoding_rs::GBK;

/// 单行超过该字节数时强制切出，避免无换行数据把缓冲区撑大
const MAX_LINE_BYTES: usize = 16 * 1024;

pub fn now_ms() -> i64 {
    Local::now().timestamp_millis()
}

/// 会话日志与界面统一的时间戳格式
pub fn format_ts(ts_ms: i64) -> String {
    Local
        .timestamp_millis_opt(ts_ms)
        .single()
        .map(|value| value.format("%Y-%m-%d %H:%M:%S%.3f").to_string())
        .unwrap_or_default()
}

/// UTF-8 流式解码：跨包保留不完整的多字节序列
#[derive(Default)]
pub struct Utf8Stream {
    carry: Vec<u8>,
}

impl Utf8Stream {
    pub fn push(&mut self, input: &[u8]) -> String {
        if input.is_empty() && self.carry.is_empty() {
            return String::new();
        }
        let mut buf = Vec::with_capacity(self.carry.len() + input.len());
        buf.extend_from_slice(&self.carry);
        buf.extend_from_slice(input);
        self.carry.clear();

        let mut cut = buf.len();
        for back in 1..=3.min(buf.len()) {
            let idx = buf.len() - back;
            let byte = buf[idx];
            if byte & 0xC0 == 0x80 {
                continue;
            }
            let need = match byte {
                0x00..=0x7F => 1,
                0xC0..=0xDF => 2,
                0xE0..=0xEF => 3,
                0xF0..=0xF7 => 4,
                _ => 1,
            };
            if need > back {
                cut = idx;
            }
            break;
        }
        self.carry.extend_from_slice(&buf[cut..]);
        String::from_utf8_lossy(&buf[..cut]).into_owned()
    }

    pub fn flush(&mut self) -> String {
        if self.carry.is_empty() {
            return String::new();
        }
        let rest = std::mem::take(&mut self.carry);
        String::from_utf8_lossy(&rest).into_owned()
    }
}

/// GBK 流式解码：跨包保留末尾未配对的起始字节
#[derive(Default)]
pub struct GbkStream {
    carry: Vec<u8>,
}

impl GbkStream {
    pub fn push(&mut self, input: &[u8]) -> String {
        if input.is_empty() && self.carry.is_empty() {
            return String::new();
        }
        let mut buf = Vec::with_capacity(self.carry.len() + input.len());
        buf.extend_from_slice(&self.carry);
        buf.extend_from_slice(input);
        self.carry.clear();

        let complete = gbk_complete_len(&buf);
        self.carry.extend_from_slice(&buf[complete..]);
        GBK.decode_without_bom_handling(&buf[..complete]).0.into_owned()
    }

    pub fn flush(&mut self) -> String {
        if self.carry.is_empty() {
            return String::new();
        }
        let rest = std::mem::take(&mut self.carry);
        GBK.decode_without_bom_handling(&rest).0.into_owned()
    }
}

/// 从头部按 GBK 双字节配对扫描，返回完整序列的字节数
fn gbk_complete_len(buf: &[u8]) -> usize {
    let mut index = 0;
    while index < buf.len() {
        if (0x81..=0xFE).contains(&buf[index]) {
            if index + 1 >= buf.len() {
                return index;
            }
            index += 2;
        } else {
            index += 1;
        }
    }
    buf.len()
}

/// 接收数据解码：默认 UTF-8，可按配置切 GBK
pub enum ByteDecoder {
    Utf8(Utf8Stream),
    Gbk(GbkStream),
}

impl ByteDecoder {
    pub fn new(encoding: &str) -> Self {
        if encoding.eq_ignore_ascii_case("gbk") {
            Self::Gbk(GbkStream::default())
        } else {
            Self::Utf8(Utf8Stream::default())
        }
    }

    pub fn push(&mut self, input: &[u8]) -> String {
        match self {
            Self::Utf8(stream) => stream.push(input),
            Self::Gbk(stream) => stream.push(input),
        }
    }

    pub fn flush(&mut self) -> String {
        match self {
            Self::Utf8(stream) => stream.flush(),
            Self::Gbk(stream) => stream.flush(),
        }
    }
}

/// 按 \n 切行，兼容 \r\n；单行过长时强制切出
#[derive(Default)]
pub struct LineSplitter {
    buf: String,
}

impl LineSplitter {
    pub fn push(&mut self, text: &str, out: &mut Vec<String>) {
        self.buf.push_str(text);
        while let Some(idx) = self.buf.find('\n') {
            let mut line: String = self.buf.drain(..=idx).collect();
            line.pop();
            if line.ends_with('\r') {
                line.pop();
            }
            out.push(line);
        }
        if self.buf.len() > MAX_LINE_BYTES {
            out.push(std::mem::take(&mut self.buf));
        }
    }

    pub fn flush(&mut self) -> String {
        std::mem::take(&mut self.buf)
    }
}

/// 去掉 ANSI 转义与不可见控制字符，日志文本只保留可读内容
pub fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => match chars.next() {
                Some('[') => {
                    for c2 in chars.by_ref() {
                        if ('\x40'..='\x7e').contains(&c2) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    while let Some(c2) = chars.next() {
                        if c2 == '\x07' {
                            break;
                        }
                        if c2 == '\x1b' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                Some(_) | None => {}
            },
            '\t' => out.push('\t'),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {}
            c => out.push(c),
        }
    }
    out
}

pub fn parse_hex(input: &str) -> Result<Vec<u8>, String> {
    let cleaned: String = input
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ',' && *c != '_')
        .collect();
    let cleaned = cleaned.replace("0x", "").replace("0X", "");
    if cleaned.is_empty() {
        return Ok(Vec::new());
    }
    if !cleaned.len().is_multiple_of(2) {
        return Err("HEX 数据长度必须为偶数".into());
    }
    let raw = cleaned.as_bytes();
    let mut out = Vec::with_capacity(raw.len() / 2);
    let mut i = 0;
    while i < raw.len() {
        let pair = std::str::from_utf8(&raw[i..i + 2])
            .map_err(|_| "无效的 HEX 字符".to_string())?;
        let byte = u8::from_str_radix(pair, 16)
            .map_err(|_| format!("无效的 HEX 字节: {pair}"))?;
        out.push(byte);
        i += 2;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_stream_keeps_partial_sequence() {
        let mut stream = Utf8Stream::default();
        let bytes = "中".as_bytes();
        assert_eq!(stream.push(&bytes[..1]), "");
        assert_eq!(stream.push(&bytes[1..2]), "");
        assert_eq!(stream.push(&bytes[2..]), "中");
    }

    #[test]
    fn utf8_stream_mixes_ascii_and_partial() {
        let mut stream = Utf8Stream::default();
        let text = "a中b";
        let bytes = text.as_bytes();
        let first = stream.push(&bytes[..2]);
        assert_eq!(first, "a");
        let rest = stream.push(&bytes[2..]);
        assert_eq!(rest, "中b");
    }

    #[test]
    fn utf8_stream_flush_returns_carry() {
        let mut stream = Utf8Stream::default();
        let bytes = "中".as_bytes();
        assert_eq!(stream.push(&bytes[..2]), "");
        assert_eq!(stream.flush(), "\u{fffd}");
        assert_eq!(stream.flush(), "");
    }

    #[test]
    fn gbk_stream_keeps_partial_char() {
        let mut stream = GbkStream::default();
        assert_eq!(stream.push(&[0xD6]), "");
        assert_eq!(stream.push(&[0xD0]), "中");
        assert_eq!(stream.flush(), "");
    }

    #[test]
    fn gbk_stream_pairs_back_to_back_chars() {
        let mut stream = GbkStream::default();
        let text = stream.push(&[0xD6, 0xD6]);
        assert_eq!(text.chars().count(), 1);
        assert_eq!(stream.flush(), "");
    }

    #[test]
    fn gbk_stream_flush_replaces_dangling_lead() {
        let mut stream = GbkStream::default();
        assert_eq!(stream.push(&[0xD6]), "");
        assert_eq!(stream.flush(), "\u{fffd}");
        assert_eq!(stream.flush(), "");
    }

    #[test]
    fn byte_decoder_follows_encoding_setting() {
        let mut gbk = ByteDecoder::new("GBK");
        assert_eq!(gbk.push(&[0xB2]), "");
        assert_eq!(gbk.push(&[0xE2]), "测");

        let mut utf8 = ByteDecoder::new("");
        let bytes = "中".as_bytes();
        assert_eq!(utf8.push(&bytes[..1]), "");
        assert_eq!(utf8.push(&bytes[1..]), "中");
    }

    #[test]
    fn line_splitter_handles_crlf_and_lf() {
        let mut splitter = LineSplitter::default();
        let mut out = Vec::new();
        splitter.push("a\r\nb\n", &mut out);
        assert_eq!(out, vec!["a".to_string(), "b".to_string()]);
        splitter.push("tail", &mut out);
        assert_eq!(splitter.flush(), "tail");
    }

    #[test]
    fn line_splitter_breaks_long_line() {
        let mut splitter = LineSplitter::default();
        let mut out = Vec::new();
        let long = "x".repeat(MAX_LINE_BYTES + 1);
        splitter.push(&long, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].len(), MAX_LINE_BYTES + 1);
        assert_eq!(splitter.flush(), "");
    }

    #[test]
    fn strip_ansi_removes_csi_and_osc() {
        assert_eq!(
            strip_ansi("\x1b[31mERROR\x1b[0m ok\tend"),
            "ERROR ok\tend"
        );
        assert_eq!(strip_ansi("\x1b]0;title\x07x"), "x");
        assert_eq!(strip_ansi("a\x01b\x7fc"), "abc");
    }

    #[test]
    fn parse_hex_accepts_common_separators() {
        assert_eq!(parse_hex("01 03 0x0A, ff").unwrap(), vec![1, 3, 10, 255]);
        assert_eq!(parse_hex("").unwrap(), Vec::<u8>::new());
        assert!(parse_hex("0A0").is_err());
        assert!(parse_hex("zz").is_err());
    }

    #[test]
    fn format_ts_has_millisecond_precision() {
        let text = format_ts(1_700_000_000_123);
        assert!(text.ends_with(".123"));
        assert_eq!(text.len(), 23);
    }
}
