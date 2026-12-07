//! Offline BIFF cell-data preview. Calamine reads saved values (including formula results),
//! sheet metadata and merges; it does not expose BIFF display styles or the active tab.

use super::eligibility::Reason;
use super::sheet::{Cell, Merge, Row, Sheet, Val, MAX_COLS, NO_XF};
use super::table::row_budget;
use super::{workbook_meta, write_message, write_parts, Ctx, Plan, Strings, Styles};
use crate::out::Out;
use calamine::{open_workbook, Data, Dimensions, Range, Reader, SheetType, SheetVisible, Xls, XlsError};
use serde_json::Value;
use std::fmt::Write;
use std::path::Path;

/// Renders a compound-file `.xls` into the same metadata and cached grid parts as `.xlsx`.
/// Only the stored results are read; never request a VBA project or recalculate formulas.
pub fn render_xls(path: &Path, out: &mut Out, formulas: &[Vec<(u16, u16)>]) -> Result<Value, String> {
    // Some malformed BIFF records make the upstream decoder index past the record. Keep
    // that failure on the normal error/temporary-cache cleanup path, not a partial preview.
    let mut wb = std::panic::catch_unwind(|| open_workbook::<Xls<_>, _>(path))
        .map_err(|_| "XLS 工作簿解析失败：文件损坏或格式不受支持".to_string())?
        .map_err(|e| match e {
            XlsError::Password => "不支持预览加密的 XLS 工作簿".to_string(),
            _ => format!("XLS 工作簿解析失败：{e}"),
        })?;
    let date1904 = wb.has_1904_epoch();
    let strings = Strings::default();
    let mut styles = Styles::default();
    let time = styles.add_number_format("h:mm:ss");
    let elapsed = styles.add_number_format("[h]:mm:ss");
    let count = wb.sheets_metadata().len();
    let mut sheets = Vec::with_capacity(count);
    for si in 0..count {
        // Metadata is in workbook order. worksheets() is in name order and clones every range.
        let info = wb.sheets_metadata()[si].clone();
        let state = match info.visible {
            SheetVisible::Visible => "visible",
            SheetVisible::Hidden => "hidden",
            SheetVisible::VeryHidden => "veryHidden",
        };
        let result = if info.typ == SheetType::WorkSheet {
            let read_error = |e| format!("XLS 工作表「{}」解析失败：{e}", info.name);
            let merges = wb.merge_cells_by_sheet_name(&info.name).map_err(read_error)?;
            // Formula positions came from the existing BIFF safety scan. Do not request
            // another dense Calamine range just to distinguish cached numeric results.
            let (mut sheet, rows, cols) = adapt(wb.worksheet_range(&info.name).map_err(read_error)?, merges, time, elapsed)?;
            for &(r,c) in formulas.get(si).into_iter().flatten() {
                let (row,col) = (u32::from(r) + 1, u32::from(c));
                sheet.ranges.add(Merge { r0:row, r1:row, c0:col, c1:col }, Reason::Formula);
            }
            sheet.ranges.finish();
            let ctx = Ctx::new(&sheet, &styles, &strings, date1904);
            let plan = Plan::from_extent(&ctx, rows, cols);
            write_parts(&ctx, plan, "", &[], out, si)?
        } else {
            let msg = if info.typ == SheetType::ChartSheet {
                "这是图表工作表，不支持预览"
            } else {
                "此类工作表（对话框 / 宏表 / VBA 模块）不支持预览"
            };
            write_message(out, si, msg, Vec::new())?
        };
        sheets.push(result.into_meta(&info.name, state));
    }
    workbook_meta(sheets, 0, formulas.iter().any(|f| !f.is_empty()))
}

/// Range indices are relative to its first used cell, not necessarily A1. All BIFF cell
/// coordinates use 16-bit fields, so converting an inclusive endpoint to a count fits u32.
fn adapt(range: Range<Data>, merges: Vec<Dimensions>, time: u16, elapsed: u16) -> Result<(Sheet, u32, usize), String> {
    let mut sheet = Sheet::default();
    sheet.legacy = true;
    let (mut rows, mut cols) = range.end().map_or((0, 0), |(r, c)| (r + 1, c + 1));
    for dim in merges {
        let ((r0, c0), (r1, c1)) = (dim.start, dim.end);
        if r0 > r1 || c0 > c1 {
            return Err("XLS 工作表的合并区域坐标无效".into());
        }
        rows = rows.max(r1 + 1);
        cols = cols.max(c1 + 1);
        sheet.merges.push(Merge { r0: r0 + 1, c0, r1: r1 + 1, c1 });
    }
    if cols > MAX_COLS {
        sheet.over_cols = cols;
    }
    if let Some((r0, c0)) = range.start() {
        let nrows = row_budget(cols.min(MAX_COLS) as usize).saturating_sub(r0 as usize);
        let ncols = MAX_COLS.saturating_sub(c0) as usize;
        for (dy, row) in range.rows().take(nrows).enumerate() {
            let start = sheet.cells.len() as u32;
            for (dx, data) in row.iter().take(ncols).enumerate() {
                let (val, xf) = match data {
                    Data::Empty => continue,
                    Data::Int(n) => (Val::Num(*n as f64), 0),
                    Data::Float(n) => (Val::Num(*n), 0),
                    Data::Bool(b) => (Val::Bool(*b), 0),
                    Data::String(s) | Data::DateTimeIso(s) | Data::DurationIso(s) => {
                        let (o, l) = sheet.put(s);
                        (Val::Text(o, l), 0)
                    }
                    Data::DateTime(dt) => {
                        let n = dt.as_f64();
                        if dt.is_duration() {
                            (Val::Num(n), elapsed)
                        } else if n > 0.0 && n < 1.0 {
                            (Val::Num(n), time)
                        } else {
                            (Val::Date(n), 0)
                        }
                    }
                    Data::Error(e) => {
                        let o = sheet.arena.len() as u32;
                        write!(sheet.arena, "{e}").expect("writing to String");
                        (Val::Err(o, sheet.arena.len() as u32 - o), 0)
                    }
                };
                let reason = match data {
                    Data::DateTime(_) | Data::DateTimeIso(_) | Data::DurationIso(_) => Reason::Date,
                    Data::Bool(_) => Reason::Bool, Data::Error(_) => Reason::Error,
                    _ => Reason::None,
                };
                sheet.cells.push(Cell { col: (c0 + dx as u32) as u16, xf, val, reason });
            }
            let end = sheet.cells.len() as u32;
            if end > start {
                sheet.rows.push(Row { r: r0 + dy as u32 + 1, start, end, ht: 0.0, hidden: false, xf: NO_XF, gap_cols: (1, 0) });
            }
        }
    }
    Ok((sheet, rows, cols as usize))
}

#[cfg(test)]
mod tests {
    use super::*;
    use calamine::{Cell as BiffCell, ExcelDateTime, ExcelDateTimeType};

    #[test]
    fn offset_dates_and_elapsed_time_keep_their_cells_and_epoch() {
        let mut styles = Styles::default();
        let time = styles.add_number_format("h:mm:ss");
        let elapsed = styles.add_number_format("[h]:mm:ss");
        let data = |n, typ| Data::DateTime(ExcelDateTime::new(n, typ, true));
        let range = Range::from_sparse(vec![
            BiffCell::new((4, 2), data(1.0, ExcelDateTimeType::DateTime)),
            BiffCell::new((4, 3), data(0.5, ExcelDateTimeType::DateTime)),
            BiffCell::new((4, 4), data(1.25, ExcelDateTimeType::TimeDelta)),
            BiffCell::new((4, 5), Data::Float(4.5)),
            BiffCell::new((4, 6), Data::String("note".into())),
        ])
        .unwrap();
        // No row records below the anchor. The taller merged cell must still span to row 7.
        let (sheet, rows, cols) = adapt(range, vec![Dimensions::new((4, 4), (6, 4))], time, elapsed).unwrap();
        let strings = Strings::default();
        let ctx = Ctx::new(&sheet, &styles, &strings, true);
        let plan = Plan::from_extent(&ctx, rows, cols);
        let mut json = String::new();
        plan.render_part(&ctx, 0, &[], "", false, &mut json);
        let part: Value = serde_json::from_str(&json).unwrap();
        let cells = part["c"][0]["c"].as_array().unwrap();
        let props = |key: &str| &cells.iter().find(|v| v["p"]["key"] == key).unwrap()["p"];
        assert_eq!(props("5:3")["text"], "1904/1/2");
        assert_eq!(props("5:4")["text"], "12:00:00");
        assert_eq!(props("5:5")["text"], "30:00:00");
        assert_eq!(props("5:3")["readonlyReason"], "日期类型仅供预览");
        assert_eq!(props("5:4")["readonlyReason"], "日期类型仅供预览");
        assert_eq!(props("5:5")["readonlyReason"], "合并单元格仅供预览");
        assert_eq!(props("1:1")["readonlyReason"], "旧版工作表只能修改已有文本或数值");
        assert!(props("5:6").get("readonlyReason").is_none());
        assert!(props("5:7").get("readonlyReason").is_none());
        assert!(props("5:5")["class"].as_str().unwrap().split_whitespace().any(|c| c == "gr3"));
    }

    #[test]
    fn bottom_right_data_is_reported_as_clipped_not_shifted_or_treated_as_a_blank_sheet() {
        // Range storage is just one cell; its position determines the logical sheet size.
        let range = Range::from_sparse(vec![BiffCell::new((65_535, 255), Data::Int(42))]).unwrap();
        let (sheet, rows, cols) = adapt(range, Vec::new(), 0, 0).unwrap();
        let (styles, strings) = (Styles::default(), Strings::default());
        let ctx = Ctx::new(&sheet, &styles, &strings, false);
        let plan = Plan::from_extent(&ctx, rows, cols);
        assert_eq!((plan.used_rows, plan.used_cols), (65_536, 256));
        assert!(plan.notes.iter().any(|note| note.contains("65536")));
        assert_eq!(plan.vrows.first(), Some(&1));
        assert!(plan.vrows.last().is_some_and(|&r| r < 65_536));
        assert!(sheet.cells.is_empty());
    }
}
