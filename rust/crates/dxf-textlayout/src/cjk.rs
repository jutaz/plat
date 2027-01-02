//! CJK line-break helpers ported from `ezdxf.render.abstract_mtext_renderer`.
//!
//! `split_cjk_word` splits a word into the parts that can be broken between,
//! and `break_glue` creates the zero-width `Space` cell inserted between those
//! parts by the shared MTEXT paragraph builders.

use crate::api::GlueKind;
use crate::{Id, Res, World};

const CJK_RANGES: &[(u32, u32)] = &[
    (0x2E80, 0x2FDF),   // CJK radicals
    (0x3000, 0x303F),   // CJK symbols and punctuation
    (0x3040, 0x30FF),   // Hiragana, Katakana
    (0x3100, 0x31FF),   // Bopomofo, Hangul compatibility jamo, Katakana extensions
    (0x3400, 0x4DBF),   // CJK unified ideographs extension A
    (0x4E00, 0x9FFF),   // CJK unified ideographs
    (0xAC00, 0xD7AF),   // Hangul syllables
    (0xF900, 0xFAFF),   // CJK compatibility ideographs
    (0xFF00, 0xFFEF),   // halfwidth and fullwidth forms
    (0x20000, 0x2FA1F), // CJK unified ideographs extensions B-F and supplement
];

// Characters which should not start or end a line in CJK text.
const NO_BREAK_BEFORE: &str = "’”、。々〉》」』】〕〗〙〟ぁぃぅぇぉっゃゅょゎゝゞァィゥェォッャュョヮヵヶ・ー！），．：；？］｝";
const NO_BREAK_AFTER: &str = "‘“〈《「『【〔〖〘〝（［｛";

/// `is_cjk(char)`: code point is inside one of the upstream CJK ranges.
pub fn is_cjk(ch: char) -> bool {
    let code = ch as u32;
    CJK_RANGES.iter().any(|&(start, end)| start <= code && code <= end)
}

/// `split_cjk_word(word)`: split a word into parts that can be broken between.
///
/// CJK text can be broken between most characters; punctuation listed in
/// `NO_BREAK_BEFORE` or `NO_BREAK_AFTER` stays attached to its neighbor.
pub fn split_cjk_word(word: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut chars = word.char_indices();
    let Some((_, mut prev)) = chars.next() else {
        parts.push(word);
        return parts;
    };
    let mut start = 0;
    for (index, ch) in chars {
        if (is_cjk(prev) || is_cjk(ch))
            && !NO_BREAK_BEFORE.contains(ch)
            && !NO_BREAK_AFTER.contains(prev)
        {
            parts.push(&word[start..index]);
            start = index;
        }
        prev = ch;
    }
    parts.push(&word[start..]);
    parts
}

/// `break_glue()`: `tl.Space(width=0, min_width=0, max_width=0)`.
pub fn break_glue(w: &mut World) -> Id {
    w.new_glue_cell(GlueKind::Space, 0.0, Some(0.0), Some(0.0))
}

/// Append the CJK-split parts of `word` as cells separated by `break_glue`.
///
/// When `level` is given, both the break glue cells and the word cells get
/// that bidi level, matching the RTL word-run path of `_build_paragraph_cells`.
pub fn append_word_parts<F>(
    w: &mut World,
    cells: &mut Vec<Id>,
    word: &str,
    level: Option<i32>,
    mut make_word: F,
) -> Res<()>
where
    F: FnMut(&mut World, &str) -> Res<Id>,
{
    for (index, part) in split_cjk_word(word).into_iter().enumerate() {
        if index > 0 {
            let glue = break_glue(w);
            if let Some(level) = level {
                w.set_cell_bidi_level(glue, level);
            }
            cells.push(glue);
        }
        let id = make_word(w, part)?;
        if let Some(level) = level {
            w.set_cell_bidi_level(id, level);
        }
        cells.push(id);
    }
    Ok(())
}

/// Append one RTL-path word token as bidi-level runs (`append_word_runs`).
///
/// Each run strips bidi controls, mirrors neutral characters on odd levels, adds
/// the zero-width `super_glue` between adjacent content runs, and splits CJK
/// parts with width-0 `break_glue` at the run level.
#[allow(clippy::too_many_arguments)]
pub fn append_rtl_word_runs<F>(
    w: &mut World,
    cells: &mut Vec<Id>,
    cell_levels: &mut Vec<i32>,
    word_text: &str,
    start: usize,
    levels: &[i32],
    base_level: i32,
    mut make_word: F,
) -> Res<()>
where
    F: FnMut(&mut World, &str) -> Res<Id>,
{
    if word_text.is_empty() {
        return Ok(());
    }
    let chars: Vec<char> = word_text.chars().collect();
    let mut run_start = 0usize;
    let mut run_level = levels.get(start).copied().unwrap_or(base_level);
    let mut idx = 1usize;
    while idx <= chars.len() {
        let at_end = idx == chars.len();
        let next_level = if at_end {
            run_level
        } else {
            levels.get(start + idx).copied().unwrap_or(base_level)
        };
        if at_end || next_level != run_level {
            let run: String = chars[run_start..idx].iter().collect();
            let sub = crate::bidi::strip_bidi_controls(&run);
            if !sub.is_empty() {
                let sub = if run_level % 2 == 1 && !crate::bidi::has_strong_rtl(&sub) {
                    crate::bidi::mirror_neutral_rtl(&sub)
                } else {
                    sub
                };
                if let Some(&last) = cells.last() {
                    if w.is_content_cell(last) {
                        let prev_level = cell_levels.last().copied().unwrap_or(0);
                        let glue =
                            w.new_glue_cell(GlueKind::NonBreakingSpace, 0.0, Some(0.0), Some(0.0));
                        let level = prev_level.min(run_level);
                        w.set_cell_bidi_level(glue, level);
                        cells.push(glue);
                        cell_levels.push(level);
                    }
                }
                let before = cells.len();
                append_word_parts(w, cells, &sub, Some(run_level), &mut make_word)?;
                cell_levels.extend(std::iter::repeat(run_level).take(cells.len() - before));
            } else {
                let control = w.new_bidi_control_cell(run_level, &run);
                cells.push(control);
                cell_levels.push(run_level);
            }
            if !at_end {
                run_start = idx;
                run_level = next_level;
            }
        }
        idx += 1;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_cjk_word_matches_python_oracle() {
        let cases: &[(&str, &[&str])] = &[
            ("", &[""]),
            ("日", &["日"]),
            ("日本語", &["日", "本", "語"]),
            ("日本語、。", &["日", "本", "語、。"]),
            ("「日本語」", &["「日", "本", "語」"]),
            ("日a本b語", &["日", "a", "本", "b", "語"]),
            ("（日本）", &["（日", "本）"]),
            ("ー日", &["ー", "日"]),
            ("日ー", &["日ー"]),
            ("々日", &["々", "日"]),
            ("日々", &["日々"]),
            ("한국어", &["한", "국", "어"]),
            ("a日b", &["a", "日", "b"]),
            ("日\u{200e}本", &["日", "\u{200e}", "本"]),
            ("שלום日本語", &["שלום", "日", "本", "語"]),
            ("日本語שלום", &["日", "本", "語", "שלום"]),
        ];
        for (word, expected) in cases {
            assert_eq!(split_cjk_word(word), *expected, "{word:?}");
        }
    }

    #[test]
    fn append_word_parts_inserts_zero_width_break_glue() {
        let mut w = World::default();
        let mut cells = Vec::new();
        append_word_parts(&mut w, &mut cells, "日本語", None, |w, part| {
            Ok(w.new_text(part.chars().count() as f64, 1.0, 0, 0, None))
        })
        .unwrap();
        assert_eq!(cells.len(), 5);
        assert!(w.is_content_cell(cells[0]));
        assert!(!w.is_content_cell(cells[1]));
        assert_eq!(w.cell_total_width(cells[1]).unwrap(), 0.0);
        assert!(w.is_content_cell(cells[2]));
        assert!(!w.is_content_cell(cells[3]));
        assert_eq!(w.cell_total_width(cells[3]).unwrap(), 0.0);
        assert!(w.is_content_cell(cells[4]));
    }

    #[test]
    fn append_word_parts_sets_bidi_level_for_rtl_runs() {
        let mut w = World::default();
        let mut cells = Vec::new();
        append_word_parts(&mut w, &mut cells, "日本語", Some(1), |w, part| {
            Ok(w.new_text(part.chars().count() as f64, 1.0, 0, 0, None))
        })
        .unwrap();
        assert_eq!(cells.len(), 5);
        for id in cells {
            assert!(w.cell_has_bidi(id), "cell {id} missing bidi level");
        }
    }
}
