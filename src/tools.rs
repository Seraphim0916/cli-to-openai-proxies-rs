use serde_json::{Value, json};

const OPEN: &str = "<tool_call>";
const CLOSE: &str = "</tool_call>";

#[derive(Debug)]
pub enum Part {
    Text(String),
    Call(Value),
}

#[derive(Default)]
pub struct Parser {
    buffer: Vec<u8>,
    inside: bool,
    calls: usize,
}

impl Parser {
    // Retain only a possible tag prefix and any incomplete UTF-8 character.
    pub fn feed(&mut self, bytes: &[u8], eof: bool) -> Result<Vec<Part>, &'static str> {
        self.buffer.extend_from_slice(bytes);
        let mut parts = vec![];
        loop {
            let s = match std::str::from_utf8(&self.buffer) {
                Ok(s) => s,
                Err(e) if !eof && e.error_len().is_none() => {
                    std::str::from_utf8(&self.buffer[..e.valid_up_to()]).unwrap()
                }
                Err(_) => return Err("invalid UTF-8"),
            };
            let tag = if self.inside { CLOSE } else { OPEN };
            if let Some(i) = s.find(tag) {
                let prefix = &s[..i];
                if self.inside {
                    if let Some(call) = call(prefix, self.calls) {
                        self.calls += 1;
                        parts.push(Part::Call(call));
                    } else {
                        parts.push(Part::Text(format!("{OPEN}{prefix}{CLOSE}")))
                    }
                } else if i > 0 {
                    parts.push(Part::Text(prefix.into()))
                }
                self.inside = !self.inside;
                self.buffer.drain(..i + tag.len());
            } else {
                if eof && self.inside {
                    parts.push(Part::Text(format!("{OPEN}{s}")));
                    self.buffer.clear();
                } else if !self.inside {
                    let keep = if eof {
                        0
                    } else {
                        (1..tag.len())
                            .rev()
                            .find(|&i| s.ends_with(&tag[..i]))
                            .unwrap_or(0)
                    };
                    let n = s.len() - keep;
                    if n > 0 {
                        parts.push(Part::Text(s[..n].into()));
                        self.buffer.drain(..n);
                    }
                }
                break;
            }
        }
        Ok(parts)
    }
}
fn call(xml: &str, index: usize) -> Option<Value> {
    let input: Value = serde_json::from_str(xml).ok()?;
    let f = input.get("function").unwrap_or(&input);
    let name = f.get("name")?.as_str().filter(|s| !s.is_empty())?;
    let mut args = f.get("arguments")?.clone();
    if let Some(s) = args.as_str() {
        args = serde_json::from_str(s).ok()?;
    }
    args.as_object()?;
    Some(
        json!({"index":index,"id":format!("call_{index}"),"type":"function","function":{"name":name,"arguments":args.to_string()}}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn byte_boundaries_and_invalid_markup() {
        let text = "🐳<tool_call>bad</tool_call><tool_call>{\"name\":\"a\",\"arguments\":{}}</tool_call><tool_call>partial";
        let mut p = Parser::default();
        let mut plain = String::new();
        let mut names = vec![];
        for (i, byte) in text.as_bytes().iter().enumerate() {
            for part in p.feed(&[*byte], i + 1 == text.len()).unwrap() {
                match part {
                    Part::Text(s) => plain.push_str(&s),
                    Part::Call(c) => names.push(c["function"]["name"].clone()),
                }
            }
        }
        assert_eq!(plain, "🐳<tool_call>bad</tool_call><tool_call>partial");
        assert_eq!(names, vec!["a"]);
    }
}
