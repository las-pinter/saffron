//! Mapping a headline to the instrument it names.
//!
//! A Nasdaq notice writes the issuer before the colon (`NOKIA OYJ: DIRECTED
//! ISSUE`); a Google item names the issuer in the query that fetched it. Both sides
//! reduce to a canonical token sequence with the legal form cut off, so `Nokia`,
//! `NOKIA OYJ`, and `Nokia Corporation` match while `Nokian Tyres` does not.

/// Trailing tokens that only name the legal form, not the company.
const LEGAL_FORMS: &[&str] = &[
    "oyj",
    "oy",
    "abp",
    "ab",
    "plc",
    "asa",
    "sa",
    "corp",
    "corporation",
    "a",
    "s",
];

/// The letters and digits of `text`, lowercased, one token per run.
#[must_use]
pub fn tokens(text: &str) -> Vec<String> {
    text.split(|character: char| !character.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// The company's own tokens, with a trailing legal form dropped.
#[must_use]
pub fn canonical(name: &str) -> Vec<String> {
    let mut tokens = tokens(name);
    while tokens
        .last()
        .is_some_and(|last| LEGAL_FORMS.contains(&last.as_str()))
    {
        tokens.pop();
    }
    tokens
}

/// The issuer a notice headline names, when it starts with one.
#[must_use]
pub fn issuer(headline: &str) -> Option<Vec<String>> {
    let (prefix, _) = headline.split_once(':')?;
    let canonical = canonical(prefix);
    (!canonical.is_empty()).then_some(canonical)
}

/// Whether an instrument's alias names the same company as `issuer`.
#[must_use]
pub fn names(alias: &[String], issuer: &[String]) -> bool {
    !alias.is_empty() && alias == issuer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notice_names_its_issuer_before_the_colon() {
        assert_eq!(issuer("NOKIA OYJ: DIRECTED ISSUE"), Some(tokens("nokia")));
    }

    #[test]
    fn the_legal_form_does_not_stop_a_match() {
        assert!(names(&canonical("Nokia"), &canonical("NOKIA OYJ")));
        assert!(names(&canonical("Nokia"), &canonical("Nokia Corporation")));
        assert!(names(&canonical("Nokia Oyj"), &canonical("Nokia")));
    }

    #[test]
    fn another_company_with_a_shared_prefix_does_not_match() {
        let alias = canonical("Nokia");
        assert!(!names(&alias, &canonical("Nokian Tyres")));
        assert!(!names(&alias, &canonical("Nokia Solutions and Networks")));
    }

    #[test]
    fn a_notice_without_a_colon_names_no_issuer() {
        assert_eq!(
            issuer("LISTING OF MINI FUTURES ISSUED BY J.P. MORGAN SE"),
            None
        );
    }
}
