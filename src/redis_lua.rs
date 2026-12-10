use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    Word(String),
    Text(String),
    Number(String),
    Symbol(String),
}

fn tokenize(source: &str) -> Result<Vec<Token>, String> {
    if !source.is_ascii() || source.len() > 32768 {
        return Err("Lua proof requires a bounded ASCII script".into());
    }
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        let byte = bytes[i];
        i += 1;
        if byte.is_ascii_whitespace() {
            continue;
        }
        let token = if byte.is_ascii_alphabetic() || byte == b'_' {
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            Token::Word(source[start..i].to_owned())
        } else if byte.is_ascii_digit() {
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            Token::Number(source[start..i].to_owned())
        } else if matches!(byte, b'\'' | b'"') {
            while i < bytes.len() && bytes[i] != byte {
                if bytes[i] == b'\\' || bytes[i].is_ascii_control() {
                    return Err("escaped or multiline Lua strings are unsupported".into());
                }
                i += 1;
            }
            if i == bytes.len() {
                return Err("unterminated Lua literal".into());
            }
            let value = source[start + 1..i].to_owned();
            i += 1;
            Token::Text(value)
        } else if b"()[],.+-*/%<>=~;".contains(&byte) {
            if byte == b'-' && bytes.get(i) == Some(&b'-') {
                return Err("Lua comments are unsupported in the proof grammar".into());
            }
            if matches!(byte, b'<' | b'>' | b'=' | b'~') && bytes.get(i) == Some(&b'=') {
                i += 1;
            }
            Token::Symbol(source[start..i].to_owned())
        } else {
            return Err("unsupported Lua token".into());
        };
        tokens.push(token);
        if tokens.len() > 4096 {
            return Err("Lua token limit exceeded".into());
        }
    }
    Ok(tokens)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Value {
    Key(usize),
    Other,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Access {
    pub keys: BTreeSet<usize>,
    pub writes: BTreeSet<usize>,
    pub arguments: BTreeSet<usize>,
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    locals: BTreeSet<String>,
    access: Access,
}

impl Parser {
    fn at(&self, word: &str) -> bool {
        matches!(self.tokens.get(self.pos), Some(Token::Word(value) | Token::Symbol(value)) if value == word)
    }

    fn eat(&mut self, word: &str) -> bool {
        if self.at(word) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn require(&mut self, word: &str) -> Result<(), String> {
        if self.eat(word) {
            Ok(())
        } else {
            Err(format!("expected Lua {word} at token {}", self.pos))
        }
    }

    fn next(&mut self) -> Result<Token, String> {
        let token = self
            .tokens
            .get(self.pos)
            .cloned()
            .ok_or("unexpected end of Lua script")?;
        self.pos += 1;
        Ok(token)
    }

    fn index(&mut self) -> Result<usize, String> {
        self.require("[")?;
        let Token::Number(value) = self.next()? else {
            return Err("Lua indices must be positive integer literals".into());
        };
        let index: usize = value.parse().map_err(|_| "invalid Lua index")?;
        if index == 0 || index > 1024 {
            return Err("Lua index outside supported range".into());
        }
        self.require("]")?;
        Ok(index)
    }

    fn call(&mut self, depth: usize) -> Result<Value, String> {
        self.require(".")?;
        if !self.eat("call") && !self.eat("pcall") {
            return Err("only literal redis.call and redis.pcall are supported".into());
        }
        self.require("(")?;
        let Token::Text(command) = self.next()? else {
            return Err("Redis command must be a literal".into());
        };
        let mut args = Vec::new();
        while self.eat(",") {
            args.push(self.expression(0, depth + 1)?);
        }
        self.require(")")?;
        let command = command.to_ascii_uppercase();
        let (write, count) = match command.as_str() {
            "TIME" if args.is_empty() => return Ok(Value::Other),
            "GET" | "ZCARD" | "TTL" | "PTTL" if args.len() == 1 => (false, 1),
            "ZSCORE" | "HGET" if args.len() == 2 => (false, 1),
            "EXISTS" if !args.is_empty() => (false, args.len()),
            "DEL" if !args.is_empty() => (true, args.len()),
            "SET" | "ZADD" | "ZREM" | "HSET" | "HDEL" | "SADD" | "SREM" | "LPUSH" | "RPUSH"
            | "XADD" | "XDEL" | "XTRIM"
                if args.len() >= 2 =>
            {
                (true, 1)
            }
            "PEXPIRE" | "EXPIRE" | "INCRBY" | "DECRBY" | "PUBLISH" if args.len() >= 2 => (true, 1),
            "ZREMRANGEBYSCORE" if args.len() == 3 => (true, 1),
            "INCR" | "DECR" | "PERSIST" if args.len() == 1 => (true, 1),
            _ => return Err(format!("unsupported Redis command or arity {command}")),
        };
        for value in args.iter().take(count) {
            let Value::Key(index) = value else {
                return Err("Redis command key must be an exact KEYS[n] expression".into());
            };
            if write {
                self.access.writes.insert(*index);
            }
        }
        Ok(Value::Other)
    }

    fn primary(&mut self, depth: usize) -> Result<Value, String> {
        if depth > 64 {
            return Err("Lua proof nesting limit exceeded".into());
        }
        if self.eat("not") || self.eat("-") {
            self.primary(depth + 1)?;
            return Ok(Value::Other);
        }
        if self.eat("(") {
            let value = self.expression(0, depth + 1)?;
            self.require(")")?;
            return Ok(value);
        }
        let value = match self.next()? {
            Token::Text(_) | Token::Number(_) => Value::Other,
            Token::Word(word) => match word.as_str() {
                "KEYS" => {
                    let index = self.index()?;
                    self.access.keys.insert(index);
                    Value::Key(index)
                }
                "ARGV" => {
                    let index = self.index()?;
                    self.access.arguments.insert(index);
                    Value::Other
                }
                "redis" => self.call(depth + 1)?,
                "tonumber" | "type" | "math" => {
                    if word == "math" {
                        self.require(".")?;
                        self.require("floor")?;
                    }
                    self.require("(")?;
                    self.expression(0, depth + 1)?;
                    self.require(")")?;
                    Value::Other
                }
                "true" | "false" | "nil" => Value::Other,
                _ if self.locals.contains(&word) => {
                    if self.at("[") {
                        self.index()?;
                    } else if self.eat(".") {
                        self.require("err")?;
                    }
                    Value::Other
                }
                _ => return Err(format!("unresolved Lua value or callable {word}")),
            },
            _ => return Err("unsupported Lua expression".into()),
        };
        Ok(value)
    }

    fn precedence(&self) -> Option<u8> {
        let token = self.tokens.get(self.pos)?;
        let (Token::Word(operator) | Token::Symbol(operator)) = token else {
            return None;
        };
        match operator.as_str() {
            "or" => Some(1),
            "and" => Some(2),
            "==" | "~=" | "<" | ">" | "<=" | ">=" => Some(3),
            "+" | "-" => Some(4),
            "*" | "/" | "%" => Some(5),
            _ => None,
        }
    }

    fn expression(&mut self, minimum: u8, depth: usize) -> Result<Value, String> {
        let mut value = self.primary(depth)?;
        while let Some(precedence) = self.precedence() {
            if precedence < minimum {
                break;
            }
            self.pos += 1;
            self.expression(precedence + 1, depth + 1)?;
            value = Value::Other;
        }
        Ok(value)
    }

    fn block(&mut self, depth: usize) -> Result<(), String> {
        if depth > 64 {
            return Err("Lua proof nesting limit exceeded".into());
        }
        while self.pos < self.tokens.len()
            && !self.at("end")
            && !self.at("else")
            && !self.at("elseif")
        {
            if self.eat(";") {
                continue;
            }
            if self.eat("local") {
                let Token::Word(name) = self.next()? else {
                    return Err("expected Lua local identifier".into());
                };
                if matches!(
                    name.as_str(),
                    "KEYS"
                        | "ARGV"
                        | "redis"
                        | "math"
                        | "tonumber"
                        | "type"
                        | "if"
                        | "then"
                        | "end"
                        | "else"
                        | "elseif"
                        | "local"
                        | "return"
                        | "and"
                        | "or"
                        | "not"
                        | "true"
                        | "false"
                        | "nil"
                        | "function"
                        | "for"
                        | "while"
                        | "repeat"
                        | "until"
                        | "do"
                        | "break"
                        | "in"
                ) || name.starts_with('_')
                    || self.locals.contains(&name)
                {
                    return Err("reserved or shadowed Lua local".into());
                }
                self.require("=")?;
                self.expression(0, depth + 1)?;
                self.locals.insert(name);
            } else if self.eat("if") {
                self.expression(0, depth + 1)?;
                self.require("then")?;
                let outer = self.locals.clone();
                self.block(depth + 1)?;
                self.locals = outer.clone();
                while self.eat("elseif") {
                    self.expression(0, depth + 1)?;
                    self.require("then")?;
                    self.block(depth + 1)?;
                    self.locals = outer.clone();
                }
                if self.eat("else") {
                    self.block(depth + 1)?;
                }
                self.locals = outer;
                self.require("end")?;
            } else if self.eat("return") {
                self.expression(0, depth + 1)?;
            } else if self.eat("redis") {
                self.call(depth + 1)?;
            } else {
                return Err(format!("unsupported Lua statement at token {}", self.pos));
            }
        }
        Ok(())
    }
}

pub fn inspect(source: &str) -> Result<Access, String> {
    let mut parser = Parser {
        tokens: tokenize(source)?,
        pos: 0,
        locals: BTreeSet::new(),
        access: Access::default(),
    };
    if parser.tokens.is_empty() {
        return Err("empty Lua script".into());
    }
    parser.block(0)?;
    if parser.pos != parser.tokens.len() {
        return Err("unconsumed Lua source".into());
    }
    Ok(parser.access)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proves_literal_atomic_key_access_and_branches() {
        let source = "local time = redis.call('TIME') local now = tonumber(time[1]) * 1000 + math.floor(tonumber(time[2]) / 1000) if redis.call('EXISTS', KEYS[3]) == 1 then return -1 end redis.call('ZREMRANGEBYSCORE', KEYS[2], '-inf', now) local created = redis.pcall('SET', KEYS[1], ARGV[1], 'NX', 'PX', ARGV[2]) if type(created) == 'table' and created.err then redis.call('ZREM', KEYS[2], KEYS[1]) return created end return 1";
        let result = inspect(source).unwrap();
        assert_eq!(result.keys, BTreeSet::from([1, 2, 3]));
        assert_eq!(result.writes, BTreeSet::from([1, 2]));
        assert_eq!(result.arguments, BTreeSet::from([1, 2]));
        assert_eq!(
            inspect("return redis.call('DEL', KEYS[1], KEYS[2])")
                .unwrap()
                .writes,
            BTreeSet::from([1, 2])
        );
    }

    #[test]
    fn rejects_dynamic_redis_targets_and_interpreter_escapes() {
        for source in [
            "redis.call('SET', ARGV[1], 'x')",
            "redis.call('SET', 'foreign', 'x')",
            "redis.call('SET', KEYS[1] .. 'x', 'x')",
            "redis.call('SET', KEYS[1+1], 'x')",
            "KEYS[1] = 'foreign' return redis.call('DEL', KEYS[1])",
            "local redis = ARGV[1] return redis.call('DEL', KEYS[1])",
            "local f = redis.call return f('DEL', KEYS[1])",
            "return _G['redis'].call('DEL', KEYS[1])",
            "return redis.call(ARGV[1], KEYS[1])",
            "return redis.call('EVAL', ARGV[1], 0)",
            "return redis.call('FLUSHALL')",
            "return redis.call('DEL', KEYS[0])",
            "return redis.call('DEL', KEYS[1], ARGV[1])",
            "return loadstring(ARGV[1])()",
            "if true then local value = 1 end return value",
            "return redis.call('GET', KEYS[1]) end",
        ] {
            assert!(inspect(source).is_err(), "{source}");
        }
    }
}
