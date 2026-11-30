#[derive(Clone, Debug, PartialEq)]
pub enum ColorStyle {
    New,
    Rgb,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExposeValue {
    Number(f64),
    String(String),
    Bool(bool),
    Instance(Option<String>),
    Vector3([f64; 3]),
    Vector2([f64; 2]),
    Color3([f64; 3], ColorStyle),
    UDim2([f64; 4]),
    Enum(String, String),
    Other(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExposeField {
    pub path: Vec<String>,
    pub value: ExposeValue,
    pub start: usize,
    pub end: usize,
}

impl ExposeField {
    pub fn key(&self) -> String {
        self.path.join("/")
    }

    pub fn dotted(&self) -> String {
        self.path.join(".")
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Name(String),
    Number(f64),
    Text(String),
    Symbol(char),
}

struct Lexer<'a> {
    bytes: &'a [u8],
    source: &'a str,
    at: usize,
}

fn long_level(bytes: &[u8], at: usize) -> Option<usize> {
    if bytes.get(at) != Some(&b'[') {
        return None;
    }
    let mut level = 0;
    while bytes.get(at + 1 + level) == Some(&b'=') {
        level += 1;
    }
    (bytes.get(at + 1 + level) == Some(&b'[')).then_some(level)
}

fn long_end(bytes: &[u8], from: usize, level: usize) -> Option<usize> {
    let mut index = from;
    while index < bytes.len() {
        if bytes[index] == b']' {
            let mut count = 0;
            while bytes.get(index + 1 + count) == Some(&b'=') {
                count += 1;
            }
            if count == level && bytes.get(index + 1 + count) == Some(&b']') {
                return Some(index + count + 2);
            }
        }
        index += 1;
    }
    None
}

impl<'a> Lexer<'a> {
    fn next(&mut self) -> Result<Option<(Token, usize, usize)>, String> {
        loop {
            while self.at < self.bytes.len() && self.bytes[self.at].is_ascii_whitespace() {
                self.at += 1;
            }
            if self.bytes.get(self.at) == Some(&b'-') && self.bytes.get(self.at + 1) == Some(&b'-') {
                match long_level(self.bytes, self.at + 2) {
                    Some(level) => self.at = long_end(self.bytes, self.at + 4 + level, level).ok_or("a long comment is never closed")?,
                    None => {
                        while self.at < self.bytes.len() && self.bytes[self.at] != b'\n' {
                            self.at += 1;
                        }
                    }
                }
                continue;
            }
            break;
        }
        let start = self.at;
        let Some(&byte) = self.bytes.get(self.at) else {
            return Ok(None);
        };
        if byte.is_ascii_alphabetic() || byte == b'_' {
            while self.at < self.bytes.len() && (self.bytes[self.at].is_ascii_alphanumeric() || self.bytes[self.at] == b'_') {
                self.at += 1;
            }
            return Ok(Some((Token::Name(self.source[start..self.at].to_string()), start, self.at)));
        }
        if byte.is_ascii_digit() || (byte == b'.' && self.bytes.get(self.at + 1).is_some_and(u8::is_ascii_digit)) {
            while self.at < self.bytes.len() && (self.bytes[self.at].is_ascii_alphanumeric() || matches!(self.bytes[self.at], b'.' | b'_')) {
                if matches!(self.bytes[self.at], b'e' | b'E') && matches!(self.bytes.get(self.at + 1), Some(b'-' | b'+')) && !self.source[start..self.at].starts_with("0x") {
                    self.at += 1;
                }
                self.at += 1;
            }
            let text = self.source[start..self.at].replace('_', "");
            let number = if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
                i64::from_str_radix(hex, 16).map(|value| value as f64).map_err(|_| format!("{text} is not a number"))?
            } else if let Some(binary) = text.strip_prefix("0b").or_else(|| text.strip_prefix("0B")) {
                i64::from_str_radix(binary, 2).map(|value| value as f64).map_err(|_| format!("{text} is not a number"))?
            } else {
                text.parse::<f64>().map_err(|_| format!("{text} is not a number"))?
            };
            return Ok(Some((Token::Number(number), start, self.at)));
        }
        if matches!(byte, b'"' | b'\'' | b'`') {
            self.at += 1;
            let mut text = String::new();
            loop {
                let Some(&current) = self.bytes.get(self.at) else {
                    return Err(String::from("a string is never closed"));
                };
                self.at += 1;
                match current {
                    b'\\' => {
                        let Some(&escaped) = self.bytes.get(self.at) else {
                            return Err(String::from("a string is never closed"));
                        };
                        self.at += 1;
                        text.push(match escaped {
                            b'n' => '\n',
                            b't' => '\t',
                            b'r' => '\r',
                            b'0' => '\0',
                            other => other as char,
                        });
                    }
                    b'\n' if byte != b'`' => return Err(String::from("a string is never closed")),
                    current if current == byte => break,
                    _ => {
                        let char_start = self.at - 1;
                        let width = self.source[char_start..].chars().next().map(char::len_utf8).unwrap_or(1);
                        text.push_str(&self.source[char_start..char_start + width]);
                        self.at = char_start + width;
                    }
                }
            }
            return Ok(Some((Token::Text(text), start, self.at)));
        }
        if let Some(level) = long_level(self.bytes, self.at) {
            let end = long_end(self.bytes, self.at + 2 + level, level).ok_or("a long string is never closed")?;
            let inner = &self.source[self.at + 2 + level..end - 2 - level];
            self.at = end;
            return Ok(Some((Token::Text(inner.trim_start_matches('\n').to_string()), start, end)));
        }
        let width = self.source[self.at..].chars().next().map(char::len_utf8).unwrap_or(1);
        self.at += width;
        Ok(Some((Token::Symbol(self.source[start..self.at].chars().next().unwrap_or(' ')), start, self.at)))
    }
}

const MAX_LOCAL_DEPTH: usize = 8;

struct Parser {
    tokens: Vec<(Token, usize, usize)>,
    index: usize,
    locals: std::collections::HashMap<String, usize>,
    resolving: Vec<String>,
}

fn is_name(token: Option<&(Token, usize, usize)>, names: &[&str]) -> bool {
    matches!(token, Some((Token::Name(name), _, _)) if names.contains(&name.as_str()))
}

fn continues(token: Option<&Token>) -> bool {
    match token {
        Some(Token::Symbol(symbol)) => "+-*/%^.<>=~:([{#".contains(*symbol),
        Some(Token::Name(name)) => matches!(name.as_str(), "and" | "or"),
        Some(Token::Text(_)) => true,
        _ => false,
    }
}

fn local_value_start(tokens: &[(Token, usize, usize)], name_index: usize) -> Option<usize> {
    let mut index = name_index + 1;
    if matches!(tokens.get(index), Some((Token::Symbol(':'), _, _))) {
        let mut depth = 0i32;
        index += 1;
        loop {
            match tokens.get(index).map(|(token, _, _)| token) {
                None => return None,
                Some(Token::Symbol('-')) if matches!(tokens.get(index + 1), Some((Token::Symbol('>'), _, _))) => index += 1,
                Some(Token::Symbol('(' | '{' | '[' | '<')) => depth += 1,
                Some(Token::Symbol(')' | '}' | ']' | '>')) => depth -= 1,
                Some(Token::Symbol('=')) if depth == 0 => break,
                _ => {}
            }
            index += 1;
        }
    }
    matches!(tokens.get(index), Some((Token::Symbol('='), _, _))).then_some(index + 1)
}

fn visible_locals(tokens: &[(Token, usize, usize)], before: usize) -> std::collections::HashMap<String, usize> {
    let mut locals = std::collections::HashMap::new();
    let mut depth = 0i32;
    let mut floor = 0i32;
    for index in (0..before).rev() {
        let token = tokens.get(index);
        if is_name(token, &["end", "until"]) {
            depth += 1;
        } else if is_name(token, &["function", "do", "if", "repeat"]) {
            depth -= 1;
            floor = floor.min(depth);
        } else if is_name(token, &["local"])
            && depth == floor
            && let Some((Token::Name(name), _, _)) = tokens.get(index + 1)
            && !locals.contains_key(name)
            && let Some(start) = local_value_start(tokens, index + 1)
        {
            locals.insert(name.clone(), start);
        }
    }
    locals
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.index).map(|(token, _, _)| token)
    }

    fn take(&mut self) -> Result<(Token, usize, usize), String> {
        let token = self.tokens.get(self.index).cloned().ok_or("the Expose table is never closed")?;
        self.index += 1;
        Ok(token)
    }

    fn expect(&mut self, symbol: char) -> Result<usize, String> {
        match self.take()? {
            (Token::Symbol(found), _, end) if found == symbol => Ok(end),
            (_, start, _) => Err(format!("expected '{symbol}' at byte {start}")),
        }
    }

    fn numbers(&mut self) -> Result<Option<Vec<f64>>, String> {
        self.expect('(')?;
        let mut values = Vec::new();
        let mut simple = true;
        let mut depth = 0;
        loop {
            let (token, _, _) = self.take()?;
            match token {
                Token::Symbol(')') if depth == 0 => break,
                Token::Symbol('(') => {
                    depth += 1;
                    simple = false;
                }
                Token::Symbol(')') => depth -= 1,
                Token::Symbol(',') if depth == 0 => {}
                Token::Symbol('-') if matches!(self.peek(), Some(Token::Number(_))) => {
                    if let (Token::Number(value), _, _) = self.take()? {
                        values.push(-value);
                    }
                }
                Token::Number(value) => values.push(value),
                _ => simple = false,
            }
        }
        Ok(simple.then_some(values))
    }

    fn skip_expression(&mut self) -> Result<(), String> {
        let mut depth = 0i32;
        while let Some(token) = self.peek() {
            match token {
                Token::Symbol('(' | '{' | '[') => depth += 1,
                Token::Symbol(')' | ']') => depth -= 1,
                Token::Symbol('}') if depth == 0 => return Ok(()),
                Token::Symbol('}') => depth -= 1,
                Token::Symbol(',' | ';') if depth == 0 => return Ok(()),
                _ => {}
            }
            self.index += 1;
        }
        Err(String::from("the Expose table is never closed"))
    }

    fn ends_value(&self, index: usize, statement: bool) -> bool {
        let token = self.tokens.get(index).map(|(token, _, _)| token);
        if statement { !continues(token) } else { matches!(token, Some(Token::Symbol(',' | ';' | '}'))) }
    }

    fn statement_other(source: &str, start: usize) -> (String, usize) {
        let end = source[start..].find('\n').map(|offset| start + offset).unwrap_or(source.len());
        (source[start..end].trim().trim_end_matches(';').trim().to_string(), end)
    }

    fn resolve_local(&mut self, source: &str, path: &[String], fields: &mut Vec<ExposeField>, statement: bool) -> Result<bool, String> {
        let Some((Token::Name(name), _, _)) = self.tokens.get(self.index).cloned() else {
            return Ok(false);
        };
        let Some(&target) = self.locals.get(&name) else {
            return Ok(false);
        };
        if target >= self.index || !self.ends_value(self.index + 1, statement) || self.resolving.len() >= MAX_LOCAL_DEPTH || self.resolving.contains(&name) {
            return Ok(false);
        }
        let resume = self.index + 1;
        self.resolving.push(name);
        self.index = target;
        let result = self.value_in(source, path.to_vec(), fields, true);
        self.resolving.pop();
        self.index = resume;
        result.map(|_| true)
    }

    fn value(&mut self, source: &str, path: Vec<String>, fields: &mut Vec<ExposeField>) -> Result<(), String> {
        self.value_in(source, path, fields, false)
    }

    fn value_in(&mut self, source: &str, path: Vec<String>, fields: &mut Vec<ExposeField>, statement: bool) -> Result<(), String> {
        let start = self.tokens.get(self.index).map(|(_, start, _)| *start).ok_or("the Expose table is never closed")?;
        if matches!(self.peek(), Some(Token::Symbol('{'))) {
            let before = fields.len();
            self.table(source, path.clone(), fields)?;
            if statement && !self.ends_value(self.index, true) {
                fields.truncate(before);
                let (text, end) = Self::statement_other(source, start);
                fields.push(ExposeField { path, value: ExposeValue::Other(text), start, end });
            }
            return Ok(());
        }
        if self.resolve_local(source, &path, fields, statement)? {
            return Ok(());
        }
        let checkpoint = self.index;
        let typed = match self.take()? {
            (Token::Number(value), _, _) => Some(ExposeValue::Number(value)),
            (Token::Symbol('-'), _, _) => match self.take()? {
                (Token::Number(value), _, _) => Some(ExposeValue::Number(-value)),
                _ => None,
            },
            (Token::Text(text), _, _) => Some(ExposeValue::String(text)),
            (Token::Name(name), _, _) if name == "true" || name == "false" => Some(ExposeValue::Bool(name == "true")),
            (Token::Name(name), _, _) if name == "Instance" && self.ends_value(self.index, statement) => Some(ExposeValue::Instance(None)),
            (Token::Name(name), _, _)
                if name == "Instance"
                    && matches!(self.tokens.get(self.index), Some((Token::Symbol(':'), _, _)))
                    && matches!(self.tokens.get(self.index + 1), Some((Token::Symbol(':'), _, _))) =>
            {
                self.index += 2;
                match self.take()? {
                    (Token::Name(kind), _, _) if kind == "any" => Some(ExposeValue::Instance(None)),
                    (Token::Name(kind), _, _) => Some(ExposeValue::Instance(Some(kind))),
                    _ => None,
                }
            }
            (Token::Name(name), _, _) if name == "Enum" => {
                let mut parts = Vec::new();
                while matches!(self.peek(), Some(Token::Symbol('.'))) {
                    self.index += 1;
                    match self.take()? {
                        (Token::Name(part), _, _) => parts.push(part),
                        _ => break,
                    }
                }
                (parts.len() == 2).then(|| ExposeValue::Enum(parts[0].clone(), parts[1].clone()))
            }
            (Token::Name(name), _, _) if matches!(name.as_str(), "Vector3" | "Vector2" | "Color3" | "UDim2") => {
                let constructor = match (self.take()?, self.take()?) {
                    ((Token::Symbol('.'), _, _), (Token::Name(constructor), _, _)) => constructor,
                    _ => String::new(),
                };
                match self.numbers()? {
                    Some(values) => match (name.as_str(), constructor.as_str(), values.as_slice()) {
                        ("Vector3", "new", [x, y, z]) => Some(ExposeValue::Vector3([*x, *y, *z])),
                        ("Vector3", "new", []) => Some(ExposeValue::Vector3([0.0; 3])),
                        ("Vector2", "new", [x, y]) => Some(ExposeValue::Vector2([*x, *y])),
                        ("Vector2", "new", []) => Some(ExposeValue::Vector2([0.0; 2])),
                        ("Color3", "new", [r, g, b]) => Some(ExposeValue::Color3([*r, *g, *b], ColorStyle::New)),
                        ("Color3", "fromRGB", [r, g, b]) => Some(ExposeValue::Color3([*r / 255.0, *g / 255.0, *b / 255.0], ColorStyle::Rgb)),
                        ("UDim2", "new", [a, b, c, d]) => Some(ExposeValue::UDim2([*a, *b, *c, *d])),
                        ("UDim2", "fromScale", [x, y]) => Some(ExposeValue::UDim2([*x, 0.0, *y, 0.0])),
                        ("UDim2", "fromOffset", [x, y]) => Some(ExposeValue::UDim2([0.0, *x, 0.0, *y])),
                        _ => None,
                    },
                    None => None,
                }
            }
            _ => None,
        };
        let simple_end = self.ends_value(self.index, statement);
        let value = match typed {
            Some(value) if simple_end => value,
            _ if statement => {
                let (text, end) = Self::statement_other(source, start);
                fields.push(ExposeField { path, value: ExposeValue::Other(text), start, end });
                return Ok(());
            }
            _ => {
                self.index = checkpoint;
                self.skip_expression()?;
                let end = self.tokens.get(self.index - 1).map(|(_, _, end)| *end).unwrap_or(start);
                ExposeValue::Other(source[start..end].trim().to_string())
            }
        };
        let end = self.tokens.get(self.index - 1).map(|(_, _, end)| *end).unwrap_or(start);
        fields.push(ExposeField { path, value, start, end });
        Ok(())
    }

    fn table(&mut self, source: &str, prefix: Vec<String>, fields: &mut Vec<ExposeField>) -> Result<(), String> {
        self.expect('{')?;
        let mut position = 0;
        loop {
            match self.peek() {
                Some(Token::Symbol('}')) => {
                    self.index += 1;
                    return Ok(());
                }
                None => return Err(String::from("the Expose table is never closed")),
                _ => {}
            }
            let key = match (self.tokens.get(self.index).map(|(token, _, _)| token.clone()), self.tokens.get(self.index + 1).map(|(token, _, _)| token.clone())) {
                (Some(Token::Name(name)), Some(Token::Symbol('='))) => {
                    self.index += 2;
                    name
                }
                (Some(Token::Symbol('[')), _) => {
                    self.index += 1;
                    let key = match self.take()? {
                        (Token::Text(text), _, _) => text,
                        (Token::Number(number), _, _) => format!("{number}"),
                        (_, start, _) => return Err(format!("unsupported key at byte {start}")),
                    };
                    self.expect(']')?;
                    self.expect('=')?;
                    key
                }
                _ => {
                    position += 1;
                    position.to_string()
                }
            };
            let mut path = prefix.clone();
            path.push(key);
            self.value(source, path, fields)?;
            if matches!(self.peek(), Some(Token::Symbol(',' | ';'))) {
                self.index += 1;
            }
        }
    }
}

pub fn parse(source: &str) -> Result<Option<Vec<ExposeField>>, String> {
    let mut lexer = Lexer { bytes: source.as_bytes(), source, at: 0 };
    let mut tokens = Vec::new();
    while let Some(token) = lexer.next()? {
        tokens.push(token);
    }
    let start = tokens.windows(4).position(|window| {
        matches!(&window[0].0, Token::Name(name) if name == "script")
            && window[1].0 == Token::Symbol('.')
            && matches!(&window[2].0, Token::Name(name) if name == "Expose")
            && window[3].0 == Token::Symbol('=')
    });
    let Some(start) = start else {
        return Ok(None);
    };
    if !matches!(tokens.get(start + 4), Some((Token::Symbol('{'), _, _))) {
        return Err(String::from("script.Expose must be set to a table written in the script, like script.Expose = { Speed = 10 }"));
    }
    let locals = visible_locals(&tokens, start);
    let mut parser = Parser { tokens, index: start + 4, locals, resolving: Vec::new() };
    let mut fields = Vec::new();
    parser.table(source, Vec::new(), &mut fields)?;
    Ok(Some(fields))
}

fn number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        let text = format!("{value:.6}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for character in text.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

pub fn format_value(value: &ExposeValue) -> String {
    match value {
        ExposeValue::Number(value) => number(*value),
        ExposeValue::String(text) => quote(text),
        ExposeValue::Bool(flag) => flag.to_string(),
        ExposeValue::Instance(None) => String::from("Instance"),
        ExposeValue::Instance(Some(kind)) => format!("Instance :: {kind}"),
        ExposeValue::Vector3([x, y, z]) => format!("Vector3.new({}, {}, {})", number(*x), number(*y), number(*z)),
        ExposeValue::Vector2([x, y]) => format!("Vector2.new({}, {})", number(*x), number(*y)),
        ExposeValue::Color3([r, g, b], ColorStyle::Rgb) => {
            let byte = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as i64;
            format!("Color3.fromRGB({}, {}, {})", byte(*r), byte(*g), byte(*b))
        }
        ExposeValue::Color3([r, g, b], ColorStyle::New) => format!("Color3.new({}, {}, {})", number(*r), number(*g), number(*b)),
        ExposeValue::UDim2([a, b, c, d]) => format!("UDim2.new({}, {}, {}, {})", number(*a), number(*b), number(*c), number(*d)),
        ExposeValue::Enum(kind, item) => format!("Enum.{kind}.{item}"),
        ExposeValue::Other(text) => text.clone(),
    }
}

pub fn replace(source: &str, key: &str, value: &ExposeValue) -> Result<String, String> {
    let fields = parse(source)?.ok_or("the script has no script.Expose table")?;
    let field = fields.iter().find(|field| field.key() == key).ok_or_else(|| format!("{key} is no longer in script.Expose"))?;
    let mut out = String::with_capacity(source.len() + 16);
    out.push_str(&source[..field.start]);
    out.push_str(&format_value(value));
    out.push_str(&source[field.end..]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = r#"local Players = 1
-- script.Expose = { Fake = 1 }
script.Expose = {
	Speed = 16, -- walk speed
	Name = "Ann \"the\" Brave",
	Jump = true,
	Target = Instance,
	Spawn = Vector3.new(0, -5.5, 10),
	Tint = Color3.fromRGB(255, 128, 0),
	Mode = Enum.CameraType.Scriptable,
	Gun = {
		Damage = 25;
		Sound = [[pew]],
		["Fire Rate"] = 0.1,
	},
	Computed = math.max(1, 2),
	1.5,
}
print(script.Expose.Speed)
"#;

    #[test]
    fn expose_tables_parse_and_rewrite() {
        let fields = parse(SOURCE).unwrap().unwrap();
        let keys: Vec<String> = fields.iter().map(ExposeField::key).collect();
        assert_eq!(keys, ["Speed", "Name", "Jump", "Target", "Spawn", "Tint", "Mode", "Gun/Damage", "Gun/Sound", "Gun/Fire Rate", "Computed", "1"]);
        assert_eq!(fields[0].value, ExposeValue::Number(16.0));
        assert_eq!(fields[1].value, ExposeValue::String(String::from("Ann \"the\" Brave")));
        assert_eq!(fields[3].value, ExposeValue::Instance(None));
        let typed = parse("script.Expose = { A = Instance :: Part, B = Instance :: any }").unwrap().unwrap();
        assert_eq!(typed[0].value, ExposeValue::Instance(Some(String::from("Part"))));
        assert_eq!(typed[1].value, ExposeValue::Instance(None));
        assert_eq!(fields[4].value, ExposeValue::Vector3([0.0, -5.5, 10.0]));
        assert_eq!(fields[6].value, ExposeValue::Enum(String::from("CameraType"), String::from("Scriptable")));
        assert_eq!(fields[8].value, ExposeValue::String(String::from("pew")));
        assert_eq!(fields[10].value, ExposeValue::Other(String::from("math.max(1, 2)")));
        let edited = replace(SOURCE, "Gun/Damage", &ExposeValue::Number(40.0)).unwrap();
        assert!(edited.contains("Damage = 40;"));
        let edited = replace(&edited, "Spawn", &ExposeValue::Vector3([1.0, 2.0, 3.25])).unwrap();
        assert!(edited.contains("Spawn = Vector3.new(1, 2, 3.25),"));
        let edited = replace(&edited, "Tint", &ExposeValue::Color3([0.0, 1.0, 0.5], ColorStyle::Rgb)).unwrap();
        assert!(edited.contains("Tint = Color3.fromRGB(0, 255, 128),"));
        assert!(edited.contains("-- walk speed"));
        assert_eq!(parse("print(1)").unwrap(), None);
        assert!(parse("script.Expose = {\n\tSpeed = 1,\n").is_err());
        assert!(parse("script.Expose = makeTable()").is_err());
    }

    #[test]
    fn expose_fields_resolve_locals() {
        let source = "local list = {1, 2, 3}\nlocal speed: number = 16\nlocal door = Instance\nlocal tint = Color3.fromRGB(255, 0, 0)\ndo\n\tlocal hidden = 5\nend\nlocal computed = math.max(1, 2)\nlocal alias = speed\nlocal tagged = { 'a' } :: { string }\n\nscript.Expose = {\n\tList = list,\n\tSpeed = speed,\n\tDoor = door,\n\tTint = tint,\n\tHidden = hidden,\n\tComputed = computed,\n\tAlias = alias,\n\tTagged = tagged,\n}\n";
        let fields = parse(source).unwrap().unwrap();
        let keys: Vec<String> = fields.iter().map(ExposeField::key).collect();
        assert_eq!(keys, ["List/1", "List/2", "List/3", "Speed", "Door", "Tint", "Hidden", "Computed", "Alias", "Tagged"]);
        assert_eq!(fields[1].value, ExposeValue::Number(2.0));
        assert_eq!(fields[3].value, ExposeValue::Number(16.0));
        assert_eq!(fields[4].value, ExposeValue::Instance(None));
        assert_eq!(fields[5].value, ExposeValue::Color3([1.0, 0.0, 0.0], ColorStyle::Rgb));
        assert_eq!(fields[6].value, ExposeValue::Other(String::from("hidden")));
        assert_eq!(fields[7].value, ExposeValue::Other(String::from("math.max(1, 2)")));
        assert_eq!(fields[8].value, ExposeValue::Number(16.0));
        assert_eq!(fields[9].value, ExposeValue::Other(String::from("{ 'a' } :: { string }")));
        let edited = replace(source, "List/2", &ExposeValue::Number(20.0)).unwrap();
        assert!(edited.starts_with("local list = {1, 20, 3}\n"), "{edited}");
        let edited = replace(&edited, "Speed", &ExposeValue::Number(24.0)).unwrap();
        assert!(edited.contains("local speed: number = 24\n"), "{edited}");
        assert!(edited.contains("\tList = list,"), "{edited}");
    }
}
