use ratatui::{
    style::{Color, Style},
    text::{Line, Span},
};
use std::path::Path;

use crate::tui::media_kitty::compute_portrait_cells;

fn build_halfblock_row(
    resized: &image::RgbImage,
    y: u16,
    disp_cols: u16,
    target_h: u32,
    left_pad: &str,
    right_pad: &str,
) -> Line<'static> {
    let mut spans = Vec::with_capacity(disp_cols as usize + 2);
    if !left_pad.is_empty() {
        spans.push(Span::raw(left_pad.to_string()));
    }
    let top_y = (y as u32) * 2;
    let bot_y = top_y + 1;
    for x in 0..disp_cols {
        let top_p = resized.get_pixel(x as u32, top_y);
        let bot_p = if bot_y < target_h {
            resized.get_pixel(x as u32, bot_y)
        } else {
            top_p
        };
        let fg = Color::Rgb(top_p[0], top_p[1], top_p[2]);
        let bg = Color::Rgb(bot_p[0], bot_p[1], bot_p[2]);
        spans.push(Span::styled("▀", Style::default().fg(fg).bg(bg)));
    }
    if !right_pad.is_empty() {
        spans.push(Span::raw(right_pad.to_string()));
    }
    Line::from(spans)
}

pub(super) fn decode_halfblocks(
    path: &Path,
    width: u16,
    height: u16,
) -> Option<Vec<Line<'static>>> {
    let img = image::open(path).ok()?.to_rgb8();
    let (disp_cols, disp_rows, col_offset, row_offset) =
        compute_portrait_cells(img.width(), img.height(), width, height);
    if disp_cols == 0 || disp_rows == 0 {
        return None;
    }
    let target_h = (disp_rows as u32) * 2;
    let resized = image::imageops::resize(
        &img,
        disp_cols as u32,
        target_h,
        image::imageops::FilterType::Triangle,
    );
    let mut lines = Vec::with_capacity(height as usize);
    lines.resize_with(row_offset as usize, || {
        Line::from(" ".repeat(width as usize))
    });
    let right_pad_len = (width as usize).saturating_sub(disp_cols as usize + col_offset as usize);
    let left_pad = " ".repeat(col_offset as usize);
    let right_pad = " ".repeat(right_pad_len);
    for y in 0..disp_rows {
        lines.push(build_halfblock_row(
            &resized, y, disp_cols, target_h, &left_pad, &right_pad,
        ));
    }
    lines.resize_with(height as usize, || Line::from(" ".repeat(width as usize)));
    Some(lines)
}
