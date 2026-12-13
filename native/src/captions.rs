use super::protocol::Caption;
use motarjem_whisper::Word;

// Preserve word timestamps while giving the translator longer, sentence-level context.
pub fn phrases(words: Vec<Word>, translating: bool) -> Vec<Caption> {
    let (seconds, limit) = if translating { (12., 170) } else { (5., 48) };
    let mut cues = Vec::new();
    let mut text = String::new();
    let mut start = 0.;
    let mut end = 0.;
    let mut count = 0;
    let flush = |cues: &mut Vec<Caption>, text: &mut String, start: f64, end: f64| {
        if !text.trim().is_empty() {
            let from =
                ((start * 1000.).round_ties_even() as u64).max(cues.last().map_or(0, |c| c.end));
            cues.push(Caption {
                start: from,
                end: ((end * 1000.).round_ties_even() as u64).max(from + 10),
                text: text.trim().into(),
            });
        }
        text.clear();
    };
    for word in words {
        let len = word.text.chars().count();
        if !text.is_empty()
            && (word.start - end > 0.65 || word.end - start > seconds || count + len > limit)
        {
            flush(&mut cues, &mut text, start, end);
        }
        if text.is_empty() {
            start = word.start;
            count = 0;
        }
        text.push_str(&word.text);
        count += len;
        end = word.end;
        if text.trim_end().ends_with(['.', '!', '?', '؟', '؛']) {
            flush(&mut cues, &mut text, start, end);
        }
    }
    flush(&mut cues, &mut text, start, end);
    cues
}

pub fn split(cue: Caption) -> Vec<Caption> {
    let duration = cue.end - cue.start;
    if duration < 1200 || cue.text.chars().count() <= 48 {
        return vec![cue];
    }
    let mut groups = Vec::<String>::new();
    let mut current = String::new();
    for word in cue.text.split_whitespace() {
        let n = current.chars().count();
        if n > 0
            && (n + word.chars().count() >= 48
                || n >= 22 && current.ends_with(['،', '؛', '.', '؟']))
        {
            groups.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    if let Some(last) = groups.last_mut().filter(|_| current.chars().count() < 9) {
        last.push(' ');
        last.push_str(&current);
    } else {
        groups.push(current);
    }
    let total = groups.iter().map(|s| s.chars().count()).sum::<usize>();
    let mut count = 0;
    let mut start = cue.start;
    groups
        .into_iter()
        .map(|text| {
            count += text.chars().count();
            let end = cue.start
                + (duration as f64 * count as f64 / total as f64).round_ties_even() as u64;
            let c = Caption { start, end, text };
            start = end;
            c
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn persian_phrases_do_not_overlap() {
        let words = [(0., 1., " سلام؟"), (0.95, 1.4, " خوبی"), (2.2, 2.5, " بله")].map(
            |(start, end, text)| Word {
                start,
                end,
                text: text.into(),
            },
        );
        let cues = phrases(words.to_vec(), false);
        assert_eq!(cues.len(), 3);
        assert_eq!(cues[1].start, 1000);
        assert_eq!(cues[0].text, "سلام؟");
    }
    #[test]
    fn split_preserves_span_and_counts_unicode_scalars() {
        let cue = Caption {
            start: 50,
            end: 4000,
            text: "سلام دنیا، این یک جملهٔ آزمایشی است و این هم یک جملهٔ دیگر است.".into(),
        };
        let parts = split(cue.clone());
        assert_eq!(parts.len(), 2);
        assert_eq!(
            (parts[0].start, parts[0].end, parts[1].end),
            (50, parts[1].start, 4000)
        );
        assert_eq!(format!("{} {}", parts[0].text, parts[1].text), cue.text);
    }
}
