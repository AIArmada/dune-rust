#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Select,
    Insert,
    Update,
    Delete,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Query {
    pub table: String,
    pub operation: Operation,
}

fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.as_bytes()[0].is_ascii_alphabetic()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn tokenize(sql: &str) -> Result<Vec<String>, String> {
    let mut tokens = Vec::new();
    let mut rest = sql;
    while !rest.is_empty() {
        let first = rest.as_bytes()[0];
        if first.is_ascii_whitespace() {
            rest = &rest[1..];
            continue;
        }
        let count = if first == b'{' {
            let end = rest.find('}').ok_or("unclosed SQL binding")?;
            let capture = &rest[1..end];
            if !capture.split('.').all(identifier) {
                return Err("only simple variable or field bindings are supported".into());
            }
            tokens.push("?".into());
            rest = &rest[end + 1..];
            continue;
        } else if first.is_ascii_alphabetic() || first == b'_' {
            rest.bytes()
                .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
                .count()
        } else if first.is_ascii_digit() {
            rest.bytes().take_while(u8::is_ascii_digit).count()
        } else if rest.starts_with("<=")
            || rest.starts_with(">=")
            || rest.starts_with("<>")
            || rest.starts_with("!=")
        {
            2
        } else if b"(),*=<>".contains(&first) {
            1
        } else {
            return Err("unsupported SQL token; use literal identifiers and bound values".into());
        };
        tokens.push(rest[..count].to_ascii_lowercase());
        rest = &rest[count..];
    }
    Ok(tokens)
}

struct Parser {
    tokens: Vec<String>,
    position: usize,
}

impl Parser {
    fn take(&mut self, token: &str) -> bool {
        if self
            .tokens
            .get(self.position)
            .is_some_and(|value| value == token)
        {
            self.position += 1;
            true
        } else {
            false
        }
    }

    fn require(&mut self, token: &str) -> Result<(), String> {
        if self.take(token) {
            Ok(())
        } else {
            Err(format!("expected {token}"))
        }
    }

    fn next(&mut self) -> Result<String, String> {
        let value = self
            .tokens
            .get(self.position)
            .ok_or("unexpected end of SQL")?
            .clone();
        self.position += 1;
        Ok(value)
    }

    fn ident(&mut self) -> Result<String, String> {
        let value = self.next()?;
        if !identifier(&value)
            || matches!(
                value.as_str(),
                "select"
                    | "insert"
                    | "update"
                    | "delete"
                    | "from"
                    | "into"
                    | "values"
                    | "set"
                    | "where"
                    | "and"
                    | "or"
                    | "null"
                    | "true"
                    | "false"
                    | "returning"
                    | "limit"
                    | "with"
                    | "as"
                    | "is"
            )
        {
            return Err(format!("invalid literal SQL identifier {value}"));
        }
        Ok(value)
    }

    fn value(&mut self) -> Result<(), String> {
        let value = self.next()?;
        if matches!(value.as_str(), "?" | "null" | "true" | "false")
            || value.bytes().all(|byte| byte.is_ascii_digit())
        {
            Ok(())
        } else {
            Err("SQL values must be bound or simple numeric/boolean/null constants".into())
        }
    }

    fn columns(&mut self) -> Result<(), String> {
        self.ident()?;
        while self.take(",") {
            self.ident()?;
        }
        Ok(())
    }

    fn condition(&mut self) -> Result<(), String> {
        self.ident()?;
        if self.take("is") {
            self.take("not");
            self.require("null")?;
        } else {
            let operator = self.next()?;
            if !matches!(
                operator.as_str(),
                "=" | "<>" | "!=" | "<" | ">" | "<=" | ">="
            ) {
                return Err("unsupported comparison operator".into());
            }
            self.value()?;
        }
        Ok(())
    }

    fn where_clause(&mut self) -> Result<(), String> {
        if self.take("where") {
            self.condition()?;
            while self.take("and") || self.take("or") {
                self.condition()?;
            }
        }
        Ok(())
    }

    fn assignments(&mut self) -> Result<(), String> {
        loop {
            self.ident()?;
            self.require("=")?;
            self.value()?;
            if !self.take(",") {
                return Ok(());
            }
        }
    }

    fn values(&mut self) -> Result<(), String> {
        self.require("(")?;
        self.value()?;
        while self.take(",") {
            self.value()?;
        }
        self.require(")")
    }

    fn returning(&mut self) -> Result<(), String> {
        if self.take("returning") && !self.take("*") {
            self.columns()?;
        }
        Ok(())
    }
}

pub fn parse(sql: &str) -> Result<Query, String> {
    let mut parser = Parser {
        tokens: tokenize(sql)?,
        position: 0,
    };
    let operation = match parser.next()?.as_str() {
        "select" => Operation::Select,
        "insert" => Operation::Insert,
        "update" => Operation::Update,
        "delete" => Operation::Delete,
        _ => {
            return Err(
                "unsupported SQL statement; schema changes belong in native migrations".into(),
            );
        }
    };
    let table = match operation {
        Operation::Select => {
            if !parser.take("*") {
                parser.columns()?;
            }
            parser.require("from")?;
            let table = parser.ident()?;
            parser.where_clause()?;
            if parser.take("limit") {
                parser.value()?;
            }
            table
        }
        Operation::Insert => {
            parser.require("into")?;
            let table = parser.ident()?;
            parser.require("(")?;
            parser.columns()?;
            parser.require(")")?;
            parser.require("values")?;
            parser.values()?;
            while parser.take(",") {
                parser.values()?;
            }
            parser.returning()?;
            table
        }
        Operation::Update => {
            let table = parser.ident()?;
            parser.require("set")?;
            parser.assignments()?;
            parser.where_clause()?;
            parser.returning()?;
            table
        }
        Operation::Delete => {
            parser.require("from")?;
            let table = parser.ident()?;
            parser.where_clause()?;
            parser.returning()?;
            table
        }
    };
    if parser.position != parser.tokens.len() {
        return Err("unexpected trailing SQL tokens or unsupported SQL clause".into());
    }
    Ok(Query { table, operation })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_parameterized_single_table_statements() {
        assert_eq!(
            parse("SELECT id, name FROM users WHERE id = {input.id}").unwrap(),
            Query {
                table: "users".into(),
                operation: Operation::Select
            }
        );
        assert_eq!(
            parse("INSERT INTO invoices (id, total) VALUES ({id}, {total}) RETURNING id")
                .unwrap()
                .operation,
            Operation::Insert
        );
        assert_eq!(
            parse("UPDATE invoices SET total = {total} WHERE id = {id}")
                .unwrap()
                .operation,
            Operation::Update
        );
        assert_eq!(
            parse("DELETE FROM invoices WHERE id = {id}")
                .unwrap()
                .operation,
            Operation::Delete
        );
    }

    #[test]
    fn rejects_stacked_statements_ctes_functions_ddl_and_dynamic_identifiers() {
        for sql in [
            "SELECT id FROM invoices; DELETE FROM users",
            "WITH changed AS (DELETE FROM users RETURNING id) SELECT id FROM changed",
            "SELECT pg_advisory_lock(1) FROM invoices",
            "SELECT nextval('id') FROM invoices",
            "SELECT id INTO other FROM invoices",
            "DROP TABLE invoices",
            "UPDATE {table} SET total = {total}",
            "UPDATE public.invoices SET total = {total}",
            "UPDATE invoices SET total = other.total FROM other",
            "SELECT id FROM invoices /* hidden */",
        ] {
            assert!(parse(sql).is_err(), "{sql}");
        }
    }
}
