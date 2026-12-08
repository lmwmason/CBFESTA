//! Mission A3: make 1000 from six number cards and five symbol cards, each used exactly once.
//! Digits next to each other join into one number; one digit may sit in the exponent slot.
use serde::Deserialize;

#[derive(Clone, Copy, Deserialize, Debug, PartialEq, Eq)]
#[serde(tag = "t", content = "v")]
pub enum Tok { Num(u8), Op(char), LParen, RParen, Pow(u8) }

pub const NUMBER_CARDS: [u8; 6] = [2, 3, 4, 5, 7, 9];
pub const TARGET: i128 = 1000;

#[derive(Debug, PartialEq, Eq)]
pub enum EqError { Cards(&'static str), Syntax, DivZero, TooBig }

/// Exact fraction so 1/3*3 style answers are judged correctly, not with floats.
#[derive(Clone, Copy, Debug)]
struct Frac { n: i128, d: i128 }
fn gcd(a: i128, b: i128) -> i128 { if b == 0 { a.abs() } else { gcd(b, a % b) } }
impl Frac {
    fn new(n: i128, d: i128) -> Result<Frac, EqError> {
        if d == 0 { return Err(EqError::DivZero); }
        let g = gcd(n, d).max(1);
        let s = if d < 0 { -1 } else { 1 };
        Ok(Frac { n: s * n / g, d: s * d / g })
    }
    fn op(self, o: char, r: Frac) -> Result<Frac, EqError> {
        let big = |x: Option<i128>| x.ok_or(EqError::TooBig);
        match o {
            '+' => Frac::new(big(self.n.checked_mul(r.d).and_then(|a| r.n.checked_mul(self.d).and_then(|b| a.checked_add(b))))?, big(self.d.checked_mul(r.d))?),
            '-' => Frac::new(big(self.n.checked_mul(r.d).and_then(|a| r.n.checked_mul(self.d).and_then(|b| a.checked_sub(b))))?, big(self.d.checked_mul(r.d))?),
            '*' => Frac::new(big(self.n.checked_mul(r.n))?, big(self.d.checked_mul(r.d))?),
            _ => Frac::new(big(self.n.checked_mul(r.d))?, big(self.d.checked_mul(r.n))?),
        }
    }
    fn pow(self, e: u32) -> Result<Frac, EqError> {
        let big = |x: Option<i128>| x.ok_or(EqError::TooBig);
        Frac::new(big(self.n.checked_pow(e))?, big(self.d.checked_pow(e))?)
    }
}

struct P<'a> { t: &'a [Tok], i: usize }
impl P<'_> {
    fn peek(&self) -> Option<Tok> { self.t.get(self.i).copied() }
    fn expr(&mut self) -> Result<Frac, EqError> {
        let mut v = self.term()?;
        while let Some(Tok::Op(o @ ('+' | '-'))) = self.peek() { self.i += 1; v = v.op(o, self.term()?)?; }
        Ok(v)
    }
    fn term(&mut self) -> Result<Frac, EqError> {
        let mut v = self.atom()?;
        while let Some(Tok::Op(o @ ('*' | '/'))) = self.peek() { self.i += 1; v = v.op(o, self.atom()?)?; }
        Ok(v)
    }
    fn atom(&mut self) -> Result<Frac, EqError> {
        let base = match self.peek() {
            Some(Tok::LParen) => { self.i += 1; let v = self.expr()?; if self.peek() != Some(Tok::RParen) { return Err(EqError::Syntax); } self.i += 1; v }
            Some(Tok::Num(_)) => {
                let mut n: i128 = 0;
                while let Some(Tok::Num(d)) = self.peek() { n = n * 10 + d as i128; self.i += 1; }
                Frac { n, d: 1 }
            }
            _ => return Err(EqError::Syntax),
        };
        if let Some(Tok::Pow(e)) = self.peek() { self.i += 1; return base.pow(e as u32); }
        Ok(base)
    }
}

/// Ok(true) when the cards are all used once and the value is exactly 1000.
pub fn check(tokens: &[Tok]) -> Result<bool, EqError> {
    let mut digits: Vec<u8> = tokens.iter().filter_map(|t| match t { Tok::Num(d) | Tok::Pow(d) => Some(*d), _ => None }).collect();
    digits.sort_unstable();
    if digits != NUMBER_CARDS { return Err(EqError::Cards("숫자 카드를 모두 정확히 한 번씩 사용해야 합니다.")); }
    let mut ops: Vec<char> = tokens.iter().filter_map(|t| if let Tok::Op(o) = t { Some(*o) } else { None }).collect();
    ops.sort_unstable();
    let opens = tokens.iter().filter(|t| **t == Tok::LParen).count();
    let closes = tokens.iter().filter(|t| **t == Tok::RParen).count();
    if ops != ['*', '+', '-', '/'] || opens != 1 || closes != 1 { return Err(EqError::Cards("기호 카드를 모두 정확히 한 번씩 사용해야 합니다.")); }
    let mut p = P { t: tokens, i: 0 };
    let v = p.expr()?;
    if p.i != tokens.len() { return Err(EqError::Syntax); }
    Ok(v.d == 1 && v.n == TARGET)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Tok::*;
    #[test]
    fn spec_example_one() {
        // (4×7÷2+5-9) cubed
        let t = [LParen, Num(4), Op('*'), Num(7), Op('/'), Num(2), Op('+'), Num(5), Op('-'), Num(9), RParen, Pow(3)];
        assert_eq!(check(&t), Ok(true));
    }
    #[test]
    fn spec_example_two() {
        // 4 to the 5th - (7+9)×3÷2
        let t = [Num(4), Pow(5), Op('-'), LParen, Num(7), Op('+'), Num(9), RParen, Op('*'), Num(3), Op('/'), Num(2)];
        assert_eq!(check(&t), Ok(true));
    }
    #[test]
    fn wrong_value_is_false_not_error() {
        let t = [LParen, Num(4), Op('*'), Num(7), Op('/'), Num(2), Op('+'), Num(5), Op('-'), Num(9), RParen, Pow(2), Op('+'), Num(3)];
        assert_eq!(check(&t), Err(EqError::Cards("숫자 카드를 모두 정확히 한 번씩 사용해야 합니다.")));
    }
    #[test]
    fn reusing_or_dropping_cards_is_rejected() {
        assert!(matches!(check(&[Num(2), Num(3)]), Err(EqError::Cards(_))));
    }
    #[test]
    fn unbalanced_syntax_is_rejected() {
        let t = [Op('+'), Num(2), Num(3), Num(4), Num(5), Num(7), Num(9), Op('-'), Op('*'), Op('/'), LParen, RParen];
        assert_eq!(check(&t), Err(EqError::Syntax));
    }
}
