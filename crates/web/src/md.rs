//! Markdown (with Streamlit's :color[] and $math$ niceties), formats, Python highlighting.
use crate::dom::esc;
use pulldown_cmark::{html::push_html, CowStr, Event, Options, Parser, Tag};

const COLORS: [&str; 8] = ["red", "green", "blue", "orange", "violet", "gray", "grey", "primary"];

fn colours(text: &str) -> String {
    let mut s = text.to_string();
    for c in COLORS {
        for (open, class) in [(format!(":{c}["), "ink"), (format!(":{c}-background["), "chip")] {
            while let Some(i) = s.find(&open) {
                let Some(j) = s[i..].find(']') else { break };
                let inner = s[i + open.len()..i + j].to_string();
                s.replace_range(i..=i + j, &format!("\u{1}{class}-{c}\u{2}{inner}\u{3}"));
            }
        }
    }
    s
}

/// Enough TeX for the few formulas in the help texts.
fn tex(t: &str) -> String {
    let mut s = esc(t);
    for (a, b) in [("\\Delta", "Δ"), ("\\delta", "δ"), ("\\alpha", "α"), ("\\beta", "β"), ("\\gamma", "γ"), ("\\sigma", "σ"), ("\\varepsilon", "ε"),
        ("\\epsilon", "ε"), ("\\mu", "µ"), ("\\nu", "ν"), ("\\omega", "ω"), ("\\Omega", "Ω"), ("\\theta", "θ"), ("\\lambda", "λ"), ("\\pi", "π"), ("\\rho", "ρ"),
        ("\\times", "×"), ("\\cdot", "·"), ("\\approx", "≈"), ("\\leq", "≤"), ("\\geq", "≥"), ("\\le", "≤"), ("\\ge", "≥"), ("\\pm", "±"), ("\\sum", "∑"),
        ("\\int", "∫"), ("\\sqrt", "√"), ("\\infty", "∞"), ("\\rightarrow", "→"), ("\\to", "→"), ("\\partial", "∂"), ("\\AA", "Å"), ("\\,", " "), ("\\;", " "),
        ("\\left", ""), ("\\right", ""), ("\\text", ""), ("\\mathrm", ""), ("\\mathbf", ""), ("\\quad", "  ")] { s = s.replace(a, b); }
    while let Some(i) = s.find("\\frac{") {
        let arg = |from: usize| { let mut d = 0; s[from..].char_indices().find_map(|(k, c)| { if c == '{' { d += 1 } else if c == '}' { d -= 1; if d == 0 { return Some(from + k) } } None }) };
        let Some(e1) = arg(i + 5) else { break };
        let Some(e2) = arg(e1 + 1) else { break };
        let r = format!("({})/({})", &s[i + 6..e1], s.get(e1 + 2..e2).unwrap_or(""));
        s.replace_range(i..=e2, &r);
    }
    let mut out = String::new();
    let c: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < c.len() {
        if (c[i] == '_' || c[i] == '^') && i + 1 < c.len() {
            let tag = if c[i] == '_' { "sub" } else { "sup" };
            let (a, b) = if c[i + 1] == '{' { let e = c[i..].iter().position(|x| *x == '}').map_or(c.len(), |k| i + k); (i + 2, e) } else { (i + 1, i + 2) };
            out += &format!("<{tag}>{}</{tag}>", c[a.min(b)..b].iter().collect::<String>());
            i = if c[i + 1] == '{' { b + 1 } else { b };
        } else { if c[i] != '{' && c[i] != '}' { out.push(c[i]); } i += 1; }
    }
    out
}

pub fn render(text: &str, html: bool) -> String {
    let text = colours(text);
    let mut o = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    if text.matches('$').count() >= 2 && text.contains('\\') { o |= Options::ENABLE_MATH; }
    let it = Parser::new_ext(&text, o).map(|e| match e {
        Event::Html(t) | Event::InlineHtml(t) if !html => Event::Text(t),
        Event::InlineMath(t) | Event::DisplayMath(t) => Event::Html(format!("<span class=tex>{}</span>", tex(&t)).into()),
        Event::Start(Tag::Link { link_type, dest_url, title, id }) => {
            let d = dest_url.trim().to_ascii_lowercase();
            let safe = ["http://", "https://", "mailto:", "#"].iter().any(|p| d.starts_with(p));
            Event::Start(Tag::Link { link_type, dest_url: if safe { dest_url } else { CowStr::from("#") }, title, id })
        }
        Event::SoftBreak if text.len() < 4000 && !html => Event::SoftBreak,
        e => e,
    });
    let mut out = String::new();
    push_html(&mut out, it);
    for c in COLORS {
        for k in ["ink", "chip"] { out = out.replace(&format!("\u{1}{k}-{c}\u{2}"), &format!("<span class=\"{k} {c}\">")); }
    }
    out.replace('\u{3}', "</span>").replace("<a href=\"http", "<a target=_blank rel=noopener href=\"http")
}

/// Without the surrounding paragraph, for labels.
pub fn inline(text: &str, html: bool) -> String {
    let r = render(text, html);
    let t = r.trim();
    match t.strip_prefix("<p>").and_then(|x| x.strip_suffix("</p>")) { Some(x) if !x.contains("<p>") => x.into(), _ => t.into() }
}

pub fn plain(text: &str) -> String { text.replace("**", "").replace('`', "") }

/// C-style number formats: %d %i %.3f %e %g, with text around.
pub fn printf(fmt: &str, v: f64) -> String {
    let Some(i) = fmt.find('%') else { return trim_num(v) };
    let rest = &fmt[i + 1..];
    let Some(k) = rest.find(|c: char| c.is_ascii_alphabetic()) else { return trim_num(v) };
    let prec = rest[..k].split_once('.').and_then(|x| x.1.parse::<usize>().ok());
    let body = match &rest[k..k + 1] {
        "d" | "i" | "u" => format!("{:.0}", v),
        "f" | "F" => format!("{:.*}", prec.unwrap_or(6), v),
        "e" | "E" => expo(v, prec.unwrap_or(6)),
        _ => general(v, prec.unwrap_or(6)),
    };
    format!("{}{}{}", &fmt[..i], body, rest[k + 1..].replace("%%", "%"))
}
pub fn expo(v: f64, p: usize) -> String {
    let s = format!("{:.*e}", p, v);
    let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
    let (sg, d) = match e.strip_prefix('-') { Some(d) => ('-', d), None => ('+', e) };
    format!("{m}e{sg}{d:0>2}")
}
pub fn general(v: f64, p: usize) -> String {
    let p = p.max(1);
    if v == 0.0 { return "0".into(); }
    let e = v.abs().log10().floor() as i32;
    if e < -5 || e >= p as i32 {
        let s = expo(v, p - 1);
        let (m, x) = s.split_once('e').unwrap();
        let m = if m.contains('.') { m.trim_end_matches('0').trim_end_matches('.') } else { m };
        format!("{m}e{x}")
    } else {
        let s = format!("{:.*}", (p as i32 - 1 - e).max(0) as usize, v);
        if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').into() } else { s }
    }
}
pub fn trim_num(v: f64) -> String { if v == v.trunc() && v.abs() < 1e15 { format!("{v:.0}") } else { general(v, 10) } }

const KEYWORDS: &[&str] = &["and", "as", "assert", "break", "class", "continue", "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if",
    "import", "in", "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while", "with", "yield", "None", "True", "False", "self",
    "do", "done", "then", "fi", "echo", "export", "set", "true", "false", "null"];

/// Highlight Python (good enough for shell and JSON too). One <i> per line for numbering.
pub fn highlight(code: &str, lang: &str) -> String {
    let c: Vec<char> = code.chars().collect();
    let mut o = String::with_capacity(code.len() * 2);
    let mut push = |class: &str, t: &str| {
        for (k, part) in t.split('\n').enumerate() {
            if k > 0 { o.push('\n'); }
            if part.is_empty() { continue; }
            if class.is_empty() { o += &esc(part) } else { o += &format!("<span class={class}>{}</span>", esc(part)) }
        }
    };
    if !matches!(lang, "python" | "bash" | "json" | "sh") { push("", code); return o; }
    let mut i = 0;
    while i < c.len() {
        let st = i;
        match c[i] {
            '#' if lang != "json" => { while i < c.len() && c[i] != '\n' { i += 1; } push("hc", &c[st..i].iter().collect::<String>()); }
            '"' | '\'' => {
                let t = c[i];
                let tri = i + 2 < c.len() && c[i + 1] == t && c[i + 2] == t;
                i += if tri { 3 } else { 1 };
                while i < c.len() {
                    if c[i] == '\\' { i += 2; continue; }
                    if tri { if c[i] == t && c.get(i + 1) == Some(&t) && c.get(i + 2) == Some(&t) { i += 3; break; } }
                    else if c[i] == t { i += 1; break; } else if c[i] == '\n' { break; }
                    i += 1;
                }
                i = i.min(c.len());
                push("hs", &c[st..i].iter().collect::<String>());
            }
            d if d.is_ascii_digit() => { while i < c.len() && (c[i].is_ascii_alphanumeric() || c[i] == '.' || c[i] == '_') { i += 1; } push("hn", &c[st..i].iter().collect::<String>()); }
            a if a.is_alphabetic() || a == '_' => {
                while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') { i += 1; }
                let w: String = c[st..i].iter().collect();
                let class = if KEYWORDS.contains(&w.as_str()) { "hk" } else if c.get(i) == Some(&'(') { "hf" } else { "" };
                push(class, &w);
            }
            _ => { while i < c.len() && !(c[i].is_alphanumeric() || matches!(c[i], '#' | '"' | '\'' | '_')) { i += 1; } if i == st { i += 1; } push("", &c[st..i].iter().collect::<String>()); }
        }
    }
    o
}
