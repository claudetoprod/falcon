use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;

use icu_casemap::CaseMapper;
use pdfcraft_render::{PageRenderer, PageText, RenderRequest, RequestKind, TextGlyph};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::{
    canonical_combining_class, decompose_compatible, is_combining_mark,
};
use unicode_segmentation::UnicodeSegmentation;

use super::Document;
use crate::{Hit, Rect, SearchOptions, Selection};

const MAX_HITS: usize = 10_000;

impl Document {
    fn extract_text(&self, page: usize) -> Option<Arc<PageText>> {
        if page >= self.page_count() {
            return None;
        }
        let request = RenderRequest {
            page,
            kind: RequestKind::Text,
            ..Default::default()
        };
        let config = self.config.borrow();
        if config.layers.is_empty() {
            return self.renderer.borrow_mut().render(request).text;
        }
        // Layer controls change the rendered page. Search and selection still
        // use the document's original layer configuration.
        self.base_text_renderer
            .borrow_mut()
            .get_or_insert_with(|| {
                let mut config = config.clone();
                config.layers = Default::default();
                PageRenderer::new(self.bytes.clone(), config)
            })
            .render(request)
            .text
    }

    fn page_text(&self, page: usize) -> Option<Arc<PageText>> {
        if let Some((_, text)) = self
            .text_cache
            .borrow()
            .as_ref()
            .filter(|(p, _)| *p == page)
        {
            return Some(text.clone());
        }
        let text = self.extract_text(page)?;
        self.text_cache.replace(Some((page, text.clone())));
        Some(text)
    }

    pub fn text(&self, page: usize) -> String {
        self.page_text(page)
            .map_or_else(String::new, |text| text.plain_text())
    }

    pub fn search(&self, query: &str, options: SearchOptions) -> Vec<Hit> {
        let query = normalize(query, options);
        if query.trim().is_empty() {
            return Vec::new();
        }
        let mut hits = Vec::new();
        for page in 0..self.page_count() {
            let Some(text) = self.extract_text(page) else {
                continue;
            };
            let limit = MAX_HITS - hits.len();
            let ranges = if !options.whole_words
                && query.is_ascii()
                && text.glyphs.iter().all(|glyph| glyph.text.is_ascii())
            {
                text.find_opts_limited(&query, options.match_case, false, limit)
            } else {
                SearchText::new(&text, options).find(&query, options, limit)
            };
            hits.extend(ranges.into_iter().map(|range| Hit {
                page,
                rects: display_rects(text.line_rects(range)),
            }));
            if hits.len() == MAX_HITS {
                break;
            }
        }
        hits
    }

    pub fn selection(&self, page: usize, from: (f64, f64), to: (f64, f64)) -> Selection {
        let (from, to) = ((from.0 as f32, from.1 as f32), (to.0 as f32, to.1 as f32));
        if from == to || ![from.0, from.1, to.0, to.1].into_iter().all(f32::is_finite) {
            return Selection::default();
        }
        let Some(text) = self.page_text(page) else {
            return Selection::default();
        };
        let (Some(anchor), Some(head)) = (text.nearest(from.0, from.1), text.nearest(to.0, to.1))
        else {
            return Selection::default();
        };
        let horizontal = |i: usize| {
            let [x, y] = text.glyphs[i].direction;
            x.abs() >= y.abs()
        };
        let is_horizontal = horizontal(anchor);
        let cross_axis = (is_horizontal == horizontal(head)).then_some(usize::from(is_horizontal));
        let same_line = text.line_of[anchor] == text.line_of[head];
        let (text, rects) = if let Some(glyphs) = text.visual_between(anchor, head, Some(to.0)) {
            (text.column_text(&glyphs), text.glyph_rects(&glyphs))
        } else {
            let range = anchor.min(head)..anchor.max(head) + 1;
            (text.text_of(range.clone()), text.line_rects(range))
        };
        // A drag across blank space can have nearby glyphs even when it never
        // reaches their row. Across rows, the drag can stay in the side margin.
        let drag = [
            from.0.min(to.0),
            from.1.min(to.1),
            from.0.max(to.0),
            from.1.max(to.1),
        ];
        let overlaps = |rect: &[f32; 4], axis: usize| {
            drag[axis] <= rect[axis + 2] && drag[axis + 2] >= rect[axis]
        };
        if !rects.iter().any(|rect| {
            if same_line {
                overlaps(rect, 0) && overlaps(rect, 1)
            } else {
                cross_axis.is_none_or(|axis| overlaps(rect, axis))
            }
        }) {
            return Selection::default();
        }
        Selection {
            rects: display_rects(rects),
            text,
        }
    }
}

fn display_rects(rects: Vec<[f32; 4]>) -> Vec<Rect> {
    rects
        .into_iter()
        .filter_map(|rect| {
            let [x, y, right, bottom] = rect.map(f64::from);
            (right > x && bottom > y && rect.into_iter().all(f32::is_finite)).then_some(Rect {
                x,
                y,
                w: right - x,
                h: bottom - y,
            })
        })
        .collect()
}

fn normalize(text: &str, options: SearchOptions) -> Cow<'_, str> {
    if text.is_ascii() {
        return if options.match_case || !text.bytes().any(|ch| ch.is_ascii_uppercase()) {
            Cow::Borrowed(text)
        } else {
            Cow::Owned(text.to_ascii_lowercase())
        };
    }
    let decomposed: String = text
        .nfd()
        // Keep spacing vowel signs and other marks that are part of the spelling.
        .filter(|&ch| options.match_diacritics || canonical_combining_class(ch) == 0)
        .collect();
    let folded = if options.match_case {
        Cow::Borrowed(decomposed.as_str())
    } else {
        CaseMapper::new().fold_string(&decomposed)
    };
    let text: String = folded.nfc().collect();
    // PdfCraft searches standard Latin ligatures as their component letters.
    // Expand them here too, so the word check sees letters within a ligature.
    let ligature = |ch| ('\u{fb00}'..='\u{fb06}').contains(&ch);
    if !text.contains(ligature) {
        return Cow::Owned(text);
    }
    let mut expanded = String::with_capacity(text.len());
    for ch in text.chars() {
        if ch == '\u{fb05}' {
            expanded.push_str("st");
        } else if ligature(ch) {
            decompose_compatible(ch, |part| expanded.push(part));
        } else {
            expanded.push(ch);
        }
    }
    Cow::Owned(expanded)
}

/// A page in search form, with one glyph per normalized character. Each
/// character points to the original glyphs of its grapheme cluster.
#[derive(Default)]
struct SearchText {
    page: PageText,
    source: Vec<Range<usize>>,
}

impl SearchText {
    fn new(page: &PageText, options: SearchOptions) -> Self {
        let mut search = Self::default();
        let count = page.glyphs.len();
        let mut start = 0;
        while start < count {
            let end = (start + 1..count)
                .find(|&i| page.line_of[i] != page.line_of[start] || page.space_before[i])
                .unwrap_or(count);
            search.push_run(page, start..end, options);
            start = end;
        }
        search
    }

    fn push_run(&mut self, page: &PageText, run: Range<usize>, options: SearchOptions) {
        let mut text = String::new();
        let mut owners = Vec::new();
        for i in run.clone() {
            let glyph = &page.glyphs[i].text;
            text.push_str(glyph);
            owners.extend(std::iter::repeat_n(i, glyph.len()));
        }
        let mut gap = page.space_before[run.start];
        for (at, cluster) in text.grapheme_indices(true) {
            let first = owners[at];
            let last = owners[at + cluster.len() - 1];
            let glyph = &page.glyphs[first];
            for ch in normalize(cluster, options).chars() {
                self.page.glyphs.push(TextGlyph {
                    text: ch.to_string(),
                    rect: glyph.rect,
                    quad: glyph.quad,
                    direction: glyph.direction,
                });
                self.page.line_of.push(page.line_of[first]);
                self.page.space_before.push(gap);
                self.source.push(first..last + 1);
                gap = false;
            }
        }
    }

    fn find(&self, query: &str, options: SearchOptions, limit: usize) -> Vec<Range<usize>> {
        // The page and query are already case-folded if required. PdfCraft still
        // handles whitespace, invisible characters and words split across lines.
        let needs_filter = options.whole_words || options.match_diacritics;
        let candidates = if needs_filter { usize::MAX } else { limit };
        self.page
            .find_opts_limited(query, true, false, candidates)
            .into_iter()
            .filter(|range| self.accepts(range, options))
            .take(limit)
            .map(|range| self.source[range.start].start..self.source[range.end - 1].end)
            .collect()
    }

    fn accepts(&self, range: &Range<usize>, options: SearchOptions) -> bool {
        let start = range.start;
        let end = range.end;
        if options.match_diacritics
            && ((start > 0 && self.mark_continues_cluster(start))
                || (end < self.source.len() && self.mark_continues_cluster(end)))
        {
            return false;
        }
        !options.whole_words || (!self.word_continues(start) && !self.word_continues(end))
    }

    fn mark_continues_cluster(&self, i: usize) -> bool {
        self.source[i - 1] == self.source[i]
            && self.page.glyphs[i].text.starts_with(is_combining_mark)
    }

    fn word_continues(&self, i: usize) -> bool {
        let word = |glyph: &TextGlyph| {
            glyph
                .text
                .starts_with(|ch: char| ch.is_alphanumeric() || ch == '_' || is_combining_mark(ch))
        };
        i > 0
            && i < self.page.glyphs.len()
            && self.page.line_of[i - 1] == self.page.line_of[i]
            && !self.page.space_before[i]
            && word(&self.page.glyphs[i - 1])
            && word(&self.page.glyphs[i])
    }
}
