//! What was said, in the pieces a person would choose between.

use crate::breaks;
use crate::pace::ends_sentence;
use crate::whisper::Word;

/// The words `from..to`, one after the other, that make one thing said.
#[derive(Clone, Debug, PartialEq)]
pub struct Sentence {
    pub from: usize,
    pub to: usize,
    pub start: f64,
    pub end: f64,
    pub text: String,
}

/// `words` as sentences: to the mark that ends one, or to a rest where the listener wrote none. One
/// that goes on for more than `longest` seconds is divided at its commas and rests.
pub fn sentences(words: &[Word], language: &str, longest: f64) -> Vec<Sentence> {
    let mut out = vec![];
    let mut from = 0;
    for i in 0..words.len() {
        let rest = words
            .get(i + 1)
            .map_or(f64::INFINITY, |n| n.start - words[i].end);
        if ends_sentence(&words[i].text) || rest > 1.0 {
            divide(words, language, from, i + 1, longest, &mut out);
            from = i + 1;
        }
    }
    out
}

fn divide(
    words: &[Word],
    language: &str,
    from: usize,
    to: usize,
    longest: f64,
    out: &mut Vec<Sentence>,
) {
    if from >= to {
        return;
    }
    if words[to - 1].end - words[from].start > longest && to - from > 3 {
        // the best place near the middle: after a comma, at the longest rest
        let (a, b) = (from + (to - from) / 4, to - (to - from) / 4);
        let rest = |i: usize| words[i + 1].start - words[i].end;
        let good = |i: usize| {
            rest(i)
                + if words[i].text.ends_with([',', ';', ':', '、', '，']) {
                    0.5
                } else {
                    0.0
                }
        };
        if let Some(k) = (a..b.min(to - 1)).max_by(|x, y| good(*x).total_cmp(&good(*y))) {
            divide(words, language, from, k + 1, longest, out);
            divide(words, language, k + 1, to, longest, out);
            return;
        }
    }
    let part = &words[from..to];
    out.push(Sentence {
        from,
        to,
        start: part[0].start,
        end: part[part.len() - 1].end,
        text: text(part, language),
    });
}

/// Words as they are read in a line.
pub fn text(words: &[Word], language: &str) -> String {
    let unspaced = breaks::unspaced(language);
    let mut t = String::new();
    for w in words {
        let latin = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
        if !t.is_empty() && (!unspaced || (latin(t.chars().last()) && latin(w.text.chars().next())))
        {
            t.push(' ');
        }
        t.push_str(&w.text);
    }
    t
}

/// `1-4,7` as numbers from 1 to `most`; what is wrong with it, otherwise.
pub fn numbers(list: &str, most: usize) -> Result<Vec<usize>, String> {
    let mut out = vec![];
    for part in list.split([',', ' ']).filter(|p| !p.is_empty()) {
        let one = |t: &str| {
            t.trim()
                .parse::<usize>()
                .ok()
                .filter(|n| (1..=most).contains(n))
                .ok_or_else(|| format!("{t:?} is not a sentence: they are numbered 1 to {most}"))
        };
        match part.split_once('-') {
            Some((a, b)) => {
                let (a, b) = (one(a)?, one(b)?);
                if a > b {
                    return Err(format!("{part:?} runs backwards"));
                }
                out.extend(a..=b);
            }
            None => out.push(one(part)?),
        }
    }
    if out.is_empty() {
        return Err("no sentence is named".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str) -> Vec<Word> {
        text.split(' ')
            .enumerate()
            .map(|(i, w)| Word {
                text: w.into(),
                start: i as f64 * 0.4,
                end: i as f64 * 0.4 + 0.3,
                sure: 1.0,
            })
            .collect()
    }

    #[test]
    fn a_sentence_ends_at_its_mark_or_at_a_rest() {
        let mut w = said("Hello there. This is one thing we say");
        for x in &mut w[6..] {
            x.start += 2.0;
            x.end += 2.0;
        }
        let s = sentences(&w, "en", 20.0);
        let t: Vec<&str> = s.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(t, ["Hello there.", "This is one thing", "we say"]);
        assert_eq!((s[1].from, s[1].to), (2, 6));
    }

    #[test]
    fn one_that_never_ends_is_divided_at_a_comma() {
        let s = sentences(&said("one two three four, five six seven eight"), "en", 2.0);
        assert_eq!(s[0].text, "one two three four,");
        assert_eq!(s.iter().map(|s| s.to - s.from).sum::<usize>(), 8);
    }

    #[test]
    fn the_numbers_of_sentences_are_read() {
        assert_eq!(numbers("1-3,6", 8).unwrap(), [1, 2, 3, 6]);
        assert_eq!(numbers("5, 2", 8).unwrap(), [5, 2]);
        assert!(numbers("9", 8).is_err() && numbers("3-1", 8).is_err() && numbers("", 8).is_err());
        assert!(numbers("two", 8).unwrap_err().contains("1 to 8"));
    }
}
