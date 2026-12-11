//! Plain text out of a quoted span of markup.
//!
//! openFDA's `*_table` label sections are HTML, and an excerpt is cut by
//! character count, so it can begin or end inside a tag.

/// `text` without its tags, with whitespace collapsed.
///
/// Only a complete tag goes: a `<` followed by a letter or `/`, then its
/// `>` with no other `<` between. So `p < 0.05`, `AST <ULN` and a `<` that
/// is never closed are kept as written. Where at least one tag was removed
/// the text is markup, and a tag it ends inside is dropped as well.
pub fn without_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut removed_a_tag = false;
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let opens_a_tag = after
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '/');
        let close = after
            .find(['<', '>'])
            .filter(|i| after[*i..].starts_with('>'));
        match close {
            Some(close) if opens_a_tag => {
                out.push(' ');
                removed_a_tag = true;
                rest = &after[close + 1..];
            }
            None if opens_a_tag && removed_a_tag && !after.contains('<') => {
                rest = "";
            }
            _ => {
                out.push('<');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::without_tags;

    #[test]
    fn tags_go_and_the_cell_text_stays() {
        let cut = r#"ce: Events per 1000 Patients</th> </tr> </thead> <tbody> <tr styleCode="Botrule"> <td styleCode="Lrule Rrule">Epilepsy</td> <td>1.0</td> <td styleCode"#;
        assert_eq!(
            without_tags(cut),
            "ce: Events per 1000 Patients Epilepsy 1.0"
        );
    }

    #[test]
    fn prose_with_comparisons_is_kept_whole() {
        assert_eq!(without_tags("risk of  seizure"), "risk of seizure");
        for prose in [
            "p < 0.05 and p > 0.01",
            "Neutrophil counts <LLN were seen; seizure occurred",
            "incidence >10%: headache, seizure",
            "[ see <WARNINGS ] and a<b, naïve patients",
        ] {
            assert_eq!(without_tags(prose), prose);
        }
    }

    #[test]
    fn an_unclosed_angle_bracket_before_a_real_tag_is_kept() {
        assert_eq!(
            without_tags("AST <ULN in most</td><td>seizure"),
            "AST <ULN in most seizure"
        );
    }
}
