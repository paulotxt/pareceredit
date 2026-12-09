//! Word error rate between a reference and a hypothesis transcript.

/// Lowercases, drops punctuation and splits into words.
pub fn normalize(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '-'))
        .map(|word| word.trim_matches('-'))
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Word-level Levenshtein distance divided by the reference length.
pub fn word_error_rate(reference: &str, hypothesis: &str) -> f64 {
    let (reference, hypothesis) = (normalize(reference), normalize(hypothesis));
    if reference.is_empty() {
        return if hypothesis.is_empty() { 0.0 } else { 1.0 };
    }
    let mut previous: Vec<usize> = (0..=hypothesis.len()).collect();
    for (row, expected) in reference.iter().enumerate() {
        let mut current = vec![row + 1];
        for (column, actual) in hypothesis.iter().enumerate() {
            let substitution = previous[column] + usize::from(expected != actual);
            let deletion = previous[column + 1] + 1;
            let insertion = current[column] + 1;
            current.push(substitution.min(deletion).min(insertion));
        }
        previous = current;
    }
    previous[hypothesis.len()] as f64 / reference.len() as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_case_and_punctuation() {
        assert_eq!(word_error_rate("Olá, pessoal!", "olá pessoal"), 0.0);
        assert_eq!(
            normalize("bem-vindos ao canal."),
            ["bem-vindos", "ao", "canal"]
        );
    }

    #[test]
    fn counts_substitutions_deletions_and_insertions() {
        assert_eq!(
            word_error_rate("um dois três quatro", "um dois tres quatro"),
            0.25
        );
        assert_eq!(
            word_error_rate("um dois três quatro", "um dois quatro"),
            0.25
        );
        assert_eq!(word_error_rate("um dois", "um e dois"), 0.5);
        assert_eq!(word_error_rate("", ""), 0.0);
        assert_eq!(word_error_rate("", "algo"), 1.0);
    }
}
