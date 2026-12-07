use shade_core::typedefs::{TypeFragment, TypeSection};

pub struct Param {
    pub name: String,
    pub ty: String,
}

pub struct Method {
    pub name: String,
    pub params: Vec<Param>,
    pub returns: String,
}

pub struct Event {
    pub name: String,
    pub args: Vec<String>,
}

pub struct Field {
    pub name: String,
    pub ty: String,
}

pub enum Member {
    Method(Method),
    Event(Event),
    Field(Field),
}

impl Member {
    pub fn name(&self) -> &str {
        match self {
            Self::Method(method) => &method.name,
            Self::Event(event) => &event.name,
            Self::Field(field) => &field.name,
        }
    }
}

impl Method {
    pub fn parameter_list(&self) -> String {
        self.params
            .iter()
            .map(|param| if param.ty.is_empty() { param.name.clone() } else { format!("{}: {}", param.name, param.ty) })
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub fn signature(&self) -> String {
        format!("({}): {}", self.parameter_list(), self.returns)
    }
}

pub fn class_members(class: &'static str) -> Vec<Member> {
    let mut fragments: Vec<&'static TypeFragment> =
        shade_core::inventory::iter::<TypeFragment>.into_iter().filter(|fragment| fragment.section == TypeSection::ClassMembers(class)).collect();
    fragments.sort_by_key(|fragment| (fragment.order, fragment.source));
    let mut members: Vec<Member> = Vec::new();
    for line in fragments.iter().flat_map(|fragment| fragment.source.lines()).map(str::trim) {
        if line.is_empty() || line.starts_with("--") {
            continue;
        }
        let Some(member) = parse_line(line) else {
            eprintln!("warning: {class}: could not read typedef line {line:?}");
            continue;
        };
        if !members.iter().any(|existing| existing.name() == member.name()) {
            members.push(member);
        }
    }
    members
}

pub fn parse_line(line: &str) -> Option<Member> {
    let line = line.strip_prefix("@deprecated ").unwrap_or(line);
    if let Some(rest) = line.strip_prefix("function ") {
        return parse_method(rest).map(Member::Method);
    }
    let (name, ty) = split_once_top(line, ':')?;
    let name = name.trim();
    if name.is_empty() || !name.chars().all(|character| character.is_alphanumeric() || character == '_') {
        return None;
    }
    let ty = ty.trim();
    if let Some(inner) = ty.strip_prefix("GameBindableInput<").and_then(|inner| inner.strip_suffix('>')) {
        return Some(Member::Event(Event { name: name.to_string(), args: type_pack(inner) }));
    }
    Some(Member::Field(Field { name: name.to_string(), ty: ty.to_string() }))
}

fn parse_method(rest: &str) -> Option<Method> {
    let open = rest.find('(')?;
    let name = rest[..open].trim().to_string();
    let close = matching_paren(rest, open)?;
    let params = split_top(&rest[open + 1..close], ',')
        .into_iter()
        .map(|param| param.trim().to_string())
        .filter(|param| !param.is_empty())
        .filter(|param| param != "self" && !param.starts_with("self:"))
        .map(|param| match split_once_top(&param, ':') {
            Some((name, ty)) => Param { name: name.trim().to_string(), ty: ty.trim().to_string() },
            None => Param { name: param, ty: String::new() },
        })
        .collect();
    let tail = rest[close + 1..].trim();
    let returns = tail.strip_prefix(':').map(str::trim).filter(|returns| !returns.is_empty()).unwrap_or("()").to_string();
    Some(Method { name, params, returns })
}

fn type_pack(inner: &str) -> Vec<String> {
    let inner = inner.trim();
    let inner = if inner.starts_with('(') && matching_paren(inner, 0) == Some(inner.len() - 1) { &inner[1..inner.len() - 1] } else { inner };
    split_top(inner, ',').into_iter().map(|part| part.trim().to_string()).filter(|part| !part.is_empty()).collect()
}

fn matching_paren(text: &str, open: usize) -> Option<usize> {
    let mut depth = 0i32;
    for (index, character) in text.char_indices().skip_while(|(index, _)| *index < open) {
        match character {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

fn depth_walk(text: &str, mut visit: impl FnMut(usize, char, i32) -> bool) {
    let mut depth = 0i32;
    let mut previous = ' ';
    let mut quote: Option<char> = None;
    for (index, character) in text.char_indices() {
        if let Some(open) = quote {
            if character == open {
                quote = None;
            }
            previous = character;
            continue;
        }
        match character {
            '"' | '\'' => quote = Some(character),
            '(' | '{' | '[' | '<' => depth += 1,
            ')' | '}' | ']' => depth -= 1,
            '>' if previous != '-' => depth -= 1,
            _ => {
                if !visit(index, character, depth) {
                    return;
                }
            }
        }
        previous = character;
    }
}

pub fn split_top(text: &str, separator: char) -> Vec<String> {
    let mut parts = Vec::new();
    let mut start = 0;
    depth_walk(text, |index, character, depth| {
        if character == separator && depth == 0 {
            parts.push(text[start..index].to_string());
            start = index + character.len_utf8();
        }
        true
    });
    parts.push(text[start..].to_string());
    parts
}

fn split_once_top(text: &str, separator: char) -> Option<(String, String)> {
    let mut found = None;
    depth_walk(text, |index, character, depth| {
        if character == separator && depth == 0 {
            found = Some(index);
            return false;
        }
        true
    });
    found.map(|index| (text[..index].to_string(), text[index + separator.len_utf8()..].to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_methods_events_and_fields() {
        let Some(Member::Method(method)) = parse_line("function BindToClose(self, callback: () -> ()): ()") else { panic!() };
        assert_eq!(method.parameter_list(), "callback: () -> ()");
        let Some(Member::Event(event)) = parse_line("SoundEvent: GameBindableInput<(string, number)>") else { panic!() };
        assert_eq!(event.args, ["string", "number"]);
        let Some(Member::Field(field)) = parse_line("Expose: { [any]: any }") else { panic!() };
        assert_eq!(field.ty, "{ [any]: any }");
    }
}
