//! Drawing an open `Panel` in the dock, using Triton Code's own colors,
//! symbols (`──`, `▸`, `[x]`, `[ ]`, `✓`), alignment, and windowing.

use crate::dialog::foot_rows;
use crate::dock::{Area, Dock, POINTER};
use crate::panel::{Badge, Panel, PanelRow};
use crate::rows::Ctx;
use crate::theme::Tone;
use crate::width::{clip_width, text_width};

/// Maximum rows of list items shown at once before scrolling.
const MAX_LIST_ROWS: usize = 16;

/// Render an open `Panel` into a `Dock` that fits in at most `rows` screen rows (0 for no limit).
pub fn panel_dock(panel: &Panel, rows: usize, room: usize, ctx: &Ctx) -> Dock {
    let limit = if rows == 0 { usize::MAX } else { rows };
    let items = panel.rows();
    let (head, cursor) = header_rows(panel, !items.is_empty(), room, ctx);
    let foot = footer_rows(panel, room, ctx);
    let chosen = panel.selected.min(items.len().saturating_sub(1));
    let avail = limit.saturating_sub(head.len() + foot.len()).min(MAX_LIST_ROWS + 2);
    if items.is_empty() {
        let mut lines = head;
        lines.extend(empty_rows(panel, room, ctx).into_iter().take(avail));
        lines.extend(foot);
        return Dock { lines, row: cursor.0, col: cursor.1, ..Dock::default() };
    }
    let rendered = render_all(&items, chosen, room, ctx);
    let mut dock = assemble(head, rendered, chosen, avail, foot, room, ctx);
    (dock.row, dock.col) = cursor;
    dock
}

/// Top rule, bold heading, subtitle, tabs, search bar, and detail info rows, plus cursor spot.
fn header_rows(panel: &Panel, has_items: bool, room: usize, ctx: &Ctx) -> (Vec<String>, (usize, usize)) {
    let theme = &ctx.theme;
    let word = panel.word();
    let rule = format!("── {word} {}", "─".repeat(room.saturating_sub(word.len() + 4)));
    let mut head = vec![String::new(), theme.paint(Tone::Info, &rule)];
    head.push(format!(" {}", theme.paint(Tone::Bold, &clip_width(&panel.title(), room.saturating_sub(2)))));
    let sub = panel.subtitle();
    if !sub.is_empty() {
        head.push(format!(" {}", theme.paint(Tone::Grey, &clip_width(&sub, room.saturating_sub(2)))));
    }
    let tabs = panel.tabs();
    if !tabs.is_empty() {
        head.push(tab_row(&tabs, room, ctx));
    }
    let mut cursor = (0, 0);
    if panel.searchable() && (has_items || panel.searching || !panel.query.is_empty()) {
        if panel.searching {
            cursor = (head.len(), (3 + text_width(&panel.query)).min(room.saturating_sub(1)));
        }
        head.push(search_row(panel, room, ctx));
    }
    for (key, value) in panel.info_lines() {
        head.push(theme.paint(Tone::Grey, &clip_width(&format!(" {:<12} {value}", format!("{key}:")), room)));
    }
    head.push(String::new());
    (head, cursor)
}

/// Tabs in Triton Code's bracket style (`[Installed]  Discover  Marketplaces`).
fn tab_row(tabs: &[(&'static str, bool)], room: usize, ctx: &Ctx) -> String {
    let pieces: Vec<String> = tabs.iter().map(|(name, active)| if *active { format!("[{name}]") } else { (*name).to_string() }).collect();
    ctx.theme.paint(Tone::Info, &clip_width(&format!(" {}", pieces.join("  ")), room))
}

/// The search bar when typing, filtered, or idle.
fn search_row(panel: &Panel, room: usize, ctx: &Ctx) -> String {
    let theme = &ctx.theme;
    if panel.searching {
        let shown = clip_width(&format!(" / {}", panel.query), room);
        return theme.paint(Tone::Accent, &shown);
    }
    if !panel.query.is_empty() {
        let shown = clip_width(&format!(" filter: {}  (esc clears)", panel.query), room);
        return theme.paint(Tone::Accent, &shown);
    }
    theme.paint(Tone::Faint, &clip_width(" / search", room))
}

/// Effort bar (for `/model`), status feedback line, and key hints footer.
fn footer_rows(panel: &Panel, room: usize, ctx: &Ctx) -> Vec<String> {
    let mut foot = Vec::new();
    if let Some(bar) = panel.effort_bar() {
        foot.push(String::new());
        foot.push(ctx.theme.paint(Tone::Accent, &clip_width(&format!(" {bar}"), room)));
    }
    if let Some((message, tone)) = &panel.status {
        foot.push(String::new());
        foot.push(ctx.theme.paint(*tone, &clip_width(&format!(" {message}"), room)));
    }
    foot.extend(foot_rows(panel.keys_hint(), false, room, ctx));
    foot
}

/// Lines shown when there are no items (loading or empty hints).
fn empty_rows(panel: &Panel, room: usize, ctx: &Ctx) -> Vec<String> {
    if panel.loading {
        return vec![ctx.theme.paint(Tone::Grey, &clip_width(" Loading…", room))];
    }
    panel.empty_hint().into_iter().map(|line| ctx.theme.paint(Tone::Grey, &clip_width(&format!(" {line}"), room))).collect()
}

/// Render every `PanelRow` with consistent badge width and aligned metadata column.
fn render_all(items: &[PanelRow], chosen: usize, room: usize, ctx: &Ctx) -> Vec<Vec<String>> {
    let has_badge = items.iter().any(|row| row.badge != Badge::None);
    let badge_w = badge_column(items);
    let label_cap = (room / 2).clamp(16, 38);
    let pad = items.iter().map(|row| text_width(&row.label).min(label_cap)).max().unwrap_or(0) + 2;
    items.iter().enumerate().map(|(index, row)| render_row(row, index == chosen, (has_badge, badge_w, pad, room), ctx)).collect()
}

fn badge_column(items: &[PanelRow]) -> usize {
    if items.iter().any(|r| matches!(r.badge, Badge::On | Badge::Off | Badge::Warn | Badge::Bad | Badge::Locked)) {
        4
    } else if items.iter().any(|r| r.badge == Badge::Active) {
        2
    } else {
        0
    }
}

fn badge_text(badge: Badge, col: usize, ctx: &Ctx) -> String {
    let (raw, tone) = match badge {
        Badge::None => ("", Tone::Grey),
        Badge::On => ("[x]", Tone::Ok),
        Badge::Off => ("[ ]", Tone::Grey),
        Badge::Active => ("✓", Tone::Ok),
        Badge::Warn => ("[!]", Tone::Warn),
        Badge::Bad => ("[×]", Tone::Bad),
        Badge::Locked => ("[•]", Tone::Info),
    };
    let gap = col.saturating_sub(text_width(raw));
    format!("{}{}", ctx.theme.paint(tone, raw), " ".repeat(gap))
}

/// One row (plus optional muted detail line under it).
fn render_row(row: &PanelRow, chosen: bool, layout: (bool, usize, usize, usize), ctx: &Ctx) -> Vec<String> {
    let (has_badge, badge_w, pad, room) = layout;
    let theme = &ctx.theme;
    let pointer = if chosen { theme.paint(Tone::Info, POINTER) } else { " ".to_string() };
    let badge = if has_badge { badge_text(row.badge, badge_w, ctx) } else { String::new() };
    let indent = 3 + if has_badge { badge_w } else { 0 };
    let max_label = room.saturating_sub(indent + 2).max(8);
    let label_room = if row.meta.is_empty() { max_label } else { pad.saturating_sub(2).min(max_label) };
    let label = clip_width(&row.label, label_room);
    let label_shown = if chosen { theme.paint(Tone::Info, &label) } else { label.clone() };
    let first = if row.meta.is_empty() {
        format!(" {pointer} {badge}{label_shown}")
    } else {
        let gap = " ".repeat(pad.saturating_sub(text_width(&label)).max(2));
        let meta_room = room.saturating_sub(indent + text_width(&label) + gap.len());
        let meta = theme.paint(Tone::Grey, &clip_width(&row.meta, meta_room));
        format!(" {pointer} {badge}{label_shown}{gap}{meta}")
    };
    let mut out = vec![first];
    if !row.detail.is_empty() {
        let detail = clip_width(&row.detail, room.saturating_sub(indent + 1));
        out.push(format!("{}{}", " ".repeat(indent), theme.paint(Tone::Grey, &detail)));
    }
    out
}

/// Assemble header, visible window of rows, scroll indicator, and footer into a `Dock`.
fn assemble(head: Vec<String>, rendered: Vec<Vec<String>>, chosen: usize, avail: usize, foot: Vec<String>, room: usize, ctx: &Ctx) -> Dock {
    let sizes: Vec<usize> = rendered.iter().map(Vec::len).collect();
    let (start, end) = visible_window(&sizes, chosen, avail.max(1));
    let mut lines = head;
    let mut answers = Vec::new();
    for (row, rows) in rendered.into_iter().enumerate().take(end).skip(start) {
        let top = lines.len();
        answers.push(Area { top, count: rows.len(), row });
        lines.extend(rows);
    }
    let hidden = sizes.len().saturating_sub(end - start);
    if hidden > 0 {
        let note = format!("   {hidden} more · ↑↓ or pgup/pgdn to scroll");
        lines.push(ctx.theme.paint(Tone::Grey, &clip_width(&note, room)));
    }
    lines.extend(foot);
    Dock { lines, answers, ..Dock::default() }
}

/// Choose a contiguous window `[start, end)` of items containing `chosen` that fits in `room` rows.
fn visible_window(sizes: &[usize], chosen: usize, room: usize) -> (usize, usize) {
    if sizes.iter().sum::<usize>() <= room {
        return (0, sizes.len());
    }
    let first = sizes.get(chosen).copied().unwrap_or(1);
    let room = if room > first { room - 1 } else { room };
    let (mut start, mut end, mut used) = (chosen, (chosen + 1).min(sizes.len()), first);
    while end < sizes.len() && used + sizes[end] <= room {
        (used, end) = (used + sizes[end], end + 1);
    }
    while start > 0 && used + sizes[start - 1] <= room {
        (used, start) = (used + sizes[start - 1], start - 1);
    }
    (start, end)
}
