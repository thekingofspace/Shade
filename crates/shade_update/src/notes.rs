#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoteLine {
    Heading(String),
    Bullet(String),
    Code(String),
    Text(String),
    Gap,
}

fn link_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let Some(close) = rest[open..].find("](").map(|index| open + index) else {
            break;
        };
        let Some(end) = rest[close..].find(')').map(|index| close + index) else {
            break;
        };
        out.push_str(&rest[..open]);
        out.push_str(&rest[open + 1..close]);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

pub fn plain(text: &str) -> String {
    link_text(text).replace("**", "").replace("__", "").replace('`', "").trim().to_string()
}

pub fn note_lines(markdown: &str) -> Vec<NoteLine> {
    let mut lines = Vec::new();
    let mut code = false;
    for raw in markdown.lines() {
        let line = raw.trim_end();
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            code = !code;
            continue;
        }
        if code {
            lines.push(NoteLine::Code(line.to_string()));
            continue;
        }
        if trimmed.is_empty() {
            if !matches!(lines.last(), None | Some(NoteLine::Gap)) {
                lines.push(NoteLine::Gap);
            }
            continue;
        }
        let heading = trimmed.trim_start_matches('#');
        if heading.len() < trimmed.len() && heading.starts_with(' ') {
            lines.push(NoteLine::Heading(plain(heading)));
        } else if let Some(item) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
            lines.push(NoteLine::Bullet(plain(item)));
        } else if trimmed.starts_with("**") && trimmed.ends_with("**") && trimmed.len() > 4 {
            lines.push(NoteLine::Heading(plain(trimmed)));
        } else {
            lines.push(NoteLine::Text(plain(trimmed)));
        }
    }
    while matches!(lines.last(), Some(NoteLine::Gap)) {
        lines.pop();
    }
    lines
}
