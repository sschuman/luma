use std::collections::VecDeque;

use crate::token::Token;

pub struct Lexer {
    source: Vec<char>,
    line_starts: Vec<usize>,
    position: usize,
    indents: Vec<usize>,
    pending: VecDeque<Token>,
    at_line_start: bool,
    paren_depth: usize,
    final_newline_emitted: bool,
    eof_queued: bool,
    last_token_position: usize,
}

impl Lexer {
    pub fn new(source: &str) -> Self {
        let source: Vec<char> = source.chars().collect();
        let mut line_starts = vec![0];
        for (position, ch) in source.iter().enumerate() {
            if *ch == '\n' {
                line_starts.push(position + 1);
            }
        }
        Self {
            source,
            line_starts,
            position: 0,
            indents: vec![0],
            pending: VecDeque::new(),
            at_line_start: true,
            paren_depth: 0,
            final_newline_emitted: false,
            eof_queued: false,
            last_token_position: 0,
        }
    }

    pub fn next_token(&mut self) -> Result<(Token, usize, usize), String> {
        if let Some(token) = self.pending.pop_front() {
            return Ok(self.token_at(token, self.last_token_position));
        }
        if self.at_line_start {
            self.prepare_line()?;
            if let Some(token) = self.pending.pop_front() {
                return Ok(self.token_at(token, self.last_token_position));
            }
        }

        loop {
            let Some(&ch) = self.source.get(self.position) else {
                self.queue_eof();
                let token = self.pending.pop_front().unwrap_or(Token::Eof);
                return Ok(self.token_at(token, self.last_token_position));
            };

            if ch == '\n' {
                let start = self.position;
                self.position += 1;
                self.at_line_start = true;
                if self.paren_depth == 0 {
                    return Ok(self.token_at(Token::Newline, start));
                }
                continue;
            }
            if ch.is_whitespace() {
                self.position += 1;
                continue;
            }
            if ch == '#' || (ch == '/' && self.peek(1) == Some('/')) {
                self.skip_to_newline();
                continue;
            }

            let start = self.position;
            let token = match ch {
                '+' => {
                    self.position += 1;
                    Ok(Token::Plus)
                }
                '-' => {
                    self.position += 1;
                    Ok(if self.matches('>') {
                        Token::Arrow
                    } else {
                        Token::Minus
                    })
                }
                '*' => {
                    self.position += 1;
                    Ok(Token::Star)
                }
                '/' => {
                    self.position += 1;
                    Ok(Token::Slash)
                }
                '(' => {
                    self.position += 1;
                    self.paren_depth += 1;
                    Ok(Token::LeftParen)
                }
                ')' => {
                    self.position += 1;
                    if self.paren_depth == 0 {
                        return Err(self.error_at(start, "unmatched ')'"));
                    }
                    self.paren_depth -= 1;
                    Ok(Token::RightParen)
                }
                ',' => {
                    self.position += 1;
                    Ok(Token::Comma)
                }
                ':' => {
                    self.position += 1;
                    Ok(Token::Colon)
                }
                '.' => {
                    self.position += 1;
                    Ok(Token::Dot)
                }
                '=' => {
                    self.position += 1;
                    Ok(if self.matches('=') {
                        Token::EqualEqual
                    } else {
                        Token::Equal
                    })
                }
                '!' => {
                    self.position += 1;
                    Ok(if self.matches('=') {
                        Token::BangEqual
                    } else {
                        Token::Bang
                    })
                }
                '<' => {
                    self.position += 1;
                    Ok(if self.matches('=') {
                        Token::LessEqual
                    } else {
                        Token::Less
                    })
                }
                '>' => {
                    self.position += 1;
                    Ok(if self.matches('=') {
                        Token::GreaterEqual
                    } else {
                        Token::Greater
                    })
                }
                '"' => self.string(),
                c if c.is_ascii_digit() => self.number(),
                c if c.is_ascii_alphabetic() || c == '_' => Ok(self.identifier()),
                _ => Err(self.error_at(start, &format!("unexpected character '{ch}'"))),
            }?;
            return Ok(self.token_at(token, start));
        }
    }

    fn prepare_line(&mut self) -> Result<(), String> {
        loop {
            let mut width = 0;
            while let Some(&ch) = self.source.get(self.position) {
                match ch {
                    ' ' if self.paren_depth == 0 => {
                        width += 1;
                        self.position += 1;
                    }
                    '\t' if self.paren_depth == 0 => {
                        return Err(self.error_at(
                            self.position,
                            "tabs are not allowed for indentation; use spaces",
                        ));
                    }
                    ' ' | '\t' => self.position += 1,
                    _ => break,
                }
            }

            if self.position >= self.source.len() {
                self.queue_eof();
                return Ok(());
            }

            if self.source[self.position] == '\n' {
                self.position += 1;
                continue;
            }
            if self.source[self.position] == '#'
                || (self.source[self.position] == '/'
                    && self.source.get(self.position + 1) == Some(&'/'))
            {
                self.skip_to_newline();
                if self.position < self.source.len() {
                    self.position += 1;
                }
                continue;
            }

            self.at_line_start = false;
            if self.paren_depth > 0 {
                return Ok(());
            }

            self.last_token_position = self.position;
            let current = *self.indents.last().unwrap();
            if width > current {
                self.indents.push(width);
                self.pending.push_back(Token::Indent);
            } else if width < current {
                while width < *self.indents.last().unwrap() {
                    self.indents.pop();
                    self.pending.push_back(Token::Dedent);
                }
                if width != *self.indents.last().unwrap() {
                    return Err(self.error_at(self.position, "inconsistent indentation"));
                }
            }
            return Ok(());
        }
    }

    fn queue_eof(&mut self) {
        self.last_token_position = self.position;
        if !self.final_newline_emitted && !self.at_line_start {
            self.final_newline_emitted = true;
            self.at_line_start = true;
            self.pending.push_back(Token::Newline);
            return;
        }
        if !self.eof_queued {
            while self.indents.len() > 1 {
                self.indents.pop();
                self.pending.push_back(Token::Dedent);
            }
            self.pending.push_back(Token::Eof);
            self.eof_queued = true;
        }
    }

    fn skip_to_newline(&mut self) {
        while self.position < self.source.len() && self.source[self.position] != '\n' {
            self.position += 1;
        }
    }

    fn peek(&self, offset: usize) -> Option<char> {
        self.source.get(self.position + offset).copied()
    }

    fn token_at(&self, token: Token, position: usize) -> (Token, usize, usize) {
        let (line, column) = self.line_column(position);
        (token, line, column)
    }

    fn error_at(&self, position: usize, message: &str) -> String {
        let (line, column) = self.line_column(position);
        format!("{line}:{column}: {message}")
    }

    fn line_column(&self, position: usize) -> (usize, usize) {
        let line_index = self.line_starts.partition_point(|start| *start <= position) - 1;
        (line_index + 1, position - self.line_starts[line_index] + 1)
    }

    fn matches(&mut self, expected: char) -> bool {
        if self.peek(0) == Some(expected) {
            self.position += 1;
            true
        } else {
            false
        }
    }

    fn number(&mut self) -> Result<Token, String> {
        let start = self.position;
        while self.peek(0).is_some_and(|c| c.is_ascii_digit()) {
            self.position += 1;
        }
        if self.peek(0) == Some('.') {
            self.position += 1;
            while self.peek(0).is_some_and(|c| c.is_ascii_digit()) {
                self.position += 1;
            }
        }
        let text: String = self.source[start..self.position].iter().collect();
        let value = text
            .parse()
            .map_err(|_| self.error_at(start, "invalid number"))?;
        Ok(Token::Number(value))
    }

    fn string(&mut self) -> Result<Token, String> {
        self.position += 1;
        let mut value = String::new();
        while let Some(&ch) = self.source.get(self.position) {
            self.position += 1;
            match ch {
                '"' => return Ok(Token::String(value)),
                '\\' => {
                    let Some(escaped) = self.source.get(self.position).copied() else {
                        return Err(self.error_at(self.position, "unterminated escape sequence"));
                    };
                    self.position += 1;
                    value.push(match escaped {
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        '"' => '"',
                        '\\' => '\\',
                        _ => {
                            return Err(self.error_at(self.position - 1, "unknown escape sequence"));
                        }
                    });
                }
                '\n' => {
                    return Err(self.error_at(self.position - 1, "newline in string literal"));
                }
                _ => value.push(ch),
            }
        }
        Err(self.error_at(self.position, "unterminated string"))
    }

    fn identifier(&mut self) -> Token {
        let start = self.position;
        while self
            .peek(0)
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            self.position += 1;
        }
        let text: String = self.source[start..self.position].iter().collect();
        match text.as_str() {
            "let" => Token::Let,
            "fn" | "def" => Token::Fn,
            "import" => Token::Import,
            "from" => Token::From,
            "if" => Token::If,
            "elif" => Token::Elif,
            "else" => Token::Else,
            "while" => Token::While,
            "return" => Token::Return,
            "print" => Token::Print,
            "true" | "True" => Token::True,
            "false" | "False" => Token::False,
            "not" => Token::Bang,
            _ => Token::Identifier(text),
        }
    }
}
