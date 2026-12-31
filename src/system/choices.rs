//! What was opened after typing what in the Start panel, so that it comes first the next time. Stays on this PC, in
//! `choices.txt`: one line for each, the latest last, as count, launch and what was typed.

use std::path::PathBuf;

/// A few kilobytes.
const MOST: usize = 300;
/// Counting no further lets a new habit win soon.
const ENOUGH: u32 = 5;

#[derive(Default)]
pub struct Choices(Vec<Choice>);

struct Choice {
    count: u32,
    launch: String,
    query: String,
}

fn file() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"my-taskbar\choices.txt")
}

/// Case and what is between the words do not matter.
fn plain(query: &str) -> String {
    super::start::words(query).join(" ").to_lowercase()
}

impl Choices {
    pub fn load() -> Choices {
        // Tests neither see nor change those of the user.
        Self::parse(&if cfg!(test) { String::new() } else { std::fs::read_to_string(file()).unwrap_or_default() })
    }

    fn parse(text: &str) -> Choices {
        Choices(text.lines().filter_map(|l| {
            let mut parts = l.splitn(3, '\t');
            let count = parts.next()?.parse().ok()?;
            Some(Choice { count, launch: parts.next()?.into(), query: parts.next()?.into() })
        }).collect())
    }

    fn text(&self) -> String {
        self.0.iter().map(|c| format!("{}\t{}\t{}\n", c.count, c.launch, c.query)).collect()
    }

    /// `launch` was opened after typing `query`.
    pub fn add(&mut self, query: &str, launch: &str) {
        let query = plain(query);
        if query.is_empty() || launch.contains(['\t', '\n', '\r']) {
            return;
        }
        let before = self.0.iter().find(|c| c.query == query && c.launch == launch).map_or(0, |c| c.count);
        // What was opened for the same until now counts a little less.
        self.0.iter_mut().filter(|c| c.query == query).for_each(|c| c.count = c.count.saturating_sub(1));
        self.0.retain(|c| c.count > 0 && !(c.query == query && c.launch == launch));
        self.0.push(Choice { count: (before + 1).min(ENOUGH), launch: launch.into(), query });
        let old = self.0.len().saturating_sub(MOST);
        self.0.drain(..old);
        if !cfg!(test) {
            let _ = std::fs::create_dir_all(file().parent().unwrap());
            if let Err(e) = std::fs::write(file(), self.text()) {
                eprintln!("choices: {e}");
            }
        }
    }

    /// How much speaks for `launch` after typing `query`, 0 if nothing does.
    pub fn weight(&self, query: &str, launch: &str) -> u32 {
        let query = plain(query);
        self.0.iter().filter(|c| c.launch == launch).map(|c| match () {
            _ if c.query == query => c.count * 100,
            // On the way there, or beyond it. One letter alone says too little.
            _ if query.chars().count().min(c.query.chars().count()) > 1 && (c.query.starts_with(&query) || query.starts_with(&c.query)) => c.count,
            _ => 0,
        }).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn habits() {
        let mut c = Choices::default();
        c.add(" Pho ", "photoshop");
        assert!(c.weight("pho", "photoshop") > c.weight("ph", "photoshop") && c.weight("ph", "photoshop") > 0 && c.weight("photo", "photoshop") > 0);
        assert_eq!((c.weight("p", "photoshop"), c.weight("pho", "photos"), c.weight("", "photoshop")), (0, 0, 0));
        // Years of one habit, then another.
        (0..50).for_each(|_| c.add("pho", "photoshop"));
        (0..4).for_each(|_| c.add("pho", "photos"));
        assert!(c.weight("pho", "photos") > c.weight("pho", "photoshop"));
        let again = Choices::parse(&c.text());
        assert_eq!(again.text(), c.text());
        assert!(Choices::parse("x\ty\n\n5\tonly").0.is_empty(), "nonsense in the file is left out");
        (0..400).for_each(|i| c.add(&format!("q{i}"), "x"));
        assert!(c.0.len() == MOST && c.weight("q399", "x") > 0 && c.weight("q0", "x") == 0);
    }
}
