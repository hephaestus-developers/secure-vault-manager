//! Replaces secret values in a program's output. This guards against accidents such as a
//! password in a log; a program that means to leak a value can always encode it.

const MASK: &[u8] = b"<concealed by svm>";
/// Shorter values would also hide ordinary text.
const MIN_LEN: usize = 4;

/// Masks a stream that arrives in pieces.
pub struct Masker {
    /// Longest first, so that a value wins over another that it starts with.
    secrets: Vec<Vec<u8>>,
    /// Bytes that may be the beginning of a secret.
    held: Vec<u8>,
}

impl Masker {
    pub fn new<'a>(values: impl IntoIterator<Item = &'a str>) -> Self {
        let mut secrets: Vec<Vec<u8>> = Vec::new();
        for value in values {
            let value = value.trim_end_matches(['\r', '\n']);
            secrets.push(value.into());
            // A key file is often printed line by line.
            if value.contains('\n') {
                let lines = value.lines().map(str::trim).filter(|l| l.len() >= 16);
                secrets.extend(lines.map(Into::into));
            }
        }
        secrets.retain(|s| s.len() >= MIN_LEN);
        secrets.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
        secrets.dedup();
        Self {
            secrets,
            held: Vec::new(),
        }
    }

    /// The part of the output so far that is safe to show.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<u8> {
        self.held.extend_from_slice(bytes);
        self.take(false)
    }

    /// What is left at the end of the stream.
    pub fn finish(&mut self) -> Vec<u8> {
        self.take(true)
    }

    fn take(&mut self, end: bool) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.held.len());
        let mut at = 0;
        'bytes: while at < self.held.len() {
            let rest = &self.held[at..];
            for secret in &self.secrets {
                if rest.starts_with(secret) {
                    out.extend_from_slice(MASK);
                    at += secret.len();
                    continue 'bytes;
                }
                if !end && secret.starts_with(rest) {
                    break 'bytes;
                }
            }
            out.push(rest[0]);
            at += 1;
        }
        self.held.drain(..at);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mask(secrets: &[&str], pieces: &[&str]) -> String {
        let mut masker = Masker::new(secrets.iter().copied());
        let mut out = Vec::new();
        for piece in pieces {
            out.extend(masker.push(piece.as_bytes()));
        }
        out.extend(masker.finish());
        String::from_utf8(out)
            .unwrap()
            .replace("<concealed by svm>", "#")
    }

    #[test]
    fn secrets_are_hidden_wherever_the_output_is_split() {
        let text = "a=hunter2 b=hunter2!x hunt hunter";
        for i in 0..=text.len() {
            for j in i..=text.len() {
                let pieces = [&text[..i], &text[i..j], &text[j..]];
                let masked = mask(&["hunter2", "hunter2!x"], &pieces);
                assert_eq!(masked, "a=# b=# hunt hunter");
            }
        }
        assert_eq!(mask(&["aab!"], &["aaab", "!"]), "a#");
        assert_eq!(mask(&["abc"], &["abc"]), "abc");
        let key = "-----BEGIN KEY-----\nQUJDREVGR0hJSktMTU5P\n-----END KEY-----\n";
        assert_eq!(mask(&[key], &["> QUJDREVGR0hJSktMTU5P <"]), "> # <");
    }

    #[test]
    fn a_prompt_is_not_held_back() {
        let mut masker = Masker::new(["hunter2"]);
        assert_eq!(masker.push(b"Continue? "), b"Continue? ");
    }
}
