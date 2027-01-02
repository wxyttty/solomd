//! 源码模式折叠范围：把 Markdown 标题层级、front matter、围栏代码块与
//! Callout 块换算成 Editor 的 fold_ranges，交给 NSH 的行号槽折叠按钮。

use nsh_base::EditorFoldRange;

/// 0 起始行号的可折叠区间；仅返回至少能隐藏一行的区间。
pub fn markdown_ranges(text: &str) -> Vec<EditorFoldRange> {
    let lines: Vec<&str> = text
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    let count = lines.len();
    let last = if lines.last().is_some_and(|line| line.is_empty()) {
        count.saturating_sub(2)
    } else {
        count.saturating_sub(1)
    };
    let mut ranges = Vec::new();

    let mut start = 0;
    if lines.first().is_some_and(|line| line.trim() == "---")
        && let Some(end) = lines
            .iter()
            .enumerate()
            .skip(1)
            .find(|(_, line)| matches!(line.trim(), "---" | "..."))
            .map(|(index, _)| index)
    {
        if end > 0 {
            ranges.push(EditorFoldRange::new(0, end as u32));
        }
        start = end + 1;
    }

    let mut headings: Vec<(usize, u8)> = Vec::new();
    let mut fence: Option<(usize, char, usize)> = None;
    let mut callout: Option<(usize, usize)> = None;
    for (index, line) in lines.iter().enumerate().skip(start) {
        if let Some((open, marker, marker_len)) = fence {
            if is_fence_close(line, marker, marker_len) {
                if index > open {
                    ranges.push(EditorFoldRange::new(open as u32, index as u32));
                }
                fence = None;
            }
            continue;
        }
        if let Some((marker, marker_len)) = fence_open(line) {
            fence = Some((index, marker, marker_len));
            continue;
        }
        if let Some(level) = heading_level(line) {
            headings.push((index, level));
        }
        let quote = line.trim_start().starts_with('>');
        match callout {
            Some((open, _)) if quote => callout = Some((open, index)),
            Some((open, end)) => {
                if end > open {
                    ranges.push(EditorFoldRange::new(open as u32, end as u32));
                }
                callout = if is_callout_start(line) { Some((index, index)) } else { None };
            }
            None if is_callout_start(line) => callout = Some((index, index)),
            None => {}
        }
    }
    if let Some((open, marker, marker_len)) = fence
        && last > open
    {
        let _ = (marker, marker_len);
        ranges.push(EditorFoldRange::new(open as u32, last as u32));
    }
    if let Some((open, end)) = callout
        && end > open
    {
        ranges.push(EditorFoldRange::new(open as u32, end as u32));
    }

    for (position, &(line, level)) in headings.iter().enumerate() {
        let end = headings[position + 1..]
            .iter()
            .find(|&&(_, next)| next <= level)
            .map(|&(next, _)| next.saturating_sub(1))
            .unwrap_or(last);
        if end > line {
            ranges.push(EditorFoldRange::new(line as u32, end as u32));
        }
    }

    ranges.sort_by_key(|range| (range.start_line, range.end_line));
    ranges.dedup_by_key(|range| range.start_line);
    ranges
}

fn fence_open(line: &str) -> Option<(char, usize)> {
    let trimmed = line.trim_start();
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let marker = trimmed.chars().next()?;
    if marker != '`' && marker != '~' {
        return None;
    }
    let len = trimmed.chars().take_while(|&c| c == marker).count();
    (len >= 3).then_some((marker, len))
}

fn is_fence_close(line: &str, marker: char, marker_len: usize) -> bool {
    let trimmed = line.trim();
    let len = trimmed.chars().take_while(|&c| c == marker).count();
    len >= marker_len && trimmed.chars().skip(len).all(|c| c == ' ' || c == '\t')
}

fn heading_level(line: &str) -> Option<u8> {
    let trimmed = line.trim_start();
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let level = trimmed.chars().take_while(|&c| c == '#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let rest = trimmed.chars().nth(level)?;
    (rest == ' ' || rest == '\t').then_some(level as u8)
}

fn is_callout_start(line: &str) -> bool {
    let trimmed = line.trim_start();
    let Some(rest) = trimmed.strip_prefix('>') else {
        return false;
    };
    rest.trim_start().starts_with("[!")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_fold_until_next_equal_or_higher_heading() {
        let text = "# A\ntext\n## B\nb\n# C\nc\n";
        let ranges = markdown_ranges(text);
        assert!(ranges.contains(&EditorFoldRange::new(0, 3)));
        assert!(ranges.contains(&EditorFoldRange::new(2, 3)));
        assert!(ranges.contains(&EditorFoldRange::new(4, 5)));
    }

    #[test]
    fn fences_and_front_matter_are_not_headings() {
        let text = "---\ntitle: x\n---\n# A\n```md\n# not heading\n```\n";
        let ranges = markdown_ranges(text);
        assert!(ranges.contains(&EditorFoldRange::new(0, 2)));
        assert!(ranges.contains(&EditorFoldRange::new(3, 6)));
        assert!(ranges.contains(&EditorFoldRange::new(4, 6)));
        assert!(!ranges.iter().any(|range| range.start_line == 6));
    }

    #[test]
    fn callout_quote_block_folds() {
        let text = "> [!NOTE]\n> line\n> line\n\nafter\n";
        let ranges = markdown_ranges(text);
        assert!(ranges.contains(&EditorFoldRange::new(0, 2)));
    }
}
