//! Vietnamese typing logic. No Win32 calls here, so everything is unit-testable.
//!
//! The engine keeps the word being typed as a list of letters plus one tone.
//! Every key updates that state; the difference between the old and the new
//! rendering tells the caller what to change on screen.

use serde::{Deserialize, Serialize};

use crate::english;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    #[default]
    Telex,
    Vni,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToneStyle {
    /// hòa, thúy
    #[default]
    Traditional,
    /// hoà, thuý
    Modern,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Let the key through unchanged.
    Pass,
    /// Swallow the key, delete `delete` characters and insert `insert`.
    Replace { delete: usize, insert: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    None,
    /// â ê ô
    Hat,
    /// ă
    Breve,
    /// ơ ư
    Horn,
    /// đ
    Stroke,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tone {
    None,
    Grave,
    Acute,
    Hook,
    Tilde,
    Dot,
}

#[derive(Clone, Copy, Debug)]
struct Letter {
    base: char,
    mark: Mark,
    upper: bool,
    /// This ư was typed as a lone `w`, so undoing it gives back `w`.
    from_w: bool,
}

/// Each row: the vowel with no tone, then grave, acute, hook, tilde, dot.
const VOWELS: [&str; 12] = [
    "aàáảãạ",
    "ăằắẳẵặ",
    "âầấẩẫậ",
    "eèéẻẽẹ",
    "êềếểễệ",
    "iìíỉĩị",
    "oòóỏõọ",
    "ôồốổỗộ",
    "ơờớởỡợ",
    "uùúủũụ",
    "ưừứửữự",
    "yỳýỷỹỵ",
];

const ONSETS: [&str; 28] = [
    "", "b", "c", "ch", "d", "đ", "g", "gh", "gi", "h", "k", "kh", "l", "m", "n", "ng", "ngh",
    "nh", "p", "ph", "qu", "r", "s", "t", "th", "tr", "v", "x",
];

/// Vowel groups that can end a syllable or take a final consonant. Unmarked
/// forms such as `ie` are included because marks may be typed later.
const OPEN_OR_CLOSED: [&str; 27] = [
    "a", "ă", "â", "e", "ê", "i", "o", "ô", "ơ", "u", "ư", "y", "ie", "iê", "ye", "yê", "oa", "oă",
    "oe", "uâ", "ue", "uê", "uo", "uô", "uơ", "ưo", "ươ",
];
const OPEN_OR_CLOSED_Y: [&str; 3] = ["uy", "uye", "uyê"];

/// Vowel groups that never take a final consonant.
const OPEN_ONLY: [&str; 37] = [
    "ai", "ao", "au", "ay", "âu", "ây", "eo", "êu", "ia", "iu", "oi", "ôi", "ơi", "ua", "ui", "ưa",
    "ưi", "ưu", "iêu", "ieu", "yêu", "yeu", "oai", "oao", "oay", "oeo", "uây", "uay", "uôi", "uoi",
    "ươi", "ưoi", "ươu", "ưou", "uya", "uyu", "uêu",
];

fn is_vowel(c: char) -> bool {
    matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y')
}

/// The lowercase letter with its mark but without any tone.
fn marked(l: &Letter) -> char {
    match (l.base, l.mark) {
        ('a', Mark::Hat) => 'â',
        ('a', Mark::Breve) => 'ă',
        ('e', Mark::Hat) => 'ê',
        ('o', Mark::Hat) => 'ô',
        ('o', Mark::Horn) => 'ơ',
        ('u', Mark::Horn) => 'ư',
        ('d', Mark::Stroke) => 'đ',
        (c, _) => c,
    }
}

fn with_tone(c: char, tone: Tone) -> char {
    VOWELS
        .iter()
        .find(|row| row.starts_with(c))
        .and_then(|row| row.chars().nth(tone as usize))
        .unwrap_or(c)
}

/// Where the vowels of a syllable start and end.
#[derive(Clone, Copy)]
struct Shape {
    start: usize,
    end: usize,
}

#[derive(Clone)]
struct Word {
    letters: Vec<Letter>,
    tone: Tone,
}

impl Word {
    fn text(&self, from: usize, to: usize) -> String {
        self.letters[from..to].iter().map(marked).collect()
    }

    /// Splits the word into consonants, vowels, consonants. `None` when it
    /// has no such structure, for example `data`.
    fn shape(&self) -> Option<Shape> {
        let l = &self.letters;
        let base = |i: usize| l.get(i).map(|x| x.base);
        let mut start = l.iter().take_while(|x| !is_vowel(x.base)).count();
        // The u of "qu" and the i of "gi" + vowel belong to the consonant.
        if start == 1
            && (base(0) == Some('q') && base(1) == Some('u') && l[1].mark == Mark::None
                || base(0) == Some('g') && base(1) == Some('i') && base(2).is_some_and(is_vowel))
        {
            start = 2;
        }
        let end = start + l[start..].iter().take_while(|x| is_vowel(x.base)).count();
        let clean = l[end..].iter().all(|x| x.base.is_ascii_alphabetic() && !is_vowel(x.base));
        clean.then_some(Shape { start, end })
    }

    /// Whether this could be a Vietnamese syllable, possibly unfinished.
    fn is_valid(&self) -> bool {
        let Some(s) = self.shape() else { return false };
        if s.start == s.end {
            return false;
        }
        let onset = self.text(0, s.start);
        let vowels = self.text(s.start, s.end);
        let coda = self.text(s.end, self.letters.len());
        if !ONSETS.contains(&onset.as_str()) {
            return false;
        }
        let front = matches!(self.letters[s.start].base, 'e' | 'i' | 'y');
        match onset.as_str() {
            "gh" | "ngh" if !front => return false,
            "c" | "ng" if front => return false,
            "g" if self.letters[s.start].base == 'e' => return false,
            _ => {}
        }
        let v = vowels.as_str();
        if coda.is_empty() {
            return OPEN_OR_CLOSED.contains(&v)
                || OPEN_OR_CLOSED_Y.contains(&v)
                || OPEN_ONLY.contains(&v);
        }
        if !OPEN_OR_CLOSED.contains(&v) && !OPEN_OR_CLOSED_Y.contains(&v) {
            return false;
        }
        let coda_ok = match coda.as_str() {
            "c" | "m" | "n" | "ng" | "p" | "t" => true,
            "ch" | "nh" => matches!(v, "a" | "e" | "ê" | "i" | "y" | "oa" | "ue" | "uê" | "uy"),
            // Place names such as Đắk Lắk.
            "k" => v == "ă",
            _ => false,
        };
        let stop = matches!(coda.as_str(), "c" | "ch" | "p" | "t" | "k");
        coda_ok && (!stop || matches!(self.tone, Tone::None | Tone::Acute | Tone::Dot))
    }

    /// Whether this is a finished Vietnamese syllable, not only the start of
    /// one. A missing tone is fine in most places, because people skip them.
    fn is_complete(&self, method: Method) -> bool {
        let Some(s) = self.shape().filter(|_| self.is_valid()) else { return false };
        let vowels = self.text(s.start, s.end);
        let v = vowels.as_str();
        let coda = self.text(s.end, self.letters.len());
        // These are only stages on the way to iê, uô, uyê, ươi and so on.
        if matches!(
            v,
            "ie" | "ye"
                | "uo"
                | "ưo"
                | "ue"
                | "uye"
                | "ieu"
                | "yeu"
                | "uoi"
                | "ưoi"
                | "ưou"
                | "uay"
        ) {
            return false;
        }
        if coda.is_empty() {
            // Written alone, ă and â are names of letters.
            let letter_name = self.letters.len() == 1 && self.tone == Tone::None;
            let needs_coda =
                matches!(v, "ă" | "â" | "oă" | "uâ" | "iê" | "yê" | "uô" | "ươ" | "uyê");
            return !needs_coda || letter_name;
        }
        // Telex doubles in English: keep, boot, data. A real syllable that
        // ends in a stop always has a tone.
        let stop = matches!(coda.as_str(), "c" | "ch" | "p" | "t");
        let doubled = method == Method::Telex && matches!(v, "â" | "ê" | "ô");
        !(stop && doubled && self.tone == Tone::None)
    }

    /// Index of the letter that carries the tone.
    fn tone_index(&self, style: ToneStyle) -> Option<usize> {
        let l = &self.letters;
        // Even in a word that stopped being valid, keep the tone where it was.
        let start = self.shape().map_or_else(
            || l.iter().position(|x| is_vowel(x.base)).unwrap_or(l.len()),
            |s| s.start,
        );
        let end = start + l[start..].iter().take_while(|x| is_vowel(x.base)).count();
        if start == end {
            return None;
        }
        if let Some(i) = (start..end).rev().find(|&i| l[i].mark != Mark::None) {
            return Some(i);
        }
        let count = end - start;
        let has_coda = end < l.len();
        Some(match count {
            1 => start,
            _ if has_coda => end - 1,
            2 => match self.text(start, end).as_str() {
                "oa" | "oe" | "uy" if style == ToneStyle::Traditional => start,
                "oa" | "oe" | "uy" | "uo" | "ie" | "ue" | "ye" => start + 1,
                _ => start,
            },
            _ => start + 1,
        })
    }

    fn render(&self, style: ToneStyle) -> String {
        let tone_at = if self.tone == Tone::None { None } else { self.tone_index(style) };
        self.letters
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let mut c = marked(l);
                if tone_at == Some(i) {
                    c = with_tone(c, self.tone);
                }
                if l.upper { c.to_uppercase().next().unwrap_or(c) } else { c }
            })
            .collect()
    }

    fn push(&mut self, c: char) {
        self.letters.push(Letter {
            base: c.to_ascii_lowercase(),
            mark: Mark::None,
            upper: c.is_ascii_uppercase(),
            from_w: false,
        });
    }

    /// Position of a `uo` pair inside the vowels, whatever its marks.
    fn uo_pair(&self, s: Shape) -> Option<usize> {
        (s.start..s.end.saturating_sub(1))
            .find(|&i| self.letters[i].base == 'u' && self.letters[i + 1].base == 'o')
    }

    /// `ưo` or `uơ` followed by anything is always `ươ`.
    fn complete_uo(&mut self) {
        let Some(s) = self.shape() else { return };
        let Some(i) = self.uo_pair(s) else { return };
        let horns = [i, i + 1].iter().filter(|&&j| self.letters[j].mark == Mark::Horn).count();
        if horns != 1 || i + 2 == self.letters.len() {
            return;
        }
        let mut next = self.clone();
        next.letters[i].mark = Mark::Horn;
        next.letters[i + 1].mark = Mark::Horn;
        if next.is_valid() {
            *self = next;
        }
    }
}

/// What a typed key asks for.
#[derive(Clone, Copy)]
enum Command {
    Tone(Tone),
    ClearTone,
    /// Hat on this vowel, or on any vowel that takes one.
    Hat(Option<char>),
    Horn {
        horn: bool,
        breve: bool,
        lone_w: bool,
    },
    Stroke,
}

fn command(method: Method, c: char) -> Option<Command> {
    use Command::*;
    Some(match (method, c) {
        (Method::Telex, 'f') | (Method::Vni, '2') => Tone(self::Tone::Grave),
        (Method::Telex, 's') | (Method::Vni, '1') => Tone(self::Tone::Acute),
        (Method::Telex, 'r') | (Method::Vni, '3') => Tone(self::Tone::Hook),
        (Method::Telex, 'x') | (Method::Vni, '4') => Tone(self::Tone::Tilde),
        (Method::Telex, 'j') | (Method::Vni, '5') => Tone(self::Tone::Dot),
        (Method::Telex, 'z') | (Method::Vni, '0') => ClearTone,
        (Method::Telex, 'a' | 'e' | 'o') => Hat(Some(c)),
        (Method::Vni, '6') => Hat(None),
        (Method::Telex, 'w') => Horn { horn: true, breve: true, lone_w: true },
        (Method::Vni, '7') => Horn { horn: true, breve: false, lone_w: false },
        (Method::Vni, '8') => Horn { horn: false, breve: true, lone_w: false },
        (Method::Telex, 'd') | (Method::Vni, '9') => Stroke,
        _ => return None,
    })
}

/// Result of trying a command on a word.
enum Outcome {
    /// Not applicable: type the key as a plain character.
    Plain,
    Changed,
    /// The key was repeated. The change is reverted; type the key and leave
    /// the rest of the word alone.
    Undone,
    /// Like `Undone`, but the key's character is already in the word.
    UndoneInPlace,
}

pub struct Engine {
    pub method: Method,
    pub style: ToneStyle,
    /// Give back the typed keys when a finished word is not Vietnamese.
    pub restore: bool,
    word: Word,
    /// The keys typed for this word, unless backspace made that unclear.
    raw: Option<String>,
    /// Set after an undo: the rest of the word is typed as is.
    literal: bool,
}

impl Engine {
    pub fn new(method: Method, style: ToneStyle) -> Self {
        let word = Word { letters: Vec::new(), tone: Tone::None };
        Self { method, style, restore: true, word, raw: Some(String::new()), literal: false }
    }

    /// Forget the current word.
    pub fn reset(&mut self) {
        self.word.letters.clear();
        self.word.tone = Tone::None;
        self.raw = Some(String::new());
        self.literal = false;
    }

    /// Ends the word. The action, if any, must be done before the key that
    /// ended the word reaches the app.
    pub fn finish(&mut self) -> Action {
        let shown = self.word.render(self.style);
        let action = match self.raw.take() {
            Some(raw) if self.restore && raw != shown && !self.is_vietnamese(&raw) => {
                diff(&shown, &raw)
            }
            _ => Action::Pass,
        };
        self.reset();
        action
    }

    fn is_vietnamese(&self, raw: &str) -> bool {
        let raw = raw.to_ascii_lowercase();
        if self.method == Method::Telex && english::contains(&raw) {
            return false;
        }
        // After an undo the user has already chosen the text. Without a vowel
        // it is an abbreviation, such as đc. No English word starts with dd.
        self.literal
            || !self.word.letters.iter().any(|l| is_vowel(l.base))
            || raw.starts_with("dd")
            || raw.starts_with("d9")
            || self.word.is_complete(self.method)
    }

    /// Handles a letter or digit.
    pub fn key(&mut self, c: char) -> Action {
        if let Some(raw) = &mut self.raw {
            raw.push(c);
        }
        let before = self.word.render(self.style);
        let outcome = match command(self.method, c.to_ascii_lowercase()) {
            Some(cmd) if !self.literal => self.apply(cmd, c.is_ascii_uppercase()),
            _ => Outcome::Plain,
        };
        match outcome {
            Outcome::Plain => {
                self.word.push(c);
                if !self.literal {
                    self.word.complete_uo();
                }
            }
            Outcome::Changed => {}
            Outcome::Undone => {
                self.word.push(c);
                self.literal = true;
            }
            Outcome::UndoneInPlace => self.literal = true,
        }
        let after = self.word.render(self.style);
        if after.strip_prefix(before.as_str()).is_some_and(|rest| rest.chars().eq([c])) {
            return Action::Pass;
        }
        diff(&before, &after)
    }

    pub fn backspace(&mut self) -> Action {
        let mut expected = self.word.render(self.style);
        let before = expected.clone();
        if self.word.letters.pop().is_none() {
            return Action::Pass;
        }
        expected.pop();
        self.literal = false;
        if !self.word.letters.iter().any(|l| is_vowel(l.base)) {
            self.word.tone = Tone::None;
        }
        let after = self.word.render(self.style);
        // Plain text was typed as it looks. Otherwise the keys are unknown.
        self.raw = after.is_ascii().then(|| after.clone());
        if after == expected { Action::Pass } else { diff(&before, &after) }
    }

    /// Replaces the word if the edited version is plausible Vietnamese.
    fn accept(&mut self, next: Word) -> bool {
        let ok = next.is_valid();
        if ok {
            self.word = next;
        }
        ok
    }

    fn apply(&mut self, cmd: Command, upper: bool) -> Outcome {
        let Some(shape) = self.word.shape() else { return Outcome::Plain };
        let has_vowel = shape.start < shape.end;
        match cmd {
            Command::Tone(tone) => {
                if !has_vowel {
                    return Outcome::Plain;
                }
                if self.word.tone == tone {
                    self.word.tone = Tone::None;
                    return Outcome::Undone;
                }
                let mut next = self.word.clone();
                next.tone = tone;
                if self.accept(next) { Outcome::Changed } else { Outcome::Plain }
            }
            Command::ClearTone => {
                if self.word.tone == Tone::None {
                    return Outcome::Plain;
                }
                self.word.tone = Tone::None;
                Outcome::Changed
            }
            Command::Hat(only) => self.apply_hat(shape, only),
            Command::Horn { horn, breve, lone_w } => {
                if !has_vowel {
                    return self.apply_lone_w(lone_w, upper);
                }
                self.apply_horn(shape, horn, breve)
            }
            Command::Stroke => self.apply_stroke(),
        }
    }

    fn apply_stroke(&mut self) -> Outcome {
        let Some(first) = self.word.letters.first().copied().filter(|l| l.base == 'd') else {
            return Outcome::Plain;
        };
        if first.mark == Mark::Stroke {
            self.word.letters[0].mark = Mark::None;
            return Outcome::Undone;
        }
        let mut next = self.word.clone();
        next.letters[0].mark = Mark::Stroke;
        if next.letters.len() == 1 {
            self.word = next;
            return Outcome::Changed;
        }
        if self.accept(next) { Outcome::Changed } else { Outcome::Plain }
    }

    fn apply_hat(&mut self, s: Shape, only: Option<char>) -> Outcome {
        for i in (s.start..s.end).rev() {
            let l = self.word.letters[i];
            if !matches!(l.base, 'a' | 'e' | 'o') || only.is_some_and(|c| c != l.base) {
                continue;
            }
            if l.mark == Mark::Hat {
                self.word.letters[i].mark = Mark::None;
                return Outcome::Undone;
            }
            let mut next = self.word.clone();
            next.letters[i].mark = Mark::Hat;
            // ươ + hat is uô.
            if l.base == 'o' && i > s.start && next.letters[i - 1].base == 'u' {
                next.letters[i - 1].mark = Mark::None;
            }
            if self.accept(next) {
                return Outcome::Changed;
            }
        }
        Outcome::Plain
    }

    fn apply_horn(&mut self, s: Shape, horn: bool, breve: bool) -> Outcome {
        if horn && let Some(i) = self.word.uo_pair(s) {
            let l = &self.word.letters;
            if l[i].mark != Mark::Horn || l[i + 1].mark != Mark::Horn {
                // thuở and huơ keep a plain u until something follows.
                let plain_u = l[i].mark == Mark::None
                    && l[i + 1].mark == Mark::None
                    && i + 2 == l.len()
                    && matches!(self.word.text(0, s.start).as_str(), "th" | "h" | "kh");
                let mut next = self.word.clone();
                next.letters[i].mark = if plain_u { Mark::None } else { Mark::Horn };
                next.letters[i + 1].mark = Mark::Horn;
                if self.accept(next) {
                    return Outcome::Changed;
                }
            }
        }

        let ours = |m: Mark| horn && m == Mark::Horn || breve && m == Mark::Breve;
        if (s.start..s.end).any(|i| ours(self.word.letters[i].mark)) {
            let last = self.word.letters.len() - 1;
            if self.word.letters[last].from_w {
                let l = &mut self.word.letters[last];
                (l.base, l.mark, l.from_w) = ('w', Mark::None, false);
                return Outcome::UndoneInPlace;
            }
            for l in &mut self.word.letters[s.start..s.end] {
                if ours(l.mark) {
                    l.mark = Mark::None;
                }
            }
            return Outcome::Undone;
        }

        for i in (s.start..s.end).rev() {
            let mark = match self.word.letters[i].base {
                'a' if breve => Mark::Breve,
                'o' | 'u' if horn => Mark::Horn,
                _ => continue,
            };
            let mut next = self.word.clone();
            next.letters[i].mark = mark;
            if self.accept(next) {
                return Outcome::Changed;
            }
        }
        Outcome::Plain
    }

    /// Telex `w` right after a consonant is ư (`tw` → `tư`). At the start of
    /// a word it stays `w`, so words like "windows" can be typed.
    fn apply_lone_w(&mut self, lone_w: bool, upper: bool) -> Outcome {
        if !lone_w || self.word.letters.is_empty() {
            return Outcome::Plain;
        }
        let mut next = self.word.clone();
        next.letters.push(Letter { base: 'u', mark: Mark::Horn, upper, from_w: true });
        // "qu" + ư is not a syllable even though the parts look fine.
        if next.letters[0].base == 'q' {
            return Outcome::Plain;
        }
        if self.accept(next) { Outcome::Changed } else { Outcome::Plain }
    }
}

fn diff(before: &str, after: &str) -> Action {
    let common = before.chars().zip(after.chars()).take_while(|(a, b)| a == b).count();
    Action::Replace {
        delete: before.chars().count() - common,
        insert: after.chars().skip(common).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Types `keys` (`<` is backspace, space ends the word) and returns the
    /// text an editor would show after applying every action.
    fn type_with(mut e: Engine, keys: &str) -> String {
        let mut screen = String::new();
        for c in keys.chars() {
            let action = match c {
                '<' => e.backspace(),
                ' ' => {
                    if let Action::Replace { delete, insert } = e.finish() {
                        for _ in 0..delete {
                            screen.pop();
                        }
                        screen.push_str(&insert);
                    }
                    Action::Pass
                }
                _ => e.key(c),
            };
            match action {
                Action::Pass if c == '<' => {
                    screen.pop();
                }
                Action::Pass => screen.push(c),
                Action::Replace { delete, insert } => {
                    for _ in 0..delete {
                        screen.pop();
                    }
                    screen.push_str(&insert);
                }
            }
        }
        screen
    }

    fn telex(keys: &str) -> String {
        type_with(Engine::new(Method::Telex, ToneStyle::Traditional), keys)
    }

    fn vni(keys: &str) -> String {
        type_with(Engine::new(Method::Vni, ToneStyle::Traditional), keys)
    }

    fn check(f: fn(&str) -> String, cases: &[(&str, &str)]) {
        for (keys, want) in cases {
            assert_eq!(&f(keys), want, "typing {keys:?}");
        }
    }

    #[test]
    fn telex_words() {
        check(
            telex,
            &[
                ("tieengs Vieetj", "tiếng Việt"),
                ("vietej", "việt"),
                ("vietje", "việt"),
                ("dduwowngf", "đường"),
                ("dduwongf", "đường"),
                ("dduongwf", "đường"),
                ("duongwf", "dường"),
                ("nguwowif", "người"),
                ("nguoiwf", "người"),
                ("ruwowuj", "rượu"),
                ("huouw", "hươu"),
                ("thuowr", "thuở"),
                ("thuowng", "thương"),
                ("muaw", "mưa"),
                ("muwa", "mưa"),
                ("tw", "tư"),
                ("nhwngx", "những"),
                ("khoong", "không"),
                ("hoawcj", "hoặc"),
                ("xoawn", "xoăn"),
                ("quaanf", "quần"),
                ("quyeets", "quyết"),
                ("quys", "quý"),
                ("quoocs", "quốc"),
                ("gif", "gì"),
                ("gias", "giá"),
                ("giuwax", "giữa"),
                ("nghieeng", "nghiêng"),
                ("khuyru", "khuỷu"),
                ("ngoanf", "ngoàn"),
                ("tuana", "tuân"),
                ("dangd", "đang"),
                ("ddawks", "đắk"),
                ("yeeu", "yêu"),
                ("uoongs", "uống"),
                ("ngoeo", "ngoeo"),
                ("cuoocj", "cuộc"),
            ],
        );
    }

    #[test]
    fn telex_undo_and_clear() {
        check(
            telex,
            &[
                ("ass", "as"),
                ("asss", "ass"),
                ("aaa", "aa"),
                ("aww", "aw"),
                ("tww", "tw"),
                ("ddd", "dd"),
                ("asz", "a"),
                ("asf", "à"),
                ("uoww", "uow"),
            ],
        );
    }

    #[test]
    fn plain_words_are_left_alone() {
        for w in ["class", "windows", "Windows", "world", "string", "process", "zoo", "blog", "css"]
        {
            assert_eq!(telex(w), w);
        }
        for w in ["mp3", "h2o", "x86", "2026"] {
            assert_eq!(vni(w), w);
            assert_eq!(telex(w), w);
        }
        // No falling tone on a syllable that ends in a stop.
        assert_eq!(telex("batf"), "batf");
    }

    #[test]
    fn vni_words() {
        check(
            vni,
            &[
                ("tie6ng1 Vie6t5", "tiếng Việt"),
                ("viet65", "việt"),
                ("d9u7o7ng2", "đường"),
                ("d9uong72", "đường"),
                ("nguoi72", "người"),
                ("a8n", "ăn"),
                ("hoa8c5", "hoặc"),
                ("quoc61", "quốc"),
                ("a11", "a1"),
                ("a66", "a6"),
                ("a10", "a"),
                ("d99", "d9"),
            ],
        );
    }

    #[test]
    fn tone_moves_with_the_word() {
        check(telex, &[("hoas", "hóa"), ("hoasn", "hoán"), ("hoasn<", "hóa"), ("thuys", "thúy")]);
        let modern = |k| type_with(Engine::new(Method::Telex, ToneStyle::Modern), k);
        assert_eq!(modern("hoaf"), "hoà");
        assert_eq!(modern("thuys"), "thuý");
        assert_eq!(modern("muaf"), "mùa");
    }

    #[test]
    fn backspace() {
        check(
            telex,
            &[
                ("vieetj<", "việ"),
                ("vieetj<<<<", ""),
                ("vieetj<<<<<a", "a"),
                ("as<s", "s"),
                ("as<as", "á"),
                ("ass<s", "á"),
                ("dduwowngf<<", "đườ"),
            ],
        );
    }

    #[test]
    fn capitals() {
        check(
            telex,
            &[
                ("VIEETJ", "VIỆT"),
                ("DDaf", "Đà"),
                ("Ddaf", "Đà"),
                ("DDUWOWNGF", "ĐƯỜNG"),
                ("TW", "TƯ"),
                ("Asn", "Án"),
            ],
        );
    }

    /// The usual way to type a word: marks at once, the tone at the end.
    fn keys_for(word: &str, method: Method) -> String {
        let telex = method == Method::Telex;
        let mut keys = String::new();
        let mut tone_key = None;
        for c in word.chars() {
            let (row, tone) = VOWELS
                .iter()
                .find_map(|r| Some((r, r.chars().position(|v| v == c)?)))
                .map_or((None, 0), |(r, t)| (r.chars().next(), t));
            let base = row.unwrap_or(c);
            let marked = match (base, telex) {
                ('ă', true) => "aw",
                ('â', true) => "aa",
                ('ê', true) => "ee",
                ('ô', true) => "oo",
                ('ơ', true) => "ow",
                ('ư', true) => "uw",
                ('đ', true) => "dd",
                ('ă', false) => "a8",
                ('â', false) => "a6",
                ('ê', false) => "e6",
                ('ô', false) => "o6",
                ('ơ', false) => "o7",
                ('ư', false) => "u7",
                ('đ', false) => "d9",
                _ => "",
            };
            if marked.is_empty() {
                keys.push(base);
            }
            keys.push_str(marked);
            if tone > 0 {
                tone_key = if telex { " fsrxj" } else { " 21345" }.chars().nth(tone);
            }
        }
        keys.extend(tone_key);
        keys
    }

    #[test]
    fn common_vietnamese_words_are_kept() {
        let mut wrong = Vec::new();
        for word in include_str!("testdata.txt").split_whitespace() {
            for method in [Method::Telex, Method::Vni] {
                let keys = keys_for(word, method) + " ";
                let got = type_with(Engine::new(method, ToneStyle::Traditional), &keys);
                if got.trim_end() != word {
                    wrong.push(format!("{keys}-> {got}(want {word})"));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn listed_english_words_are_restored() {
        let mut needless = Vec::new();
        for word in english::words() {
            assert_eq!(telex(&format!("{word} ")).trim_end(), *word);
            let mut e = Engine::new(Method::Telex, ToneStyle::Traditional);
            e.restore = false;
            if type_with(e, word) == *word {
                needless.push(word);
            }
        }
        assert!(needless.is_empty(), "these never change: {needless:?}");
    }

    #[test]
    fn other_english_words_are_restored() {
        let words = "keep data boot user server google software window windows design desk risk \
            basic cafe series twitter swim law raw aws ios exam exit expert next text sort art \
            after are base case use users nice part version video radio music house visit size \
            project order power view deadline feedback review school cool week meet need good \
            book look food feel deep week meeting download upload update file folder open close \
            save print search result report email website internet computer keyboard mouse \
            screen game player level score team chat voice stream live support help please thanks \
            thank you what when where which who why will would could should have has not and but";
        let mut wrong = Vec::new();
        for word in words.split_whitespace() {
            let got = telex(&format!("{word} "));
            if got.trim_end() != word {
                wrong.push(format!("{word} -> {got}"));
            }
        }
        // The usual keys for há.
        assert_eq!(wrong, ["has -> há "]);
    }

    #[test]
    fn restoring_respects_what_the_user_did() {
        check(
            telex,
            &[
                ("Test TEST ", "Test TEST "),
                ("tets ", "tét "),
                ("tesst ", "test "),
                ("ddc ddt ", "đc đt "),
                ("dduowc ", "đươc "),
                ("keeps<<<<<best ", "best "),
                ("aw aa ", "ă â "),
            ],
        );
        check(vni, &[("mo6t test keep ", "môt test keep "), ("covid19 ", "covid19 ")]);
        let mut off = Engine::new(Method::Telex, ToneStyle::Traditional);
        off.restore = false;
        assert_eq!(type_with(off, "test "), "tét ");
    }
}
