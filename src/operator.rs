//! The RFC 6570 expression operators, as defined by uritemplate's `Operator` enum.

use crate::quote::SafeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Default,
    Reserved,
    Fragment,
    LabelWithDotPrefix,
    PathSegment,
    PathStyleParameter,
    FormStyleQuery,
    FormStyleQueryContinuation,
    ReservedEq,
    ReservedComma,
    ReservedBang,
    ReservedAt,
    ReservedPipe,
}

impl Op {
    /// `Operator.from_string` plus the `_operators` table: map an operator
    /// character to its operator. Returns `None` for characters that are not
    /// operators (in which case the expression has the default operator).
    #[inline]
    pub fn from_char(c: char) -> Option<Op> {
        Some(match c {
            '+' => Op::Reserved,
            '#' => Op::Fragment,
            '.' => Op::LabelWithDotPrefix,
            '/' => Op::PathSegment,
            ';' => Op::PathStyleParameter,
            '?' => Op::FormStyleQuery,
            '&' => Op::FormStyleQueryContinuation,
            '!' => Op::ReservedBang,
            '|' => Op::ReservedPipe,
            '@' => Op::ReservedAt,
            '=' => Op::ReservedEq,
            ',' => Op::ReservedComma,
            _ => return None,
        })
    }

    /// Look up an operator by its enum value (`""` is the default operator).
    pub fn from_value(s: &str) -> Option<Op> {
        if s.is_empty() {
            return Some(Op::Default);
        }
        let mut it = s.chars();
        let c = it.next()?;
        if it.next().is_some() {
            return None;
        }
        Op::from_char(c)
    }

    /// The enum `.value`.
    pub fn value(self) -> &'static str {
        match self {
            Op::Default => "",
            Op::Reserved => "+",
            Op::Fragment => "#",
            Op::LabelWithDotPrefix => ".",
            Op::PathSegment => "/",
            Op::PathStyleParameter => ";",
            Op::FormStyleQuery => "?",
            Op::FormStyleQueryContinuation => "&",
            Op::ReservedEq => "=",
            Op::ReservedComma => ",",
            Op::ReservedBang => "!",
            Op::ReservedAt => "@",
            Op::ReservedPipe => "|",
        }
    }

    /// `Operator.reserved_characters()`.
    pub fn reserved_characters(self) -> &'static str {
        match self {
            Op::Reserved => ":/?#[]@!$&'()*+,;=%",
            Op::Fragment => crate::quote::RESERVED_CHARS,
            _ => "",
        }
    }

    /// `reserved_characters()` as a precomputed safe set.
    #[inline]
    pub fn reserved_safe(self) -> SafeSet {
        match self {
            Op::Reserved => SafeSet::RESERVED_PCT,
            Op::Fragment => SafeSet::RESERVED,
            _ => SafeSet::EMPTY,
        }
    }

    /// `Operator.expansion_separator()`.
    #[inline]
    pub fn separator(self) -> &'static str {
        match self {
            Op::LabelWithDotPrefix => ".",
            Op::PathSegment => "/",
            Op::PathStyleParameter => ";",
            Op::FormStyleQuery | Op::FormStyleQueryContinuation => "&",
            _ => ",",
        }
    }

    /// `Operator.variable_prefix()`.
    #[inline]
    pub fn variable_prefix(self) -> &'static str {
        match self {
            Op::Reserved => "",
            other => other.value(),
        }
    }

    /// True for the operators whose `quote` keeps already-encoded values.
    #[inline]
    pub fn keeps_encoded(self) -> bool {
        matches!(self, Op::Reserved | Op::Fragment)
    }
}
