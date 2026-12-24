//! Chuẩn bị text cho TTS. Chuyển từ `zerotts/chunking.py` (MIT), thêm việc cắt câu đầu
//! ngắn hơn để có âm thanh sớm.
use regex::Regex;
use std::sync::LazyLock;

macro_rules! re {
    ($n:ident, $p:expr) => {
        static $n: LazyLock<Regex> = LazyLock::new(|| Regex::new($p).unwrap());
    };
}
re!(NEWLINE, r"(.?)[ \t]*(?:\r?\n[ \t]*)+");
re!(SENTENCE_END, r"[.!?…]\s+");
re!(COMMA, r",\s+");
re!(TRAILING, r"[^\w]+$");
re!(MID_PUNCT, "[^\\w\\s\\-/.,:?@!\"'%]");
re!(REPEAT_COMMA, r"\s*(?:,\s*)+");
re!(URL, r"https?://(?:www\.)?([^\s/]+)\S*");
// Ký hiệu Markdown không đọc thành lời.
re!(MARKDOWN, r"(?m)^\s{0,3}(?:#{1,6}\s+|>\s?|[-*+]\s+)|`+|\*\*|__");

const MAX_CHARS: usize = 225; // khoảng 15 s nói
const FIRST_MAX_CHARS: usize = 120;

pub fn normalize(text: &str) -> String {
    let t = URL.replace_all(text, "$1");
    let t = MARKDOWN.replace_all(&t, "");
    let t = t.replace(';', ",");
    NEWLINE
        .replace_all(&t, |c: &regex::Captures| {
            let prev = &c[1];
            if prev.is_empty() {
                String::new()
            } else if ".!?…,;:—–-\"')]}".contains(prev) || prev.trim().is_empty() {
                format!("{prev} ")
            } else {
                format!("{prev}. ")
            }
        })
        .trim()
        .to_string()
}

/// Cắt sau dấu câu, giữ dấu câu ở phần trước.
fn split_keep<'a>(re: &Regex, s: &'a str) -> Vec<&'a str> {
    let mut out = vec![];
    let mut at = 0;
    for m in re.find_iter(s) {
        let punct = s[m.start()..].chars().next().map_or(0, char::len_utf8);
        out.push(s[at..m.start() + punct].trim());
        at = m.end();
    }
    out.push(s[at..].trim());
    out.retain(|p| !p.is_empty());
    out
}

fn len(s: &str) -> usize {
    s.chars().count()
}

fn pack(pieces: Vec<String>, max: usize) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for p in pieces {
        match out.last_mut() {
            Some(l) if len(l) + 1 + len(&p) <= max => {
                l.push(' ');
                l.push_str(&p);
            }
            _ => out.push(p),
        }
    }
    out
}

fn atomize(s: &str, max: usize) -> Vec<String> {
    if len(s) <= max {
        return vec![s.to_string()];
    }
    let commas = split_keep(&COMMA, s);
    if commas.len() > 1 {
        return pack(commas.into_iter().flat_map(|c| atomize(c, max)).collect(), max);
    }
    let words = s.split_whitespace().flat_map(|w| {
        let c: Vec<char> = w.chars().collect();
        c.chunks(max).map(|x| x.iter().collect::<String>()).collect::<Vec<_>>()
    });
    pack(words.collect(), max)
}

fn clean(seg: &str) -> String {
    let seg = seg.trim();
    let (core, tail) = match TRAILING.find(seg) {
        Some(m) => (&seg[..m.start()], seg[m.start()..].trim_end()),
        None => (seg, ""),
    };
    let end = tail.chars().last().filter(|c| ".!?".contains(*c)).unwrap_or('.');
    // Giữ "%" ở cuối, vì đó là chữ phải đọc.
    let pct = if tail.starts_with('%') { "%" } else { "" };
    let core = MID_PUNCT.replace_all(core, ",");
    // Dấu phẩy đứng một mình giữ nguyên, vì có thể là số thập phân "3,2".
    let core = REPEAT_COMMA.replace_all(&core, |c: &regex::Captures| if &c[0] == "," { "," } else { ", " });
    let core = core.trim_matches([' ', ',']);
    if core.is_empty() { String::new() } else { format!("{core}{pct}{end}") }
}

/// Các đoạn sẵn sàng đưa vào model. Đoạn đầu ngắn để giảm thời gian chờ.
pub fn chunks(text: &str) -> Vec<String> {
    let t = normalize(text);
    let mut sents = split_keep(&SENTENCE_END, &t).into_iter();
    let Some(first) = sents.next() else { return vec![] };
    let mut head = atomize(first, FIRST_MAX_CHARS);
    let mut out = vec![head.remove(0)];
    head.extend(sents.flat_map(|s| atomize(s, MAX_CHARS)));
    out.extend(pack(head, MAX_CHARS));
    out.iter().map(|s| clean(s)).filter(|s| !s.is_empty()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn khong_cat_so_thap_phan_va_ten_mien() {
        assert_eq!(chunks("Tăng 3.5 lần ở github.com hôm nay."), ["Tăng 3.5 lần ở github.com hôm nay."]);
        assert_eq!(chunks("Lạm phát là 3,2%."), ["Lạm phát là 3,2%."]);
    }
    #[test]
    fn cau_dau_tach_rieng() {
        let c = chunks("Câu một. Câu hai! Câu ba?");
        assert_eq!(c, ["Câu một.", "Câu hai! Câu ba?"]);
    }
    #[test]
    fn xuong_dong_thanh_dau_cham() {
        assert_eq!(chunks("Tiêu đề\n\nNội dung"), ["Tiêu đề.", "Nội dung."]);
    }
    #[test]
    fn markdown_va_url() {
        assert_eq!(chunks("- **Chạy** `cargo test` tại https://www.example.com/a?b=1"), ["Chạy cargo test tại example.com."]);
    }
    #[test]
    fn text_rong_hoac_chi_co_dau() {
        assert!(chunks("").is_empty());
        assert!(chunks("  \n\t ").is_empty());
        assert!(chunks("--- ***").is_empty());
    }
    #[test]
    fn khong_doan_nao_qua_dai() {
        for s in ["từ ".repeat(2000), "x".repeat(5000), "một, hai ba, ".repeat(300), "🙂".repeat(900) + "a"] {
            let c = chunks(&s);
            assert!(!c.is_empty());
            assert!(c.iter().all(|x| len(x) <= MAX_CHARS + 2), "{}", c.iter().map(|x| len(x)).max().unwrap());
        }
    }
}
