//! How well a tab matches what's typed in ⌘P (canvas v3-bm).
//!
//! Open and closed tabs are ranked in one list by *where* the words match: a title beats a
//! branch, which beats a sentence in a prompt. One fuzzy score over everything known about a
//! tab can't tell those apart: an exact title scored the same as its words deep in a prompt.

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

/// Best first. A better level always wins; being open only decides within one.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Level {
    /// The title, the branch or a PR number is what was typed.
    Exact,
    /// Every word starts a word of the title.
    Title,
    /// Every word is in the title, project, branch or PRs.
    Names,
    /// Every word is there, some only in the recap, prompt, activity or path.
    Text,
    /// Only the letters are there, in order. Shown when nothing matches better.
    Letters,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Title,
    Name,
    Text,
}

#[derive(Clone)]
struct Field {
    kind: Kind,
    /// The row's tag when a match is here ("branch", "recap"...).
    tag: &'static str,
    text: String,
    lower: String,
}

/// What a tab can be found by.
#[derive(Clone, Default)]
pub struct Doc {
    fields: Vec<Field>,
}

/// What was typed, split into words.
pub struct Query {
    whole: String,
    words: Vec<String>,
    raw: String,
}

/// Why a tab is in the list: the field to name in its tag, and that field's text around the
/// match when nothing on the row's first line shows it.
#[derive(Default, Debug, PartialEq)]
pub struct Why {
    pub tag: Option<&'static str>,
    pub quote: Option<String>,
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether `word` starts a word somewhere in `text` (both lowercase).
fn starts_word(text: &str, word: &str) -> bool {
    let head_is_symbol = !word.chars().next().is_some_and(char::is_alphanumeric);
    text.match_indices(word).any(|(at, _)| head_is_symbol || !text[..at].chars().next_back().is_some_and(char::is_alphanumeric))
}

impl Query {
    pub fn new(raw: &str) -> Self {
        let words: Vec<String> = raw
            .split_whitespace()
            .map(|w| {
                let w = w.to_lowercase();
                // "PR123" and "pr#123" find "#123", how PRs are written in the docs.
                match w.strip_prefix("pr").map(|n| n.trim_start_matches('#')) {
                    Some(n) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => format!("#{n}"),
                    _ => w,
                }
            })
            .collect();
        Self { whole: words.join(" "), words, raw: raw.to_string() }
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// The words to light up, as `setup::highlights` takes them.
    pub fn marks(&self) -> &str {
        &self.whole
    }
}

impl Doc {
    fn push(&mut self, kind: Kind, tag: &'static str, text: &str) {
        let text = one_line(text);
        if !text.is_empty() {
            self.fields.push(Field { kind, tag, lower: text.to_lowercase(), text });
        }
    }
    pub fn title(mut self, text: &str) -> Self {
        self.push(Kind::Title, "title", text);
        self
    }
    /// A short label: project, branch, PRs.
    pub fn name(mut self, tag: &'static str, text: &str) -> Self {
        self.push(Kind::Name, tag, text);
        self
    }
    /// Longer text: recap, prompt, activity, path.
    pub fn text(mut self, tag: &'static str, text: &str) -> Self {
        self.push(Kind::Text, tag, text);
        self
    }

    /// How well this tab matches by words; None when some word isn't there.
    pub fn level(&self, q: &Query) -> Option<Level> {
        if q.is_empty() {
            return None;
        }
        let number = q.whole.trim_start_matches('#');
        let number = (!number.is_empty() && number.chars().all(|c| c.is_ascii_digit())).then_some(number);
        let exact = self.fields.iter().any(|f| match f.tag {
            "title" | "branch" => f.lower == q.whole,
            "PR" if f.kind == Kind::Name => number.is_some_and(|n| f.lower.split_whitespace().any(|w| w.strip_prefix('#') == Some(n))),
            _ => false,
        });
        if exact {
            return Some(Level::Exact);
        }
        q.words.iter().map(|w| self.word_level(w)).try_fold(Level::Title, |a, l| l.map(|l| a.max(l)))
    }

    fn word_level(&self, w: &str) -> Option<Level> {
        let has = |k: Kind| self.fields.iter().any(move |f| f.kind == k && f.lower.contains(w));
        if self.fields.iter().any(|f| f.kind == Kind::Title && starts_word(&f.lower, w)) {
            Some(Level::Title)
        } else if has(Kind::Title) || has(Kind::Name) {
            Some(Level::Names)
        } else if self.fields.iter().any(|f| f.kind == Kind::Text && in_text(&f.lower, w)) {
            Some(Level::Text)
        } else {
            None
        }
    }

    /// For the closest matches: how well the letters fit the title, project and branch.
    /// Longer text would match almost anything.
    fn letters(&self, p: &Pattern, m: &mut Matcher, buf: &mut Vec<char>) -> Option<u32> {
        let names = self.fields.iter().filter(|f| f.kind != Kind::Text && f.tag != "PR").map(|f| f.text.as_str()).collect::<Vec<_>>().join(" ");
        p.score(Utf32Str::new(&names, buf), m)
    }

    /// The field the match is in, and its text around it unless the title, project and branch
    /// already show every word.
    pub fn why(&self, q: &Query) -> Why {
        if self.level(q).is_none() {
            return Why::default();
        }
        let shown = |f: &Field| f.kind != Kind::Text && f.tag != "PR";
        // The word that says most: the first the title doesn't have.
        let Some(w) = q.words.iter().find(|w| !self.fields.iter().any(|f| f.kind == Kind::Title && f.lower.contains(w.as_str()))) else {
            return Why { tag: Some("title"), quote: None };
        };
        let hidden: Vec<&String> = q.words.iter().filter(|w| !self.fields.iter().any(|f| shown(f) && f.lower.contains(w.as_str()))).collect();
        if hidden.is_empty() {
            let f = self.fields.iter().find(|f| shown(f) && f.lower.contains(w.as_str()));
            return Why { tag: f.map(|f| f.tag), quote: None };
        }
        // The field with the most of the words the first line doesn't show.
        let mut best: Option<(usize, &Field)> = None;
        for f in self.fields.iter().filter(|f| !shown(f)) {
            let n = hidden.iter().filter(|w| f.lower.contains(w.as_str())).count();
            if n > best.map_or(0, |b| b.0) {
                best = Some((n, f));
            }
        }
        let Some((_, f)) = best else { return Why::default() };
        Why { tag: Some(f.tag), quote: Some(quote(f, &hidden)) }
    }
}

/// One or two letters are in every sentence: in long text they must start a word.
fn in_text(text: &str, w: &str) -> bool {
    if w.chars().count() < 3 { starts_word(text, w) } else { text.contains(w) }
}

/// "Prompt: …why the billing export job fails at night…": the field from a little before the
/// first match.
fn quote(f: &Field, words: &[&String]) -> String {
    const BEFORE: usize = 24;
    const LEN: usize = 78;
    let label = match f.tag {
        "PR" => "PR",
        "now" => "Now",
        "recap" => "Recap",
        "goal" => "Goal",
        "prompt" => "Prompt",
        "output" => "Output",
        "path" => "Path",
        t => t,
    };
    // Lowercasing can shift bytes outside ASCII: count characters instead.
    let at = words.iter().filter_map(|w| f.lower.find(w.as_str())).min().map_or(0, |b| f.lower[..b].chars().count());
    let chars: Vec<char> = f.text.chars().collect();
    let mut from = at.min(chars.len()).saturating_sub(BEFORE);
    if at < BEFORE + 8 {
        from = 0;
    } else {
        // Start at a word.
        from = (from.max(1)..=at.min(chars.len())).find(|&i| chars[i - 1] == ' ').unwrap_or(from);
    }
    let mut to = (from + LEN).min(chars.len());
    if to < chars.len() {
        // End after a word.
        to = (from + LEN / 2..to).rev().find(|&i| chars[i] == ' ').unwrap_or(to);
    }
    let body: String = chars[from..to].iter().collect();
    format!("{label}: {}{body}{}", if from > 0 { "…" } else { "" }, if to < chars.len() { "…" } else { "" })
}

/// (level, letter score, index) for every doc that matches, words or letters.
pub fn search<'a>(q: &Query, docs: impl Iterator<Item = &'a Doc>) -> Vec<(Level, u32, usize)> {
    if q.is_empty() {
        return Vec::new();
    }
    let pattern = Pattern::parse(&q.raw, CaseMatching::Ignore, Normalization::Smart);
    let mut m = Matcher::new(Config::DEFAULT);
    let mut buf = Vec::new();
    docs.enumerate()
        .filter_map(|(i, d)| match d.level(q) {
            Some(l) => Some((l, 0, i)),
            None => d.letters(&pattern, &mut m, &mut buf).map(|s| (Level::Letters, s, i)),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(title: &str) -> Doc {
        Doc::default().title(title)
    }
    fn level(d: &Doc, q: &str) -> Option<Level> {
        d.level(&Query::new(q))
    }

    #[test]
    fn a_title_beats_the_same_words_in_a_prompt() {
        let export = doc("Billing export").name("project", "billing-api").name("branch", "feat/csv-export");
        let nightly = doc("Nightly sync failures").name("project", "data-jobs").text("prompt", "Look at why the billing export job fails at night");
        assert_eq!(level(&export, "billing export"), Some(Level::Exact));
        assert_eq!(level(&export, "Billing  EXPORT "), Some(Level::Exact));
        assert_eq!(level(&export, "feat/csv-export"), Some(Level::Exact));
        assert_eq!(level(&export, "exp bil"), Some(Level::Title));
        assert_eq!(level(&doc("Export invoices to CSV").name("project", "billing-api"), "billing export"), Some(Level::Names));
        assert_eq!(level(&nightly, "billing export"), Some(Level::Text));
        // The middle of a title word is weaker than its start.
        assert_eq!(level(&export, "port"), Some(Level::Names));
        // Letters scattered through a sentence are no match by words.
        let login = doc("Fix login redirect").text("prompt", "look into adding a link on the page, then explore ports");
        assert_eq!(level(&login, "billing export"), None);
        assert_eq!(level(&login, "li"), Some(Level::Text));
        assert_eq!(level(&login, "og"), Some(Level::Names));
        assert_eq!(level(&login, "xp"), None, "two letters inside a word of long text");
        assert_eq!(level(&login, "  "), None);
    }

    #[test]
    fn pr_numbers() {
        let d = doc("Charts").name("PR", "#418 Migrate charts").text("PR", "#77");
        for q in ["418", "#418", "PR418", "pr#418"] {
            assert_eq!(level(&d, q), Some(Level::Exact), "{q}");
        }
        assert_eq!(level(&d, "41"), Some(Level::Names));
        // A PR it only mentioned.
        assert_eq!(level(&d, "#77"), Some(Level::Text));
    }

    #[test]
    fn letters_find_short_forms_in_names_only() {
        let docs = [doc("Billing export"), doc("Fix login").text("prompt", "big lights go exploring")];
        let q = Query::new("blgexp");
        let r = search(&q, docs.iter());
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].0, r[0].2), (Level::Letters, 0));
    }

    #[test]
    fn says_why() {
        let d = doc("Nightly sync").name("project", "billing").text("prompt", "Please take a careful look at why the export job fails at night");
        let why = |q: &str| d.why(&Query::new(q));
        assert_eq!(why("sync"), Why { tag: Some("title"), quote: None });
        assert_eq!(why("sync billing"), Why { tag: Some("project"), quote: None });
        let w = why("billing export");
        assert_eq!(w.tag, Some("prompt"));
        assert_eq!(w.quote.as_deref(), Some("Prompt: …careful look at why the export job fails at night"));
        assert_eq!(why("nope"), Why::default());
        // Characters whose lowercase is longer don't split.
        let d = doc("x").text("recap", &format!("{} export", "İ".repeat(60)));
        assert!(d.why(&Query::new("export")).quote.unwrap().contains("export"));
    }
}
