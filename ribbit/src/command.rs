// Handling for commands typed at the shell prompt.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

// What a value must be
pub enum Kind {
    Int64,
    Text,
}

// How an argument is given.
#[derive(Copy, Clone, PartialEq)]
enum Shape {
    Positional,             // a token in its place
    Rest,                   // the token in place and every token after it
    Flag(&'static str),     // -r or --recursive - on or off
    Option,                 // --ms 200 or --ms=200 with a default
}

// A single argument taken by a command.
pub struct Arg {
    name: &'static str,
    shape: Shape,
    kind: Kind,
    about: &'static str,
    default: Option<&'static str>,
}

impl Arg {
    // A word in place. Must be provided unless its given a default.
    pub const fn positional(name: &'static str, kind: Kind, about: &'static str) -> Arg {
        Arg { name, shape: Shape::Positional, kind, about, default: None }
    }

    // All words from this location onward.
    pub const fn rest(name: &'static str, about: &'static str) -> Arg {
        Arg { name, shape: Shape::Rest, kind: Kind::Text, about, default: None }
    }

    // A switch - off unless explicitly included.
    pub const fn flag(name: &'static str, short: &'static str, about: &'static str) -> Arg {
        Arg { name, shape: Shape::Flag(short), kind:Kind::Text, about, default: None }
    }

    // An optional value. Must have a default.
    pub const fn option(name: &'static str, kind: Kind, about: &'static str) -> Arg {
        Arg { name, shape: Shape::Option, kind, about, default: None }
    }

    // A value to use when an argument isn't given.
    pub const fn default(self, value: &'static str) -> Arg {
        Arg { default: Some(value), ..self }
    }

    fn in_place(&self) -> bool {
        matches!(self.shape, Shape::Positional | Shape::Rest)
    }
}

// The full set of values provided by a line after parse().
pub struct Values(Vec<(&'static str, Value)>);

enum Value {
    Int64(i64),
    Text(String),
    Flag(bool),
    Rest(Vec<String>),
}

impl Values {
    pub fn int(&self, name: &str) -> i64 {
        match self.get(name) {
            Value::Int64(number) => *number,
            _ => panic!("{} is not an int parameter", name)
        }
    }

    pub fn text(&self, name: &str) -> &str {
        match self.get(name) {
            Value::Text(text) => text,
            _ => panic!("{} is not an string parameter", name)
        }
    }

    pub fn flag(&self, name: &str) -> bool {
        match self.get(name) {
            Value::Flag(on) => *on,
            _ => panic!("{} is not a flag parameter", name)
        }
    }

    pub fn rest(&self, name: &str) -> &[String] {
        match self.get(name) {
            Value::Rest(words) => words,
            _ => panic!("{} is not the rest of the command", name)
        }
    }

    fn get(&self, name: &str) -> &Value {
        let found = self.0.iter().find(|(known, _)| *known == name);
        &found.unwrap_or_else(|| panic!("no argument is named {}", name)).1
    }

    fn set(&mut self, name: &'static str, value: Value) {
        self.0.retain(|(known, _)| *known != name);
        self.0.push((name, value));
    }
}

// Splits a line into words and spaces.
pub fn split(line: &str) -> Result<Vec<String>, &'static str> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            },
            '\\' if quoted && chars.next_if_eq(&'"').is_some() => word.push('"'),
            c if c.is_whitespace() && !quoted => {
                if started {
                    words.push(core::mem::take(&mut word));
                    started = false;
                }
            },
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    if quoted {
        return Err("missing a closing \"");
    }
    if started {
        words.push(word)
    }
    Ok(words)
}

// Checks the `words` tokens that come after the argument's name against `args`.
pub fn parse(args: &[Arg], words: &[String]) -> Result<Values, String> {
    let mut values = Values(Vec::new());
    let mut places = args.iter().filter(|arg| arg.in_place());
    let mut words = words.iter();
    while let Some(word) = words.next() {
        if let Some(long) = word.strip_prefix("--") {
            let (name, given) = match long.split_once('=') {
                Some((name, value)) => (name, Some(value)),
                None => (long, None),
            };
            let arg = args.iter().find(|arg| !arg.in_place() && arg.name == name);
            let arg = arg.ok_or_else(|| format!("no option --{} exists", name))?;
            if let Shape::Flag(_) = arg.shape {
                if given.is_some() {
                    return Err(format!("--{} does not take a value", name));
                }
                values.set(arg.name, Value::Flag(true));
            } else {
                let text = given.or_else(|| words.next().map(String::as_str));
                let text = text.ok_or_else(|| format!("--{} requires a value", name))?;
                values.set(arg.name, value(arg, text)?);
            }
        } else if let Some(short) = word.strip_prefix('-').filter(|short| !short.is_empty()) {
            let arg = args.iter().find(|arg| matches!(arg.shape, Shape::Flag(letter) if letter == short));
            let arg = arg.ok_or_else(|| format!("no option -{} exists", short))?;
            values.set(arg.name, Value::Flag(true));
        } else {
            let arg = places.next().ok_or_else(|| format!("unexpected '{}'", word))?;
            if arg.shape == Shape::Rest {
                let mut rest = Vec::from([word.clone()]);
                rest.extend(words.by_ref().cloned());
                values.set(arg.name, Value::Rest(rest));
            } else {
                values.set(arg.name, value(arg, word)?);
            }
        }
    }
    // Any arguments *not* given are set to their defaults.
    for arg in args {
        if values.0.iter().any(|(known, _)| *known == arg.name) {
            continue;
        }
        let missing = match (arg.shape, arg.default) {
            (Shape::Flag(_), _) => Value::Flag(false),
            (Shape::Rest, _) => Value::Rest(Vec::new()),
            (_, Some(default)) => value(arg, default)?,
            (Shape::Positional, None) => return Err(format!("missing <{}>", arg.name)),
            (Shape::Option, None) => continue,
        };
        values.set(arg.name, missing);
    }
    Ok(values)
}

// `text` as a value of the type required by `arg`.
fn value(arg: &Arg, text: &str) -> Result<Value, String> {
    match arg.kind {
        Kind::Text => Ok(Value::Text(String::from(text))),
        Kind::Int64 => text.parse().map(Value::Int64).map_err(|_| format!("'{}' is not a number", text)),
    }
}

// A one-liner denoting a command's usage. e.g. "usage: rm [-r] <path>"
pub fn usage(name: &str, args: &[Arg]) -> String {
    let mut text = format!("usage: {}", name);
    for arg in args {
        let form = match (arg.shape, arg.default) {
            (Shape::Flag(short), _) => format!("[-{}]", short),
            (Shape::Option, _) => format!("[--{} <{}>]", arg.name, arg.name),
            (Shape::Rest, _) => format!("[{}...]", arg.name),
            (Shape::Positional, Some(_)) => format!("[{}]", arg.name),
            (Shape::Positional, None) => format!("<{}>", arg.name),
        };
        text.push(' ');
        text.push_str(&form);
    }
    text
}

// The description given by using `help <command>`.
// Shows the usage, an explanation of the command's effect, and descriptions of each argument.
pub fn explain(name: &str, about: &str, args: &[Arg]) -> String {
    let mut text = format!("{}\n{}\n", usage(name, args), about);
    for arg in args {
        let form = match arg.shape {
            Shape::Flag(short) => format!("-{}, --{}", short, arg.name),
            Shape::Option => format!("--{} <{}>", arg.name, arg.name),
            Shape::Rest => format!("{}...", arg.name),
            Shape::Positional => String::from(arg.name),
        };
        let default = match arg.default {
            Some(value) if !value.is_empty() => format!(" (default {})", value),
            _ => String::new(),
        };
        text.push_str(&format!("  {:<16} {}{}\n", form, arg.about, default));
    }
    text
}
