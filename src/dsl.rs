//! Native recitation DSL. Parsing is separate from resolution against a live Wird.
//! No Quran numbering or playback boundary is guessed by the parser.
use std::collections::BTreeMap;
pub const MAX_REPEATS: u32 = 10;
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Unit {
    Ayah,
    Page,
    Rub,
    Hizb,
    Juz,
    Surah,
}
impl Unit {
    fn read(s: &str) -> Option<Self> {
        Some(match s {
            "ayah" | "a" => Self::Ayah,
            "page" | "p" => Self::Page,
            "rub" | "r" => Self::Rub,
            "hizb" | "h" => Self::Hizb,
            "juz" | "j" => Self::Juz,
            "surah" | "s" => Self::Surah,
            _ => return None,
        })
    }
    fn size(self) -> u8 {
        match self {
            Self::Ayah => 0,
            Self::Page => 1,
            Self::Rub => 2,
            Self::Hizb => 3,
            Self::Juz => 4,
            Self::Surah => 1,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub unit: Unit,
    pub from: Option<u32>,
    pub to: Option<u32>,
    pub each: bool,
    pub all: bool,
    pub relative: bool,
    pub container: Option<(Unit, u32, u32)>,
    pub in_wird: bool,
    pub clip: bool,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Endpoint {
    pub unit: Unit,
    pub index: u32,
    pub ayah: Option<u32>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseKind {
    Reply,
    Between,
}
#[derive(Debug, Clone, PartialEq)]
pub enum Statement {
    Ignored,
    UseGlobal,
    Bounds {
        start: Endpoint,
        end: Endpoint,
    },
    Start(Endpoint),
    End(Endpoint),
    AutoRepeatAyah {
        cap: u32,
    },
    Repeat {
        target: Target,
        times: u32,
        speed: Option<f64>,
        reply_ms: Option<u32>,
        between_ms: Option<u32>,
    },
    Pause {
        kind: PauseKind,
        target: Target,
        milliseconds: u32,
    },
    Speed {
        target: Option<Target>,
        value: f64,
    },
    Block {
        target: Target,
        body: Vec<Located>,
        times: u32,
        reply_ms: u32,
        between_ms: u32,
    },
}
#[derive(Debug, Clone, PartialEq)]
pub struct Located {
    pub line: usize,
    pub statement: Statement,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub column: usize,
    pub code: &'static str,
    pub message: String,
}
impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "[{}] {}:{} — {}",
            self.code, self.line, self.column, self.message
        )
    }
}
fn err(line: usize, column: usize, code: &'static str, message: impl Into<String>) -> ParseError {
    ParseError {
        line,
        column,
        code,
        message: message.into(),
    }
}
#[derive(Clone, Debug)]
struct Token {
    value: String,
    column: usize,
}
fn lex(raw: &str, line: usize) -> Result<Vec<Token>, ParseError> {
    let source = raw.split("//").next().unwrap_or("");
    let chars: Vec<char> = source.chars().collect();
    let mut result = vec![];
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        let c = chars[i];
        let mut s = String::new();
        if c == '→' {
            s.push_str("->");
            i += 1
        } else if c == '-' && chars.get(i + 1) == Some(&'>') {
            s.push_str("->");
            i += 2
        } else if c == '.' && chars.get(i + 1) == Some(&'.') {
            s.push_str("..");
            i += 2;
            if chars.get(i) == Some(&'.') {
                i += 1
            }
        } else if "{}=;*%".contains(c) {
            s.push(c);
            i += 1
        } else {
            while i < chars.len()
                && !chars[i].is_whitespace()
                && !"{}=;*%".contains(chars[i])
                && !(chars[i] == '.' && chars.get(i + 1) == Some(&'.'))
                && !(chars[i] == '-' && chars.get(i + 1) == Some(&'>'))
            {
                s.push(chars[i]);
                i += 1
            }
            if s.is_empty() {
                return Err(err(line, start + 1, "SYN02", "Unexpected character"));
            }
        }
        result.push(Token {
            value: s.to_ascii_lowercase(),
            column: start + 1,
        });
    }
    if result.last().map(|t| t.value.as_str()) == Some(";") {
        result.pop();
    }
    if let Some(t) = result.iter().find(|t| t.value == ";") {
        return Err(err(line, t.column, "SYN02", "One statement per line"));
    }
    Ok(result)
}
struct Cursor<'a> {
    tokens: &'a [Token],
    i: usize,
    line: usize,
}
impl<'a> Cursor<'a> {
    fn new(tokens: &'a [Token], line: usize) -> Self {
        Self { tokens, i: 0, line }
    }
    fn peek(&self) -> &str {
        self.tokens
            .get(self.i)
            .map(|t| t.value.as_str())
            .unwrap_or("")
    }
    fn col(&self) -> usize {
        self.tokens
            .get(self.i)
            .map(|t| t.column)
            .unwrap_or_else(|| {
                self.tokens
                    .last()
                    .map(|t| t.column + t.value.len())
                    .unwrap_or(1)
            })
    }
    fn error(&self, code: &'static str, msg: &str) -> ParseError {
        err(self.line, self.col(), code, msg)
    }
    fn eat(&mut self, s: &str) -> bool {
        if self.peek() == s {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn need(&mut self, s: &str) -> Result<(), ParseError> {
        if self.eat(s) {
            Ok(())
        } else {
            Err(self.error("SYN02", &format!("Expected {s}")))
        }
    }
    fn integer(&mut self) -> Result<u32, ParseError> {
        let v = self
            .peek()
            .parse::<u32>()
            .ok()
            .filter(|v| *v > 0)
            .ok_or_else(|| self.error("RNG01", "Expected a positive integer"))?;
        self.i += 1;
        Ok(v)
    }
    fn range(&mut self) -> Result<(u32, u32), ParseError> {
        let a = self.integer()?;
        let b = if self.eat("..") { self.integer()? } else { a };
        if a > b {
            return Err(self.error("RNG01", "Range bounds must be ascending"));
        }
        Ok((a, b))
    }
    fn cap(&mut self) -> Result<u32, ParseError> {
        let n = self
            .peek()
            .parse::<u32>()
            .ok()
            .filter(|n| (1..=10).contains(n))
            .ok_or_else(|| {
                self.error(
                    "VAL02",
                    "Use an integer repeat cap from 1 to 10; times is optional",
                )
            })?;
        self.i += 1;
        self.eat("times");
        Ok(n)
    }
    fn speed(&mut self) -> Result<f64, ParseError> {
        let n = self
            .peek()
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite() && (0.75..=1.5).contains(n))
            .ok_or_else(|| self.error("VAL01", "Speed must be between 0.75 and 1.5"))?;
        self.i += 1;
        Ok(n)
    }
    fn duration(&mut self) -> Result<u32, ParseError> {
        let s = self.peek();
        let (n, m) = if let Some(n) = s.strip_suffix("min") {
            (n, 60000.)
        } else if let Some(n) = s.strip_suffix('s') {
            (n, 1000.)
        } else {
            return Err(self.error("VAL03", "Use a duration from 0s to 60min"));
        };
        let v = n
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v >= 0. && *v * m <= 3600000.)
            .ok_or_else(|| self.error("VAL03", "Use a duration from 0s to 60min"))?;
        self.i += 1;
        Ok((v * m).round() as u32)
    }
    fn end(&self) -> Result<(), ParseError> {
        if self.i == self.tokens.len() {
            Ok(())
        } else {
            Err(self.error(
                "SYN09",
                "Unexpected trailing tokens; inline options go before =",
            ))
        }
    }
    fn unit(&mut self) -> Result<Unit, ParseError> {
        let u = Unit::read(self.peek())
            .ok_or_else(|| self.error("SYN02", "Expected ayah, page, rub, hizb, juz or surah"))?;
        self.i += 1;
        Ok(u)
    }
    fn endpoint(&mut self) -> Result<Endpoint, ParseError> {
        let unit = self.unit()?;
        if unit == Unit::Ayah {
            return Err(self.error("BND02", "An ayah can qualify only a surah boundary"));
        }
        let index = self.integer()?;
        let ayah = if self.eat("ayah") {
            if unit != Unit::Surah {
                return Err(self.error("BND02", "An ayah can qualify only a surah boundary"));
            }
            Some(self.integer()?)
        } else {
            None
        };
        Ok(Endpoint { unit, index, ayah })
    }
    fn target(&mut self) -> Result<Target, ParseError> {
        let each = self.eat("each");
        let all = self.eat("all") || self.eat("*");
        let relative = self.eat("relative") || self.eat("%");
        if all && relative {
            return Err(self.error("SYN06", "all and relative cannot be combined"));
        }
        let unit = self.unit()?;
        let numbered = self.peek().parse::<u32>().is_ok();
        let (from, to) = if numbered {
            let (a, b) = self.range()?;
            (Some(a), Some(b))
        } else {
            (None, None)
        };
        let mut container = None;
        let mut in_wird = false;
        if self.eat("in") {
            if self.eat("wird") {
                in_wird = true
            } else {
                let u = self.unit()?;
                if u == Unit::Ayah {
                    return Err(self.error("SCP01", "An in container must be a non-ayah unit"));
                }
                let (a, b) = self.range()?;
                container = Some((u, a, b))
            }
        }
        if relative && (unit != Unit::Ayah || from.is_none())
            || all && unit != Unit::Ayah && from.is_some()
        {
            return Err(self.error(
                "SYN06",
                "relative requires numbered ayahs; all non-ayah targets are unnumbered",
            ));
        }
        Ok(Target {
            unit,
            from,
            to,
            each,
            all,
            relative,
            container,
            in_wird,
            clip: false,
        })
    }
    fn clip(&mut self, t: &mut Target) -> Result<(), ParseError> {
        if t.clip {
            return Err(self.error("DUP01", "Set clip only once"));
        }
        if t.all {
            return Err(self.error("SYN07", "all and clip cannot be combined"));
        }
        if t.container.is_none() && !t.in_wird {
            return Err(self.error("CNT01", "clip requires an explicit in container"));
        }
        t.clip = true;
        Ok(())
    }
}
fn ordinary(ts: &[Token], line: usize) -> Result<Statement, ParseError> {
    let mut c = Cursor::new(ts, line);
    let stmt =
        match c.peek() {
            "use" => {
                c.i += 1;
                c.need("global")?;
                Statement::UseGlobal
            }
            "bounds" => {
                c.i += 1;
                let start = c.endpoint()?;
                c.need("->")?;
                let end = c.endpoint()?;
                if start.unit != end.unit {
                    return Err(c.error("BND05", "Both sides of bounds must use the same unit"));
                }
                Statement::Bounds { start, end }
            }
            "start" => {
                c.i += 1;
                Statement::Start(c.endpoint()?)
            }
            "end" => {
                c.i += 1;
                Statement::End(c.endpoint()?)
            }
            "automatic" => {
                c.i += 1;
                if c.eat("repeat") {
                    c.need("ayah")?
                } else {
                    c.need("ayah")?;
                    c.need("repeat")?
                }
                c.eat("=");
                Statement::AutoRepeatAyah { cap: c.cap()? }
            }
            "repeat" => {
                c.i += 1;
                let mut target = c.target()?;
                let (mut speed, mut reply_ms, mut between_ms) = (None, None, None);
                while c.peek() != "=" && !c.peek().is_empty() {
                    if c.eat("clip") {
                        c.clip(&mut target)?
                    } else if c.eat("speed") {
                        if speed.is_some() {
                            return Err(c.error("DUP01", "Duplicate inline speed"));
                        }
                        speed = Some(c.speed()?)
                    } else if c.eat("pause") {
                        let kind = if c.eat("reply") || c.eat("replay") {
                            PauseKind::Reply
                        } else if c.eat("between") {
                            PauseKind::Between
                        } else {
                            return Err(c.error("SYN03", "pause needs reply or between"));
                        };
                        let v = c.duration()?;
                        let slot = if kind == PauseKind::Reply {
                            &mut reply_ms
                        } else {
                            &mut between_ms
                        };
                        if slot.is_some() {
                            return Err(c.error("DUP01", "Duplicate inline pause"));
                        }
                        *slot = Some(v)
                    } else {
                        return Err(c.error("SYN02", "Unknown inline modifier"));
                    }
                }
                c.need("=")?;
                Statement::Repeat {
                    target,
                    times: c.cap()?,
                    speed,
                    reply_ms,
                    between_ms,
                }
            }
            "pause" => {
                c.i += 1;
                let kind = if c.eat("reply") || c.eat("replay") {
                    PauseKind::Reply
                } else if c.eat("between") {
                    PauseKind::Between
                } else {
                    return Err(c.error(
                        "SYN03",
                        "Use pause reply or pause between; pause each is obsolete",
                    ));
                };
                let mut target = c.target()?;
                if c.eat("clip") {
                    c.clip(&mut target)?
                }
                c.need("=")?;
                Statement::Pause {
                    kind,
                    target,
                    milliseconds: c.duration()?,
                }
            }
            "set" => {
                c.i += 1;
                let target = if c.peek() == "speed" {
                    None
                } else {
                    let mut t = c.target()?;
                    if c.eat("clip") {
                        c.clip(&mut t)?
                    }
                    Some(t)
                };
                c.need("speed")?;
                c.need("=")?;
                Statement::Speed {
                    target,
                    value: c.speed()?,
                }
            }
            _ => return Err(c.error(
                "SYN02",
                "Expected repeat, pause reply/between, set speed, bounds, start/end or automatic",
            )),
        };
    c.end()?;
    Ok(stmt)
}
/// Retains source lines and columns for a later live-scope compilation.
pub fn parse_located(source: &str) -> Result<Vec<Located>, Vec<ParseError>> {
    if source.len() > 1_048_576 || source.lines().count() > 4096 {
        return Err(vec![err(
            1,
            1,
            "LIMIT01",
            "Script exceeds the native compiler resource budget",
        )]);
    }
    let mut out = vec![];
    let mut errors = vec![];
    let has_block_headers = source.lines().any(|l| {
        l.split("//")
            .next()
            .unwrap_or("")
            .trim()
            .trim_end_matches(';')
            .trim()
            .ends_with('{')
    });
    let mut open: Option<(usize, Target, Vec<Located>)> = None;
    for (idx, raw) in source.lines().enumerate() {
        let line = idx + 1;
        let trimmed = raw
            .split("//")
            .next()
            .unwrap_or("")
            .trim()
            .trim_end_matches(';')
            .trim();
        let head = trimmed
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if has_block_headers
            && open.is_none()
            && !trimmed.is_empty()
            && !trimmed.ends_with('{')
            && !trimmed.starts_with('}')
            && !["bounds", "start", "end", "use"].contains(&head.as_str())
        {
            out.push(Located {
                line,
                statement: Statement::Ignored,
            });
            continue;
        }
        let tokens = match lex(raw, line) {
            Ok(v) => v,
            Err(e) => {
                errors.push(e);
                continue;
            }
        };
        if tokens.is_empty() {
            continue;
        }
        if tokens[0].value == "}" {
            if let Some((start, target, body)) = open.take() {
                let mut c = Cursor::new(&tokens[1..], line);
                let (mut times, mut reply_ms, mut between_ms) = (1, 0, 0);
                let mut count_seen = false;
                let result = (|| {
                    while !c.peek().is_empty() {
                        if c.eat("=") {
                            if count_seen {
                                return Err(c.error("DUP01", "Duplicate block count"));
                            }
                            times = c.cap()?;
                            count_seen = true
                        } else {
                            c.need("pause")?;
                            if c.eat("reply") {
                                reply_ms = c.duration()?
                            } else if c.eat("between") {
                                between_ms = c.duration()?
                            } else {
                                return Err(
                                    c.error("BLK04", "Expected block pause reply or between")
                                );
                            }
                        }
                    }
                    Ok(())
                })();
                match result {
                    Ok(()) => out.push(Located {
                        line: start,
                        statement: Statement::Block {
                            target,
                            body,
                            times,
                            reply_ms,
                            between_ms,
                        },
                    }),
                    Err(e) => errors.push(e),
                }
            } else {
                errors.push(err(line, 1, "BLK02", "Closing brace without an open block"))
            }
            continue;
        }
        if tokens.last().map(|t| t.value.as_str()) == Some("{") {
            if open.is_some() {
                errors.push(err(line, 1, "BLK03", "Nested blocks are not supported"));
                continue;
            }
            let mut c = Cursor::new(&tokens[..tokens.len() - 1], line);
            let r = (|| {
                c.need("repeat")?;
                let t = c.target()?;
                if t.each {
                    return Err(c.error("BLK12", "Do not use each on a block header"));
                }
                let mut t = t;
                if c.eat("clip") {
                    c.clip(&mut t)?
                }
                c.end()?;
                Ok(t)
            })();
            match r {
                Ok(t) => open = Some((line, t, vec![])),
                Err(e) => errors.push(e),
            }
            continue;
        }
        match ordinary(&tokens, line) {
            Ok(statement) => {
                let row = Located { line, statement };
                if let Some((_, _, body)) = open.as_mut() {
                    body.push(row)
                } else {
                    out.push(row)
                }
            }
            Err(e) => errors.push(e),
        }
    }
    if let Some((line, _, _)) = open {
        errors.push(err(line, 1, "BLK01", "Block is not closed"))
    }
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors)
    }
}
pub fn parse_script(source: &str) -> Result<Vec<Statement>, Vec<ParseError>> {
    parse_located(source).map(|v| v.into_iter().map(|s| s.statement).collect())
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub first: u32,
    pub last: u32,
}
impl Span {
    pub fn new(first: u32, last: u32) -> Self {
        Self { first, last }
    }
    fn intersects(self, b: Self) -> bool {
        self.first <= b.last && b.first <= self.last
    }
    fn contains(self, b: Self) -> bool {
        self.first <= b.first && self.last >= b.last
    }
    fn intersection(self, b: Self) -> Option<Self> {
        if self.intersects(b) {
            Some(Self::new(self.first.max(b.first), self.last.min(b.last)))
        } else {
            None
        }
    }
    fn len(self) -> u32 {
        self.last - self.first + 1
    }
}
#[derive(Debug, Clone)]
pub struct Scope {
    pub unit: Unit,
    pub playback: Span,
    pub units: BTreeMap<Unit, Vec<Span>>,
    /// Actual surah and ayah number for each verse position.
    pub verses: BTreeMap<u32, (u32, u32)>,
    pub words: BTreeMap<u32, u32>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedRule {
    pub line: usize,
    pub target: Target,
    pub spans: Vec<Span>,
    pub statement: Statement,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Compiled {
    pub playback: Span,
    pub automatic_cap: Option<u32>,
    pub rules: Vec<ResolvedRule>,
    pub blocks: Vec<CompiledBlock>,
    pub warnings: Vec<ParseError>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledBlock {
    pub line: usize,
    pub instances: Vec<Compiled>,
    pub times: u32,
    pub reply_ms: u32,
    pub between_ms: u32,
}
fn resolve_endpoint(
    e: &Endpoint,
    scope: &Scope,
    global: bool,
    end: bool,
    line: usize,
) -> Result<u32, ParseError> {
    let rows = scope
        .units
        .get(&e.unit)
        .ok_or_else(|| err(line, 1, "BND03", "Boundary unit is unavailable"))?;
    let candidates: Vec<_> = rows
        .iter()
        .filter(|r| global || r.intersects(scope.playback))
        .collect();
    let r = **candidates
        .get(e.index as usize - 1)
        .ok_or_else(|| err(line, 1, "BND03", "Boundary outside current Wird"))?;
    let p = if let Some(a) = e.ayah {
        r.first
            .checked_add(a - 1)
            .filter(|p| *p <= r.last)
            .ok_or_else(|| err(line, 1, "VAL05", "Ayah does not exist"))?
    } else if end {
        r.last
    } else {
        r.first
    };
    if !scope.playback.contains(Span::new(p, p)) {
        return Err(err(line, 1, "BND03", "Boundary outside current Wird"));
    }
    Ok(p)
}
fn resolve_target(
    t: &Target,
    scope: &Scope,
    playback: Span,
    global: bool,
    line: usize,
) -> Result<Vec<Span>, ParseError> {
    let failure = |code, msg| err(line, 1, code, msg);
    if t.unit != Unit::Surah && t.unit.size() > scope.unit.size() {
        return Err(failure("SCP01", "Target unit is larger than the Wird"));
    }
    let mut area = playback;
    if let Some((u, a, b)) = t.container {
        if u.size() > scope.unit.size() && u != Unit::Surah {
            return Err(failure("SCP01", "Container unit is larger than the Wird"));
        }
        let rows = scope
            .units
            .get(&u)
            .ok_or_else(|| failure("CNT02", "Container unit unavailable"))?;
        let list: Vec<_> = rows
            .iter()
            .filter(|r| global || r.intersects(scope.playback))
            .collect();
        let first = list
            .get(a as usize - 1)
            .ok_or_else(|| failure("CNT02", "Container outside Wird"))?;
        let last = list
            .get(b as usize - 1)
            .ok_or_else(|| failure("CNT02", "Container outside Wird"))?;
        area = Span::new(first.first, last.last)
            .intersection(playback)
            .ok_or_else(|| failure("CNT03", "Container outside playback"))?;
    }
    let mut selected = vec![];
    if t.unit == Unit::Ayah {
        let from = t.from.unwrap_or(1);
        let to = t.to.unwrap_or(from);
        if t.relative || t.from.is_none() {
            if t.all {
                selected.push(area)
            } else {
                let a = area
                    .first
                    .checked_add(from - 1)
                    .ok_or_else(|| failure("RNG02", "Ordinal overflow"))?;
                let b = area
                    .first
                    .checked_add(to - 1)
                    .ok_or_else(|| failure("RNG02", "Ordinal overflow"))?;
                let target = Span::new(a, b);
                if !area.contains(target) && !t.clip {
                    return Err(failure("RNG02", "Relative ayahs outside scope"));
                }
                if let Some(s) = target.intersection(area) {
                    selected.push(s)
                }
            }
        } else {
            for p in area.first..=area.last {
                let n = scope
                    .verses
                    .get(&p)
                    .ok_or_else(|| failure("TGT08", "Missing verse numbering"))?
                    .1;
                if n >= from && n <= to {
                    if let Some(last) = selected.last_mut() {
                        let last: &mut Span = last;
                        if last.last + 1 == p && scope.verses[&last.last].1 < n {
                            last.last = p;
                            continue;
                        }
                    }
                    selected.push(Span::new(p, p));
                }
            }
            if !t.all && selected.len() > 1 {
                return Err(failure(
                    "AMB01",
                    "Ayah appears in multiple surahs; add in surah or all",
                ));
            }
            if !t.clip
                && selected
                    .iter()
                    .any(|s| scope.verses[&s.first].1 != from || scope.verses[&s.last].1 != to)
            {
                return Err(failure(
                    "TGT09",
                    "Full ayah interval must exist; no implicit clipping",
                ));
            }
        }
    } else {
        let rows = scope
            .units
            .get(&t.unit)
            .ok_or_else(|| failure("TGT04", "Unit unavailable"))?;
        let list: Vec<_> = rows
            .iter()
            .filter(|r| {
                if t.container.is_some() {
                    r.intersects(area)
                } else {
                    global || r.intersects(scope.playback)
                }
            })
            .copied()
            .collect();
        let chosen = if let Some(a) = t.from {
            let b = t.to.unwrap_or(a);
            if b as usize > list.len() {
                return Err(failure("TGT04", "Unit number outside scope"));
            }
            list[a as usize - 1..b as usize].to_vec()
        } else {
            list.into_iter().filter(|r| r.intersects(area)).collect()
        };
        let auto_clip = t.unit == Unit::Surah && t.container.is_none();
        for r in chosen {
            if !r.intersects(area) {
                return Err(failure("TGT05", "Unit entirely outside playback"));
            }
            if !t.clip && !auto_clip && !area.contains(r) {
                return Err(failure("TGT06", "Unit partly outside container; add clip"));
            }
            selected.push(r.intersection(area).unwrap());
        }
        if !t.each && selected.len() > 1 {
            selected = vec![Span::new(selected[0].first, selected.last().unwrap().last)]
        }
    }
    if selected.is_empty() {
        return Err(failure("TGT08", "No target matches playback"));
    }
    Ok(selected)
}
/// Compile only with live, caller-supplied Quran metadata; never infer numbering.
pub fn compile_script(source: &str, scope: &Scope) -> Result<Compiled, Vec<ParseError>> {
    let rows = parse_located(source)?;
    compile_rows(&rows, scope, false, None)
}
fn compile_rows(
    rows: &[Located],
    scope: &Scope,
    in_block: bool,
    block_unit: Option<Unit>,
) -> Result<Compiled, Vec<ParseError>> {
    if scope.playback.first > scope.playback.last
        || scope.playback.last - scope.playback.first > 10000
    {
        return Err(vec![err(1, 1, "BND04", "Invalid scope")]);
    }
    let mut out = Compiled {
        playback: scope.playback,
        automatic_cap: None,
        rules: vec![],
        blocks: vec![],
        warnings: vec![],
    };
    let (mut global, mut saw_command, mut start_set, mut end_set) = (false, false, false, false);
    let has_blocks = rows
        .iter()
        .any(|r| matches!(r.statement, Statement::Block { .. }));
    let mut errors = vec![];
    for (index, row) in rows.iter().enumerate() {
        let result = (|| {
            match &row.statement {
                Statement::UseGlobal => {
                    if in_block {
                        return Err(err(
                            row.line,
                            1,
                            "BLK11",
                            "use global belongs outside blocks",
                        ));
                    }
                    if index != 0 {
                        return Err(err(row.line, 1, "ORD02", "use global must be first"));
                    }
                    global = true
                }
                Statement::Start(e) | Statement::End(e) => {
                    if in_block {
                        return Err(err(row.line, 1, "BLK05", "Bounds forbidden inside blocks"));
                    }
                    if saw_command {
                        return Err(err(row.line, 1, "ORD01", "Place boundaries before rules"));
                    }
                    let end = matches!(row.statement, Statement::End(_));
                    let set = if end { &mut end_set } else { &mut start_set };
                    if *set {
                        return Err(err(row.line, 1, "DUP02", "Boundary set twice"));
                    }
                    *set = true;
                    let p = resolve_endpoint(e, scope, global, end, row.line)?;
                    if end {
                        out.playback.last = p
                    } else {
                        out.playback.first = p
                    }
                }
                Statement::Bounds { start, end } => {
                    if in_block {
                        return Err(err(row.line, 1, "BLK05", "Bounds forbidden inside blocks"));
                    }
                    if saw_command {
                        return Err(err(row.line, 1, "ORD01", "Place bounds before rules"));
                    }
                    if start_set || end_set {
                        return Err(err(
                            row.line,
                            1,
                            "DUP03",
                            "Use bounds or start/end, not both",
                        ));
                    }
                    start_set = true;
                    end_set = true;
                    out.playback = Span::new(
                        resolve_endpoint(start, scope, global, false, row.line)?,
                        resolve_endpoint(end, scope, global, true, row.line)?,
                    );
                }
                Statement::Block {
                    target,
                    body,
                    times,
                    reply_ms,
                    between_ms,
                } => {
                    if in_block {
                        return Err(err(row.line, 1, "BLK03", "Nested blocks unsupported"));
                    }
                    saw_command = true;
                    let mut t = target.clone();
                    if t.unit != Unit::Ayah {
                        t.each = true
                    }
                    let spans = resolve_target(&t, scope, out.playback, global, row.line)?;
                    let mut instances = vec![];
                    for span in spans {
                        let mut nested = scope.clone();
                        nested.playback = span;
                        nested.unit = t.unit;
                        instances.push(
                            compile_rows(body, &nested, true, Some(t.unit))
                                .map_err(|e| e[0].clone())?,
                        )
                    }
                    out.blocks.push(CompiledBlock {
                        line: row.line,
                        instances,
                        times: *times,
                        reply_ms: *reply_ms,
                        between_ms: *between_ms,
                    });
                }
                statement => {
                    saw_command = true;
                    if has_blocks {
                        out.warnings.push(err(
                            row.line,
                            1,
                            "BLK10",
                            "Line outside blocks is ignored",
                        ));
                        return Ok(());
                    }
                    match statement {
                        Statement::AutoRepeatAyah { cap } => {
                            if out.automatic_cap.replace(*cap).is_some() {
                                return Err(err(
                                    row.line,
                                    1,
                                    "DUP01",
                                    "Automatic repeats set twice",
                                ));
                            }
                        }
                        Statement::Repeat { target, .. }
                        | Statement::Pause { target, .. }
                        | Statement::Speed {
                            target: Some(target),
                            ..
                        } => {
                            if let Some(u) = block_unit {
                                for inner in std::iter::once(target.unit)
                                    .chain(target.container.map(|c| c.0))
                                {
                                    if (u == Unit::Surah || u == Unit::Ayah) && inner != Unit::Ayah
                                    {
                                        return Err(err(
                                            row.line,
                                            1,
                                            "BLK08",
                                            "This block accepts ayah rules only",
                                        ));
                                    }
                                    if u != Unit::Ayah && inner == u {
                                        return Err(err(
                                            row.line,
                                            1,
                                            "BLK06",
                                            "Block cannot contain its own unit",
                                        ));
                                    }
                                }
                            }
                            let spans =
                                resolve_target(target, scope, out.playback, global, row.line)?;
                            out.rules.push(ResolvedRule {
                                line: row.line,
                                target: target.clone(),
                                spans,
                                statement: statement.clone(),
                            });
                        }
                        Statement::Speed { target: None, .. } => {
                            let target = Target {
                                unit: Unit::Ayah,
                                from: None,
                                to: None,
                                each: false,
                                all: true,
                                relative: false,
                                container: None,
                                in_wird: false,
                                clip: false,
                            };
                            out.rules.push(ResolvedRule {
                                line: row.line,
                                target,
                                spans: vec![out.playback],
                                statement: statement.clone(),
                            })
                        }
                        _ => {}
                    }
                }
            }
            if out.playback.first > out.playback.last {
                return Err(err(row.line, 1, "BND04", "Start must precede end"));
            }
            Ok(())
        })();
        if let Err(e) = result {
            errors.push(e)
        }
    }
    if !out.blocks.is_empty() && !start_set && !end_set {
        let spans: Vec<_> = out
            .blocks
            .iter()
            .flat_map(|b| b.instances.iter().map(|c| c.playback))
            .collect();
        if let (Some(first), Some(last)) = (
            spans.iter().map(|s| s.first).min(),
            spans.iter().map(|s| s.last).max(),
        ) {
            out.playback = Span::new(first, last);
        }
    }
    errors.extend(check_conflicts(&out.rules));
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlaybackStep {
    pub position: u32,
    pub speed: f64,
    pub after_ms: u32,
}
fn verse_layer(t: &Target) -> bool {
    t.unit == Unit::Ayah && (t.each || (t.to == t.from && !t.all))
}
fn priority(r: &ResolvedRule, span: Span) -> (u8, u8, u8, u8, std::cmp::Reverse<u32>, u8, usize) {
    let t = &r.target;
    let specificity = if t.unit != Unit::Ayah {
        1
    } else if t.all && t.from.is_none() {
        0
    } else if t.from == t.to {
        if t.each || t.all {
            3
        } else {
            4
        }
    } else if t.all {
        1
    } else {
        2
    };
    (
        u8::from(verse_layer(t)),
        if t.unit == Unit::Ayah {
            3
        } else if t.unit == Unit::Surah {
            2
        } else {
            1
        },
        specificity,
        if verse_layer(t) { 0 } else { u8::from(t.clip) },
        std::cmp::Reverse(span.len()),
        u8::from(t.container.is_some()),
        r.line,
    )
}
fn conflict_family(s: &Statement) -> u8 {
    match s {
        Statement::Repeat { .. } => 0,
        Statement::Pause {
            kind: PauseKind::Reply,
            ..
        } => 1,
        Statement::Pause {
            kind: PauseKind::Between,
            ..
        } => 2,
        Statement::Speed { .. } => 3,
        _ => 255,
    }
}
fn check_conflicts(rules: &[ResolvedRule]) -> Vec<ParseError> {
    let mut errors = vec![];
    for (i, a) in rules.iter().enumerate() {
        for b in &rules[..i] {
            if conflict_family(&a.statement) != conflict_family(&b.statement)
                || verse_layer(&a.target) != verse_layer(&b.target)
            {
                continue;
            }
            for sa in &a.spans {
                for sb in &b.spans {
                    if !sa.intersects(*sb) || sa.contains(*sb) || sb.contains(*sa) {
                        continue;
                    }
                    let same = if verse_layer(&a.target) {
                        priority(a, *sa).2 == priority(b, *sb).2
                    } else {
                        a.target.clip == b.target.clip && sa.len() == sb.len()
                    };
                    if same {
                        errors.push(err(
                            a.line,
                            1,
                            "CNF01",
                            "Overlapping targets of equal specificity must be nested",
                        ));
                    }
                }
            }
        }
    }
    errors.dedup();
    errors
}
fn require_words(c: &Compiled, scope: &Scope) -> Result<(), ParseError> {
    if c.automatic_cap.is_some()
        && (c.playback.first..=c.playback.last)
            .any(|p| scope.words.get(&p).copied().unwrap_or(0) == 0)
    {
        return Err(err(
            1,
            1,
            "META01",
            "Automatic playback requires a positive word count for every ayah",
        ));
    }
    for b in &c.blocks {
        for i in &b.instances {
            require_words(i, scope)?
        }
    }
    Ok(())
}

fn choose<'a>(
    c: &'a Compiled,
    position: u32,
    predicate: impl Fn(&ResolvedRule) -> bool,
) -> Option<(usize, usize, &'a ResolvedRule)> {
    c.rules
        .iter()
        .enumerate()
        .filter(|(_, r)| predicate(r))
        .flat_map(|(i, r)| {
            r.spans
                .iter()
                .enumerate()
                .filter(move |(_, s)| s.first <= position && s.last >= position)
                .map(move |(j, s)| (priority(r, *s), i, j, r))
        })
        .max_by_key(|x| x.0)
        .map(|(_, i, j, r)| (i, j, r))
}
/// Produces a bounded native playback sequence. Media timing is supplied separately by the host.
/// The limit prevents valid but enormous scripts from exhausting device memory.
pub fn plan(
    compiled: &Compiled,
    scope: &Scope,
    max_steps: usize,
) -> Result<Vec<PlaybackStep>, ParseError> {
    fn push(
        out: &mut Vec<PlaybackStep>,
        step: PlaybackStep,
        limit: usize,
    ) -> Result<(), ParseError> {
        if out.len() >= limit {
            return Err(err(
                1,
                1,
                "LIMIT01",
                "Playback plan exceeds the caller's step budget",
            ));
        }
        out.push(step);
        Ok(())
    }
    fn append(
        c: &Compiled,
        scope: &Scope,
        out: &mut Vec<PlaybackStep>,
        limit: usize,
    ) -> Result<(), ParseError> {
        let emitted_start = out.len();
        if !c.blocks.is_empty() {
            for block in &c.blocks {
                for (index, instance) in block.instances.iter().enumerate() {
                    for pass in 0..block.times {
                        append(instance, scope, out, limit)?;
                        if let Some(last) = out.last_mut() {
                            last.after_ms = last.after_ms.max(if pass + 1 < block.times {
                                block.reply_ms
                            } else if index + 1 < block.instances.len() {
                                block.between_ms
                            } else {
                                0
                            });
                        }
                    }
                }
            }
            return Ok(());
        }
        let longest = (c.playback.first..=c.playback.last)
            .map(|p| scope.words.get(&p).copied().unwrap_or(1).max(1))
            .max()
            .unwrap_or(1);
        let block_at = |p| {
            choose(c, p, |r| {
                matches!(r.statement, Statement::Repeat { .. }) && !verse_layer(&r.target)
            })
        };
        let mut groups = vec![];
        let mut start = c.playback.first;
        let mut current = block_at(start).map(|(i, j, _)| (i, j));
        for p in c.playback.first..=c.playback.last {
            let next = block_at(p).map(|(i, j, _)| (i, j));
            if next != current {
                groups.push((start, p - 1, current));
                start = p;
                current = next
            }
        }
        groups.push((start, c.playback.last, current));
        for (a, b, owner) in groups {
            let block_rule = owner.map(|(i, _)| &c.rules[i]);
            let passes = match block_rule.map(|r| &r.statement) {
                Some(Statement::Repeat { times, .. }) => *times,
                _ => 1,
            };
            for pass in 0..passes {
                for p in a..=b {
                    let verse_rule = choose(c, p, |r| {
                        matches!(r.statement, Statement::Repeat { .. }) && verse_layer(&r.target)
                    })
                    .map(|(_, _, r)| r);
                    let repetitions = match verse_rule.map(|r| &r.statement) {
                        Some(Statement::Repeat { times, .. }) => *times,
                        _ => c
                            .automatic_cap
                            .map(|cap| {
                                let words = scope.words.get(&p).copied().unwrap_or(1).max(1);
                                ((cap as u64 * words as u64 + longest as u64 - 1) / longest as u64)
                                    .max(1) as u32
                            })
                            .unwrap_or(1),
                    };
                    let dedicated = choose(c, p, |r| {
                        matches!(
                            r.statement,
                            Statement::Speed {
                                target: Some(_),
                                ..
                            }
                        )
                    })
                    .map(|(_, _, r)| r);
                    let speed = match dedicated.map(|r| &r.statement) {
                        Some(Statement::Speed { value, .. }) => *value,
                        _ => choose(c, p, |r| {
                            matches!(r.statement, Statement::Repeat { speed: Some(_), .. })
                        })
                        .and_then(|(_, _, r)| match r.statement {
                            Statement::Repeat { speed, .. } => speed,
                            _ => None,
                        })
                        .or_else(|| {
                            choose(c, p, |r| {
                                matches!(r.statement, Statement::Speed { target: None, .. })
                            })
                            .and_then(|(_, _, r)| match r.statement {
                                Statement::Speed { value, .. } => Some(value),
                                _ => None,
                            })
                        })
                        .unwrap_or(1.),
                    };
                    let direct_pause = |kind: PauseKind, verse: bool| {
                        choose(c, p, |r| {
                            matches!(r.statement,Statement::Pause{kind:k,..}if k==kind)
                                && verse_layer(&r.target) == verse
                        })
                        .map(|(_, _, r)| match r.statement {
                            Statement::Pause { milliseconds, .. } => milliseconds,
                            _ => 0,
                        })
                    };
                    let inline = |kind: PauseKind, rule: Option<&ResolvedRule>| {
                        rule.and_then(|r| match r.statement {
                            Statement::Repeat {
                                reply_ms,
                                between_ms,
                                ..
                            } => {
                                if kind == PauseKind::Reply {
                                    reply_ms
                                } else {
                                    between_ms
                                }
                            }
                            _ => None,
                        })
                        .unwrap_or(0)
                    };
                    let reply = direct_pause(PauseKind::Reply, true)
                        .unwrap_or_else(|| inline(PauseKind::Reply, verse_rule));
                    let between = direct_pause(PauseKind::Between, true)
                        .unwrap_or_else(|| inline(PauseKind::Between, verse_rule));
                    for repeat in 0..repetitions {
                        let after = if repeat + 1 < repetitions {
                            reply
                        } else if p < b {
                            between
                        } else if pass + 1 < passes {
                            direct_pause(PauseKind::Reply, false)
                                .unwrap_or_else(|| inline(PauseKind::Reply, block_rule))
                        } else if b < c.playback.last {
                            direct_pause(PauseKind::Between, false)
                                .unwrap_or_else(|| inline(PauseKind::Between, block_rule))
                        } else {
                            0
                        };
                        push(
                            out,
                            PlaybackStep {
                                position: p,
                                speed,
                                after_ms: after,
                            },
                            limit,
                        )?;
                    }
                }
            }
        }
        // A boundary pause belongs to the transition, independently of which repeat owns it.
        for i in emitted_start..out.len().saturating_sub(1) {
            let p = out[i].position;
            let next = out[i + 1].position;
            if out[i].after_ms > 0 || next <= p {
                continue;
            }
            let eligible = |r: &ResolvedRule| {
                let t = &r.target;
                let block = if t.unit == Unit::Ayah {
                    !verse_layer(t)
                } else {
                    !t.each && (t.to != t.from || t.all || t.from.is_none())
                };
                r.spans.iter().any(|s| {
                    s.first <= p
                        && s.last >= p
                        && (if block {
                            p == s.last
                        } else if t.unit == Unit::Ayah {
                            true
                        } else {
                            scope.units.get(&t.unit).is_some_and(|rows| {
                                rows.iter().any(|b| p <= b.last && next > b.last)
                            })
                        })
                })
            };
            let rule = choose(c, p, |r| {
                matches!(
                    r.statement,
                    Statement::Pause {
                        kind: PauseKind::Between,
                        ..
                    }
                ) && eligible(r)
            })
            .or_else(|| {
                choose(c, p, |r| {
                    matches!(
                        r.statement,
                        Statement::Repeat {
                            between_ms: Some(_),
                            ..
                        }
                    ) && eligible(r)
                })
            });
            if let Some((_, _, r)) = rule {
                out[i].after_ms = match r.statement {
                    Statement::Pause { milliseconds, .. } => milliseconds,
                    Statement::Repeat { between_ms, .. } => between_ms.unwrap_or(0),
                    _ => 0,
                };
            }
        }
        Ok(())
    }
    require_words(compiled, scope)?;
    let mut out = vec![];
    append(compiled, scope, &mut out, max_steps)?;
    Ok(out)
}

/// JSON bridge used by Tauri and JNI. `scope.units` contains full absolute unit
/// arrays; `verses` contains [position, surah, ayah], and `words` [position, count].
/// Syntax-only validation never claims live-Wird validity.
pub fn compile_json(input: &serde_json::Value) -> Result<serde_json::Value, String> {
    use serde_json::{json, Value};
    let source = input
        .get("source")
        .and_then(Value::as_str)
        .ok_or("source must be a string")?;
    let diagnostics = |errors: Vec<ParseError>| json!({"valid":false,"errors":errors.iter().map(|e|json!({"line":e.line,"column":e.column,"code":e.code,"message":e.message})).collect::<Vec<_>>()});
    let metadata = match input.get("scope") {
        Some(v) if !v.is_null() => v,
        _ => {
            return Ok(match parse_script(source) {
                Ok(rows) => {
                    json!({"valid":true,"scoped":false,"statementCount":rows.len(),"requiresLiveScope":true})
                }
                Err(errors) => diagnostics(errors),
            })
        }
    };
    let integer = |v: &Value| {
        v.as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| "Expected an unsigned 32-bit integer".to_string())
    };
    let first = integer(&metadata["first"])?;
    let last = integer(&metadata["last"])?;
    if first > last || last - first > 10000 {
        return Err("Invalid or excessive playback scope".into());
    }
    let unit = Unit::read(metadata["unit"].as_str().unwrap_or("")).ok_or("Unknown scope unit")?;
    let mut units = BTreeMap::new();
    for (name, rows) in metadata["units"]
        .as_object()
        .ok_or("scope.units must be an object")?
    {
        let u = Unit::read(name).ok_or("Unknown metadata unit")?;
        let rows = rows.as_array().ok_or("Unit bounds must be an array")?;
        if rows.len() > 10000 {
            return Err("Too many unit bounds".into());
        }
        let mut spans = vec![];
        for row in rows {
            let pair = row
                .as_array()
                .filter(|p| p.len() == 2)
                .ok_or("A unit bound is [first,last]")?;
            let a = integer(&pair[0])?;
            let b = integer(&pair[1])?;
            if a > b {
                return Err("Inverted unit bound".into());
            }
            spans.push(Span::new(a, b));
        }
        units.insert(u, spans);
    }
    let mut verses = BTreeMap::new();
    for row in metadata["verses"]
        .as_array()
        .ok_or("scope.verses must be an array")?
    {
        let row = row
            .as_array()
            .filter(|r| r.len() == 3)
            .ok_or("A verse is [position,surah,ayah]")?;
        let p = integer(&row[0])?;
        let surah = integer(&row[1])?;
        let ayah = integer(&row[2])?;
        if surah == 0
            || surah > 114
            || ayah == 0
            || ayah > 286
            || verses.insert(p, (surah, ayah)).is_some()
        {
            return Err("Invalid or duplicate verse metadata".into());
        }
    }
    if verses.len() > 10000 || (first..=last).any(|p| !verses.contains_key(&p)) {
        return Err("Every playback position requires exact verse metadata".into());
    }
    let mut words = BTreeMap::new();
    if let Some(rows) = metadata["words"].as_array() {
        if rows.len() > 10000 {
            return Err("Too many word counts".into());
        }
        for row in rows {
            let row = row
                .as_array()
                .filter(|r| r.len() == 2)
                .ok_or("A word count is [position,count]")?;
            words.insert(integer(&row[0])?, integer(&row[1])?);
        }
    }
    let scope = Scope {
        unit,
        playback: Span::new(first, last),
        units,
        verses,
        words,
    };
    let compiled = match compile_script(source, &scope) {
        Ok(v) => v,
        Err(errors) => return Ok(diagnostics(errors)),
    };
    let mut output = json!({"valid":true,"scoped":true,"first":compiled.playback.first,"last":compiled.playback.last,"automaticCap":compiled.automatic_cap,"ruleCount":compiled.rules.len(),"blockCount":compiled.blocks.len(),"warnings":compiled.warnings.iter().map(|e|json!({"line":e.line,"column":e.column,"code":e.code,"message":e.message})).collect::<Vec<_>>()});
    if input["includePlan"].as_bool() == Some(true) {
        if compiled.automatic_cap.is_some() && (first..=last).any(|p| !scope.words.contains_key(&p))
        {
            return Err("Automatic playback requires word counts for every ayah".into());
        }
        let max = input["maxSteps"].as_u64().unwrap_or(100000).min(1000000) as usize;
        let sequence = match plan(&compiled, &scope, max) {
            Ok(v) => v,
            Err(e) => return Ok(diagnostics(vec![e])),
        };
        output["sequence"] = json!(sequence
            .iter()
            .map(|s| json!({"position":s.position,"speed":s.speed,"afterMs":s.after_ms}))
            .collect::<Vec<_>>());
    }
    Ok(output)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn scope() -> Scope {
        let mut units = BTreeMap::new();
        units.insert(Unit::Surah, vec![Span::new(1, 15), Span::new(16, 30)]);
        units.insert(
            Unit::Page,
            vec![Span::new(1, 10), Span::new(11, 20), Span::new(21, 30)],
        );
        units.insert(Unit::Rub, vec![Span::new(1, 20), Span::new(21, 30)]);
        units.insert(Unit::Juz, vec![Span::new(1, 30)]);
        Scope {
            unit: Unit::Juz,
            playback: Span::new(1, 30),
            units,
            verses: (1..=30)
                .map(|p| (p, (if p <= 15 { 1 } else { 2 }, (p - 1) % 15 + 1)))
                .collect(),
            words: BTreeMap::new(),
        }
    }
    #[test]
    fn canonical_grammar() {
        for s in ["use global;\nbounds surah 1 ayah 2 -> surah 2 ayah 5\nrepeat each all ayah pause reply 2s speed 0.9 = 3 times","automatic repeat ayah 4","automatic repeat ayah = 4 times","automatic ayah repeat 4","pause between each all ayah = 2s","set ayah 1 in surah 1 speed = 1.2","repeat surah 1..2 = 3","repeat page 1 in rub 1 clip = 2","repeat page 1..2 {\nrepeat each all ayah = 3\n} = 2 pause between 3s"]{assert!(parse_script(s).is_ok(),"{s}")}
    }
    #[test]
    fn malformed_is_not_silently_accepted() {
        for s in [
            "repeat ayah 1-5 each 3 times",
            "surah 1 {\n}",
            "pause each ayah 1 = 2s",
            "speed 1.1",
            "pause 2",
            "automatic repeat ayah",
            "automatic repeat ayah 11",
            "repeat page 1 = 2 pause reply 1s",
            "repeat all relative ayah 1 = 2",
            "repeat all ayah in page 1 clip = 2",
            "repeat each page 1 {\n}",
            "repeat ayah 1 = 1.5",
            "set speed = 2",
            "bounds page 1 -> surah 2",
        ] {
            assert!(parse_script(s).is_err(), "{s}")
        }
    }
    #[test]
    fn real_scope_rules() {
        let s = scope();
        assert_eq!(
            compile_script("repeat ayah 1..3 in surah 2 = 2", &s)
                .unwrap()
                .rules[0]
                .spans,
            vec![Span::new(16, 18)]
        );
        assert_eq!(
            compile_script("repeat relative ayah 1..3 in page 2 = 2", &s)
                .unwrap()
                .rules[0]
                .spans,
            vec![Span::new(11, 13)]
        );
        assert_eq!(
            compile_script("repeat ayah 1..3 = 2", &s).unwrap_err()[0].code,
            "AMB01"
        );
        assert_eq!(
            compile_script("repeat page 2 in surah 1 = 2", &s).unwrap_err()[0].code,
            "TGT06"
        );
        assert_eq!(
            compile_script("repeat page 2 in surah 1 clip = 2", &s)
                .unwrap()
                .rules[0]
                .spans,
            vec![Span::new(11, 15)]
        );
        assert_eq!(
            compile_script("repeat page 4 = 2", &s).unwrap_err()[0].code,
            "TGT04"
        );
    }
    #[test]
    fn bounds_and_blocks() {
        let s = scope();
        let c = compile_script(
            "bounds surah 1 ayah 2 -> surah 1 ayah 10\nautomatic repeat ayah 4 times",
            &s,
        )
        .unwrap();
        assert_eq!(c.playback, Span::new(2, 10));
        assert_eq!(c.automatic_cap, Some(4));
        let c = compile_script(
            "repeat page 1..2 {\nrepeat each all ayah = 2\n} = 3\nrepeat page 3 = 5",
            &s,
        )
        .unwrap();
        assert_eq!(c.blocks[0].instances.len(), 2);
        assert_eq!(c.blocks[0].times, 3);
        assert_eq!(c.warnings[0].code, "BLK10");
        assert!(compile_script("repeat surah 1 {\nrepeat page 1 = 2\n}", &s).is_err());
    }
    #[test]
    fn native_playback_counts_and_priority() {
        let mut s = scope();
        s.words = (1..=30).map(|p| (p, p)).collect();
        let c=compile_script("automatic repeat ayah 4\nrepeat each ayah 1..3 in surah 1 = 2\nrepeat ayah 2 in surah 1 = 3",&s).unwrap();
        let p = plan(&c, &s, 1000).unwrap();
        assert_eq!(p.iter().filter(|p| p.position == 1).count(), 2);
        assert_eq!(p.iter().filter(|p| p.position == 2).count(), 3);
        assert_eq!(p.iter().filter(|p| p.position == 30).count(), 4);
        assert!(plan(&c, &s, 2).is_err());
        let c = compile_script("repeat each page 1..2 = 2", &s).unwrap();
        let p = plan(&c, &s, 1000).unwrap();
        assert_eq!(p[10].position, 1);
        assert_eq!(p[20].position, 11);
    }
    #[test]
    fn diagnostics_have_positions() {
        let e = parse_script("\n  automatic repeat ayah 12").unwrap_err();
        assert_eq!(e[0].line, 2);
        assert_eq!(e[0].column, 25);
        assert_eq!(e[0].code, "VAL02");
    }
}

#[cfg(test)]
mod migration_regressions {
    use super::*;
    fn scoped() -> Scope {
        Scope {
            unit: Unit::Juz,
            playback: Span::new(0, 9),
            units: BTreeMap::from([
                (Unit::Surah, vec![Span::new(0, 9)]),
                (Unit::Page, vec![Span::new(0, 4), Span::new(5, 9)]),
            ]),
            verses: (0..10).map(|i| (i, (1, i + 1))).collect(),
            words: (0..10).map(|i| (i, if i == 9 { 10 } else { 1 })).collect(),
        }
    }
    #[test]
    fn equal_specificity_crossing_is_rejected() {
        let e = compile_script(
            "repeat each ayah 1..5 = 2\nrepeat each ayah 4..8 = 3",
            &scoped(),
        )
        .unwrap_err();
        assert!(e.iter().any(|x| x.code == "CNF01"));
    }
    #[test]
    fn nested_specific_verse_overrides_each_and_automatic() {
        let c = compile_script(
            "automatic repeat ayah 5\nrepeat each ayah 1..3 = 2\nrepeat ayah 2 = 4",
            &scoped(),
        )
        .unwrap();
        let p = plan(&c, &scoped(), 100).unwrap();
        assert_eq!(p.iter().filter(|x| x.position == 0).count(), 2);
        assert_eq!(p.iter().filter(|x| x.position == 1).count(), 4);
        assert_eq!(p.iter().filter(|x| x.position == 9).count(), 5);
    }
    #[test]
    fn block_automatic_requires_metadata() {
        let mut s = scoped();
        s.words.clear();
        let c = compile_script("repeat page 1 {\nautomatic repeat ayah 3\n} = 2", &s).unwrap();
        assert_eq!(plan(&c, &s, 100).unwrap_err().code, "META01");
    }
}
