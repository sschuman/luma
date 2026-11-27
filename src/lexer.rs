use std::collections::VecDeque;

use crate::token::Token;

pub struct Lexer {
    source: Vec<char>,
    position: usize,
    indents: Vec<usize>,
    pending: VecDeque<Token>,
    at_line_start: bool,
    paren_depth: usize,
    final_newline_emitted: bool,
    eof_queued: bool,
}

impl Lexer {
    pub fn new(source: &str) -> Self {
        Self {
            source: source.chars().collect(),
            position: 0,
            indents: vec![0],
            pending: VecDeque::new(),
            at_line_start: true,
            paren_depth: 0,
            final_newline_emitted: false,
            eof_queued: false,
        }
    }

    pub fn next_token(&mut self) -> Result<Token, String> {
        if let Some(token) = self.pending.pop_front() {
            return Ok(token);
        }
        if self.at_line_start {
            self.prepare_line()?;
            if let Some(token) = self.pending.pop_front() {
                return Ok(token);
            }
        }

        loop {
            let Some(&ch) = self.source.get(self.position) else {
                self.queue_eof();
                return Ok(self.pending.pop_front().unwrap_or(Token::Eof));
            };

            if ch == '\n' {
                self.position += 1;
                self.at_line_start = true;
                if self.paren_depth == 0 {
                    return Ok(Token::Newline);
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

            return match ch {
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
                        return Err("unmatched ')'".to_string());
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
                _ => Err(format!("unexpected character '{ch}'")),
            };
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
                        return Err("tabs are not allowed for indentation; use spaces".to_string());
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
                    return Err("inconsistent indentation".to_string());
                }
            }
            return Ok(());
        }
    }

    fn queue_eof(&mut self) {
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
        Ok(Token::Number(text.parse().map_err(|_| "invalid number")?))
    }

    fn string(&mut self) -> Result<Token, String> {
        self.position += 1;
        let mut value = String::new();
        while let Some(&ch) = self.source.get(self.position) {
            self.position += 1;
            match ch {
                '"' => return Ok(Token::String(value)),
                '\\' => {
                    let escaped = self
                        .source
                        .get(self.position)
                        .copied()
                        .ok_or_else(|| "unterminated escape sequence".to_string())?;
                    self.position += 1;
                    value.push(match escaped {
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        '"' => '"',
                        '\\' => '\\',
                        other => other,
                    });
                }
                _ => value.push(ch),
            }
        }
        Err("unterminated string".to_string())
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
