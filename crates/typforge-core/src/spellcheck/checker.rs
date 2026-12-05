use super::extractor::{ProseBlock, detect_document_language, extract_prose_blocks};
use super::{DiagnosticSeverity, DiagnosticSource, TextDiagnostic};
use harper_core::{
    Document,
    linting::{LintGroup, Linter},
    spell::FstDictionary,
};
use spellbook::Dictionary;
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    sync::{Arc, Mutex},
};
use typst_syntax::Source;

#[derive(Clone)]
pub struct HarperCache {
    pub dict: Arc<FstDictionary>,
    pub linter: Arc<Mutex<LintGroup>>,
}

impl HarperCache {
    pub fn new_american() -> Self {
        let dict = FstDictionary::curated();
        let linter = LintGroup::new_curated(dict.clone(), harper_core::Dialect::American);
        Self {
            dict,
            linter: Arc::new(Mutex::new(linter)),
        }
    }
}

/// A cache for pre-checked prose blocks to avoid re-running spell/grammar checks
/// on untouched paragraphs during rapid typing.
#[derive(Default, Clone)]
pub struct BlockCheckCache {
    // Maps block text hash -> cached diagnostics (stored with prose-relative ranges)
    cache: HashMap<u64, Vec<CachedProseDiagnostic>>,
}

#[derive(Clone)]
pub struct CachedProseDiagnostic {
    pub prose_range: Range<usize>,
    pub message: String,
    pub source: DiagnosticSource,
    pub severity: DiagnosticSeverity,
    pub flagged_text: String,
}

pub fn check_source(
    source: &Source,
    spellbook_dict: Option<&Dictionary>,
    ignored_words: &HashSet<String>,
) -> Vec<TextDiagnostic> {
    let lang = detect_document_language(source);
    let harper = if lang.starts_with("en") {
        Some(HarperCache::new_american())
    } else {
        None
    };
    let mut cache = BlockCheckCache::default();
    check_source_with_harper_cached(
        source,
        spellbook_dict,
        ignored_words,
        harper.as_ref(),
        &mut cache,
    )
}

pub fn check_source_with_harper(
    source: &Source,
    spellbook_dict: Option<&Dictionary>,
    ignored_words: &HashSet<String>,
    harper: Option<&HarperCache>,
) -> Vec<TextDiagnostic> {
    let mut cache = BlockCheckCache::default();
    check_source_with_harper_cached(source, spellbook_dict, ignored_words, harper, &mut cache)
}

pub fn check_source_with_harper_cached(
    source: &Source,
    spellbook_dict: Option<&Dictionary>,
    ignored_words: &HashSet<String>,
    harper: Option<&HarperCache>,
    block_cache: &mut BlockCheckCache,
) -> Vec<TextDiagnostic> {
    let lang = detect_document_language(source);
    let is_english = lang.starts_with("en");
    let blocks = extract_prose_blocks(source);
    let mut diagnostics = Vec::new();

    let mut harper_guard = if is_english {
        harper.and_then(|h| h.linter.lock().ok().map(|g| (&h.dict, g)))
    } else {
        None
    };

    let raw_source = source.text();

    for block in &blocks {
        // Simple hash of block text to key the cache
        let mut hasher = std::hash::DefaultHasher::new();
        use std::hash::{Hash, Hasher};
        block.text.hash(&mut hasher);
        let block_hash = hasher.finish();

        let cached_diags = if let Some(cached) = block_cache.cache.get(&block_hash) {
            cached.clone()
        } else {
            let mut computed = Vec::new();
            if let Some(dict) = spellbook_dict {
                check_spellbook_block_cached(block, dict, ignored_words, &mut computed);
            }
            if let Some((dict, linter)) = harper_guard.as_mut() {
                check_harper_block_cached(block, dict, linter, &mut computed);
            }
            block_cache.cache.insert(block_hash, computed.clone());
            computed
        };

        // Map prose-relative diagnostics back to raw source ranges
        for cd in cached_diags {
            if let Some(source_range) = block.to_source_range(cd.prose_range) {
                diagnostics.push(TextDiagnostic {
                    flagged_text: raw_source[source_range.clone()].to_string(),
                    range: source_range,
                    message: cd.message,
                    suggestions: Vec::new(), // Lazy: populated on demand when right-clicked
                    source: cd.source,
                    severity: cd.severity,
                });
            }
        }
    }

    diagnostics.sort_by_key(|d| (d.range.start, d.range.end));
    diagnostics
}

fn check_spellbook_block_cached(
    block: &ProseBlock,
    dict: &Dictionary,
    ignored_words: &HashSet<String>,
    out: &mut Vec<CachedProseDiagnostic>,
) {
    for (word_start, word) in tokenize_words(&block.text) {
        if ignored_words.contains(word) {
            continue;
        }
        if word.bytes().any(|b| b.is_ascii_uppercase()) {
            let lower_word = word.to_lowercase();
            if ignored_words.contains(&lower_word) {
                continue;
            }
        }

        if !dict.check(word) {
            let word_end = word_start + word.len();
            out.push(CachedProseDiagnostic {
                prose_range: word_start..word_end,
                message: format!("Unknown word: '{word}'"),
                source: DiagnosticSource::Spelling,
                severity: DiagnosticSeverity::Error,
                flagged_text: word.to_string(),
            });
        }
    }
}

fn tokenize_words(text: &str) -> Vec<(usize, &str)> {
    let mut words = Vec::new();
    let mut start = None;

    for (i, c) in text.char_indices() {
        if c.is_alphabetic() || c == '\'' || c == '’' {
            if start.is_none() {
                start = Some(i);
            }
        } else if let Some(s) = start {
            let word = &text[s..i];
            let trimmed = word.trim_matches(['\'', '’']);
            if !trimmed.is_empty() {
                let trimmed_start = s + (word.len() - word.trim_start_matches(['\'', '’']).len());
                words.push((trimmed_start, trimmed));
            }
            start = None;
        }
    }

    if let Some(s) = start {
        let word = &text[s..];
        let trimmed = word.trim_matches(['\'', '’']);
        if !trimmed.is_empty() {
            let trimmed_start = s + (word.len() - word.trim_start_matches(['\'', '’']).len());
            words.push((trimmed_start, trimmed));
        }
    }

    words
}

fn check_harper_block_cached(
    block: &ProseBlock,
    harper_dict: &Arc<FstDictionary>,
    linter: &mut LintGroup,
    out: &mut Vec<CachedProseDiagnostic>,
) {
    let doc = Document::new_plain_english(&block.text, harper_dict);
    let lints = linter.lint(&doc);

    for lint in lints {
        let Some(prose_byte_range) =
            char_span_to_byte_range(&block.text, lint.span.start, lint.span.end)
        else {
            continue;
        };

        out.push(CachedProseDiagnostic {
            prose_range: prose_byte_range.clone(),
            message: lint.message.clone(),
            source: DiagnosticSource::Grammar,
            severity: DiagnosticSeverity::Warning,
            flagged_text: block.text[prose_byte_range].to_string(),
        });
    }
}

fn char_span_to_byte_range(text: &str, char_start: usize, char_end: usize) -> Option<Range<usize>> {
    if char_start >= char_end {
        return None;
    }

    let mut byte_start = None;
    let mut byte_end = None;

    for (ci, (bi, _)) in text.char_indices().enumerate() {
        if ci == char_start {
            byte_start = Some(bi);
        }
        if ci == char_end {
            byte_end = Some(bi);
            break;
        }
    }

    if byte_end.is_none() {
        byte_end = Some(text.len());
    }

    match (byte_start, byte_end) {
        (Some(s), Some(e)) if s < e => Some(s..e),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_harper_grammar_maps_back_to_typst_source() {
        let src = Source::detached("This is *the the* test.");
        let diags = check_source(&src, None, &HashSet::new());

        assert!(
            !diags.is_empty(),
            "Expected harper-core to flag repeated word 'the the'"
        );
        for d in &diags {
            assert!(d.range.end <= src.text().len());
            assert_eq!(&src.text()[d.range.clone()], d.flagged_text);
        }
    }
}
