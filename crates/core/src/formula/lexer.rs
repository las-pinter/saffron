//! The formula lexer: one token at a time, with positions for errors.

use std::str::FromStr;

use rust_decimal::Decimal;

use super::error::{FormulaError, Result};

/// What a token is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TokenKind {
    /// A number literal.
    Number(Decimal),
    /// A text literal.
    Text(String),
    /// A field or function name.
    Ident(String),
    /// `+`
    Plus,
    /// `-`
    Minus,
    /// `*`
    Star,
    /// `/`
    Slash,
    /// `%`
    Percent,
    /// `==`
    Equal,
    /// `!=`
    NotEqual,
    /// `<`
    Less,
    /// `<=`
    LessEqual,
    /// `>`
    Greater,
    /// `>=`
    GreaterEqual,
    /// `(`
    LParen,
    /// `)`
    RParen,
    /// `,`
    Comma,
    /// `and`
    And,
    /// `or`
    Or,
    /// `not`
    Not,
    /// `if`
    If,
    /// `true`
    True,
    /// `false`
    False,
    /// The end of the text.
    Eof,
}

impl TokenKind {
    /// The phrase an error uses for this token.
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Self::Number(_) => "a number",
            Self::Text(_) => "a text",
            Self::Ident(_) => "a name",
            Self::Plus => "`+`",
            Self::Minus => "`-`",
            Self::Star => "`*`",
            Self::Slash => "`/`",
            Self::Percent => "`%`",
            Self::Equal => "`==`",
            Self::NotEqual => "`!=`",
            Self::Less => "`<`",
            Self::LessEqual => "`<=`",
            Self::Greater => "`>`",
            Self::GreaterEqual => "`>=`",
            Self::LParen => "`(`",
            Self::RParen => "`)`",
            Self::Comma => "`,`",
            Self::And => "`and`",
            Self::Or => "`or`",
            Self::Not => "`not`",
            Self::If => "`if`",
            Self::True => "`true`",
            Self::False => "`false`",
            Self::Eof => "the end",
        }
    }
}

/// One token and where it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Token {
    /// What it is.
    pub(crate) kind: TokenKind,
    /// The byte it starts at.
    pub(crate) at: usize,
}

/// Splits `input` into tokens, ending with [`TokenKind::Eof`].
pub(crate) fn lex(input: &str) -> Result<Vec<Token>> {
    let chars: Vec<(usize, char)> = input.char_indices().collect();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        let (at, ch) = chars[index];
        if ch.is_whitespace() {
            index += 1;
            continue;
        }
        if let Some(result) = operator(&chars, index) {
            let (kind, next) = result?;
            tokens.push(Token { kind, at });
            index = next;
            continue;
        }
        match ch {
            '0'..='9' => {
                let (token, next) = number(&chars, index, input)?;
                tokens.push(token);
                index = next;
            }
            '"' => {
                let (token, next) = text(&chars, index)?;
                tokens.push(token);
                index = next;
            }
            'a'..='z' | 'A'..='Z' | '_' => {
                let (token, next) = identifier(&chars, index, input)?;
                tokens.push(token);
                index = next;
            }
            _ => return Err(FormulaError::UnexpectedChar { found: ch, at }),
        }
    }
    tokens.push(Token {
        kind: TokenKind::Eof,
        at: input.len(),
    });
    Ok(tokens)
}

fn operator(chars: &[(usize, char)], index: usize) -> Option<Result<(TokenKind, usize)>> {
    let at = chars[index].0;
    let kind = match chars[index].1 {
        '+' => TokenKind::Plus,
        '-' => TokenKind::Minus,
        '*' => TokenKind::Star,
        '/' => TokenKind::Slash,
        '%' => TokenKind::Percent,
        '(' => TokenKind::LParen,
        ')' => TokenKind::RParen,
        ',' => TokenKind::Comma,
        '=' => {
            return Some(if matches!(next_char(chars, index), Some(('=', _))) {
                Ok((TokenKind::Equal, index + 2))
            } else {
                Err(FormulaError::UnexpectedChar { found: '=', at })
            });
        }
        '!' => {
            return Some(if matches!(next_char(chars, index), Some(('=', _))) {
                Ok((TokenKind::NotEqual, index + 2))
            } else {
                Err(FormulaError::UnexpectedChar { found: '!', at })
            });
        }
        '<' => {
            return Some(if matches!(next_char(chars, index), Some(('=', _))) {
                Ok((TokenKind::LessEqual, index + 2))
            } else {
                Ok((TokenKind::Less, index + 1))
            });
        }
        '>' => {
            return Some(if matches!(next_char(chars, index), Some(('=', _))) {
                Ok((TokenKind::GreaterEqual, index + 2))
            } else {
                Ok((TokenKind::Greater, index + 1))
            });
        }
        _ => return None,
    };
    Some(Ok((kind, index + 1)))
}

fn next_char(chars: &[(usize, char)], index: usize) -> Option<(char, usize)> {
    chars.get(index + 1).map(|(at, ch)| (*ch, *at))
}

fn end_offset(chars: &[(usize, char)], end: usize) -> usize {
    chars.get(end).map_or_else(
        || chars.last().map_or(0, |(at, ch)| at + ch.len_utf8()),
        |(at, _)| *at,
    )
}

fn number(chars: &[(usize, char)], start: usize, input: &str) -> Result<(Token, usize)> {
    let mut index = start;
    while chars.get(index).is_some_and(|(_, ch)| ch.is_ascii_digit()) {
        index += 1;
    }
    if chars.get(index).is_some_and(|(_, ch)| *ch == '.')
        && chars
            .get(index + 1)
            .is_some_and(|(_, ch)| ch.is_ascii_digit())
    {
        index += 1;
        while chars.get(index).is_some_and(|(_, ch)| ch.is_ascii_digit()) {
            index += 1;
        }
    }
    let end = end_offset(chars, index);
    let text = &input[chars[start].0..end];
    let value = Decimal::from_str(text).map_err(|_| FormulaError::InvalidNumber {
        text: text.to_owned(),
        at: chars[start].0,
    })?;
    Ok((
        Token {
            kind: TokenKind::Number(value),
            at: chars[start].0,
        },
        index,
    ))
}

fn text(chars: &[(usize, char)], start: usize) -> Result<(Token, usize)> {
    let mut index = start + 1;
    let mut value = String::new();
    while let Some((at, ch)) = chars.get(index).copied() {
        match ch {
            '"' => {
                return Ok((
                    Token {
                        kind: TokenKind::Text(value),
                        at: chars[start].0,
                    },
                    index + 1,
                ));
            }
            '\\' => {
                let Some((escaped, _)) = next_char(chars, index) else {
                    return Err(FormulaError::UnterminatedText { at: chars[start].0 });
                };
                match escaped {
                    '"' => value.push('"'),
                    '\\' => value.push('\\'),
                    _ => {
                        return Err(FormulaError::InvalidEscape { found: escaped, at });
                    }
                }
                index += 2;
            }
            _ => {
                value.push(ch);
                index += 1;
            }
        }
    }
    Err(FormulaError::UnterminatedText { at: chars[start].0 })
}

fn identifier(chars: &[(usize, char)], start: usize, input: &str) -> Result<(Token, usize)> {
    let mut index = start;
    while chars
        .get(index)
        .is_some_and(|(_, ch)| ch.is_ascii_alphanumeric() || *ch == '_' || *ch == '.')
    {
        index += 1;
    }
    let end = end_offset(chars, index);
    let text = &input[chars[start].0..end];
    if text.ends_with('.') || text.contains("..") {
        return Err(FormulaError::InvalidIdentifier {
            text: text.to_owned(),
            at: chars[start].0,
        });
    }
    let kind = match text {
        "and" => TokenKind::And,
        "or" => TokenKind::Or,
        "not" => TokenKind::Not,
        "if" => TokenKind::If,
        "true" => TokenKind::True,
        "false" => TokenKind::False,
        _ => TokenKind::Ident(text.to_owned()),
    };
    Ok((
        Token {
            kind,
            at: chars[start].0,
        },
        index,
    ))
}
