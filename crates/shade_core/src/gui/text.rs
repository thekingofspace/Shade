use crate::datatypes::Color3;

pub static NOTO_SANS_REGULAR: &[u8] = include_bytes!("../../assets/fonts/NotoSans-Regular.ttf");
pub static NOTO_SANS_BOLD: &[u8] = include_bytes!("../../assets/fonts/NotoSans-Bold.ttf");

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextRun {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub color: Option<Color3>,
    pub size: Option<f32>,
    pub transparency: Option<f32>,
}

#[derive(Clone, Debug, Default)]
struct Style {
    bold: bool,
    italic: bool,
    underline: bool,
    strikethrough: bool,
    uppercase: bool,
    color: Option<Color3>,
    size: Option<f32>,
    transparency: Option<f32>,
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let lower = tag.to_ascii_lowercase();
    let mut search = 0;
    while let Some(found) = lower[search..].find(name) {
        let start = search + found;
        let rest = tag[start + name.len()..].trim_start();
        if let Some(rest) = rest.strip_prefix('=') {
            let rest = rest.trim_start();
            let quote = rest.chars().next()?;
            if quote == '"' || quote == '\'' {
                let inner = &rest[1..];
                let end = inner.find(quote)?;
                return Some(&inner[..end]);
            }
        }
        search = start + name.len();
    }
    None
}

fn parse_color(value: &str) -> Option<Color3> {
    let value = value.trim();
    if value.starts_with('#') {
        return Color3::from_hex(value);
    }
    let inner = value.strip_prefix("rgb(").and_then(|rest| rest.strip_suffix(')'))?;
    let parts: Vec<f32> = inner.split(',').filter_map(|part| part.trim().parse().ok()).collect();
    match parts.as_slice() {
        [r, g, b] => Some(Color3::from_rgb(*r, *g, *b)),
        _ => None,
    }
}

fn same_style(a: &TextRun, b: &TextRun) -> bool {
    a.bold == b.bold
        && a.italic == b.italic
        && a.underline == b.underline
        && a.strikethrough == b.strikethrough
        && a.color == b.color
        && a.size == b.size
        && a.transparency == b.transparency
}

fn push(runs: &mut Vec<TextRun>, style: &Style, text: &str) {
    if text.is_empty() {
        return;
    }
    let text = unescape(text);
    let text = if style.uppercase { text.to_uppercase() } else { text };
    let run = TextRun {
        text,
        bold: style.bold,
        italic: style.italic,
        underline: style.underline,
        strikethrough: style.strikethrough,
        color: style.color,
        size: style.size,
        transparency: style.transparency,
    };
    if let Some(last) = runs.last_mut()
        && same_style(last, &run)
    {
        last.text.push_str(&run.text);
        return;
    }
    runs.push(run);
}

pub fn parse_rich_text(source: &str) -> Vec<TextRun> {
    let mut runs = Vec::new();
    let mut stack: Vec<(String, Style)> = Vec::new();
    let mut style = Style::default();
    let mut rest = source;
    while let Some(open) = rest.find('<') {
        let Some(close) = rest[open..].find('>') else {
            break;
        };
        push(&mut runs, &style, &rest[..open]);
        let tag = &rest[open + 1..open + close];
        rest = &rest[open + close + 1..];
        let trimmed = tag.trim();
        if let Some(name) = trimmed.strip_prefix('/') {
            let name = name.trim().to_ascii_lowercase();
            if let Some(index) = stack.iter().rposition(|(open_name, _)| *open_name == name) {
                style = stack[index].1.clone();
                stack.truncate(index);
            }
            continue;
        }
        let name: String = trimmed.chars().take_while(|character| character.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
        if name == "br" {
            push(&mut runs, &style, "\n");
            continue;
        }
        let self_closing = trimmed.ends_with('/');
        let previous = style.clone();
        match name.as_str() {
            "b" => style.bold = true,
            "i" => style.italic = true,
            "u" => style.underline = true,
            "s" => style.strikethrough = true,
            "uppercase" | "uc" => style.uppercase = true,
            "font" => {
                if let Some(color) = attribute(trimmed, "color").and_then(parse_color) {
                    style.color = Some(color);
                }
                if let Some(size) = attribute(trimmed, "size").and_then(|size| size.trim().parse::<f32>().ok()) {
                    style.size = Some(size.max(1.0));
                }
                if let Some(transparency) = attribute(trimmed, "transparency").and_then(|value| value.trim().parse::<f32>().ok()) {
                    style.transparency = Some(transparency.clamp(0.0, 1.0));
                }
                if let Some(weight) = attribute(trimmed, "weight") {
                    let weight = weight.trim().to_ascii_lowercase();
                    style.bold = matches!(weight.as_str(), "bold" | "semibold" | "extrabold" | "heavy" | "black")
                        || weight.parse::<u32>().is_ok_and(|value| value >= 600);
                }
            }
            _ => {
                push(&mut runs, &style, &format!("<{tag}>"));
                continue;
            }
        }
        if self_closing {
            style = previous;
        } else {
            stack.push((name, previous));
        }
    }
    push(&mut runs, &style, rest);
    runs
}

pub fn content_text(source: &str, rich: bool) -> String {
    if !rich {
        return source.to_string();
    }
    parse_rich_text(source).into_iter().map(|run| run.text).collect()
}

pub fn runs_for(source: &str, rich: bool, max_graphemes: i32) -> Vec<TextRun> {
    let mut runs = if rich { parse_rich_text(source) } else { vec![TextRun { text: source.to_string(), ..TextRun::default() }] };
    if max_graphemes >= 0 {
        let mut remaining = max_graphemes as usize;
        for run in &mut runs {
            let count = run.text.chars().count();
            if count <= remaining {
                remaining -= count;
                continue;
            }
            run.text = run.text.chars().take(remaining).collect();
            remaining = 0;
        }
        runs.retain(|run| !run.text.is_empty());
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rich_text_runs_and_content() {
        let runs = parse_rich_text("Hi <b>bold <font color=\"#ff0000\">red</font></b> &amp; done<br/>x");
        assert_eq!(content_text("Hi <b>bold</b> &lt;3", true), "Hi bold <3");
        assert_eq!(runs[0].text, "Hi ");
        assert!(runs[1].bold && runs[1].color.is_none());
        assert_eq!(runs[2].color, Some(Color3::new(1.0, 0.0, 0.0)));
        assert!(!runs[3].bold);
        assert!(runs.iter().any(|run| run.text.contains('\n')));
        let limited = runs_for("<b>abc</b>def", true, 4);
        assert_eq!(limited.iter().map(|run| run.text.as_str()).collect::<String>(), "abcd");
    }
}
