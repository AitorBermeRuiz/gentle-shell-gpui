//! A short title for a conversation, written by a model from the first
//! prompt (as Tern names its tabs): the prompt asked and the reply cleaned
//! up into one line.

/// The longest title kept; a longer reply is cut at a word.
pub const MAX_CHARS: usize = 60;

/// What to ask the model for the title of a conversation that starts with
/// `prompt` (cut to its first 2000 characters).
pub fn prompt(prompt: &str) -> String {
    let prompt: String = prompt.chars().take(2000).collect();
    format!(
        "Write a title for a chat that starts with the message below: 2 to 6 words, \
         in the same language as the message, naming its topic as a short noun phrase \
         (\"Historia del Imperio Romano\", \"Review open pull requests\"), with correct \
         spelling and accents, not a copy of the message. Reply with the title only: no \
         quotes, no trailing punctuation, no commentary.\n\n<message>\n{prompt}\n</message>\n"
    )
}

/// The title in a model's reply: its first non-empty line, without a
/// `Title:` label, code fences, wrapping quotes or a trailing period, cut to
/// [`MAX_CHARS`] at a word. `None` when nothing is left.
pub fn parse(reply: &str) -> Option<String> {
    let line = reply
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("```"))?;
    let line = line
        .strip_prefix("Title:")
        .or_else(|| line.strip_prefix("title:"))
        .unwrap_or(line)
        .trim();
    let quotes = |c: char| matches!(c, '"' | '\'' | '`' | '“' | '”' | '«' | '»' | '*');
    let line = line
        .trim_matches(quotes)
        .trim()
        .trim_end_matches(['.', '!', '?', ':', ';'])
        .trim_matches(quotes)
        .trim();
    let words: Vec<&str> = line.split_whitespace().collect();
    let mut title = String::new();
    for word in words {
        let next = if title.is_empty() {
            word.chars().count()
        } else {
            title.chars().count() + 1 + word.chars().count()
        };
        if next > MAX_CHARS {
            break;
        }
        if !title.is_empty() {
            title.push(' ');
        }
        title.push_str(word);
    }
    (!title.is_empty()).then_some(title)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reply_becomes_one_clean_line() {
        assert_eq!(
            parse("Significado de la revolución").as_deref(),
            Some("Significado de la revolución")
        );
        assert_eq!(
            parse("\n\"Review open pull requests.\"\n").as_deref(),
            Some("Review open pull requests")
        );
        assert_eq!(
            parse("Title: **Monad basics**\nSome commentary").as_deref(),
            Some("Monad basics")
        );
        assert_eq!(
            parse("```\nFix login bug\n```").as_deref(),
            Some("Fix login bug")
        );
        assert_eq!(parse("  \n \"\" \n"), None);
    }

    #[test]
    fn a_long_reply_is_cut_at_a_word() {
        let long = "word ".repeat(40);
        let title = parse(&long).unwrap();
        assert!(title.chars().count() <= MAX_CHARS);
        assert!(title.split(' ').all(|w| w == "word"));
    }

    #[test]
    fn a_huge_first_message_is_capped() {
        assert!(prompt(&"x".repeat(50_000)).len() < 2500);
    }
}
