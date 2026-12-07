//! Advisory read-side metadata. The inspector still validates the actual package on edit.
use super::sheet::{Merge, MAX_COLS, MAX_ROWS};

#[derive(Default, Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Reason { #[default] None, Merge, Formula, Link, Validation, Rich, Special, Bool, Date, Error, Gap, LegacyGap }

impl Reason {
    pub fn text(self) -> Option<&'static str> {
        Some(match self {
            Self::None => return None,
            Self::Merge => "合并单元格仅供预览",
            Self::Formula => "公式及结果区域仅供预览",
            Self::Link => "超链接单元格仅供预览",
            Self::Validation => "数据验证单元格仅供预览",
            Self::Rich => "富文本仅供预览",
            Self::Special => "特殊值或元数据仅供预览",
            Self::Bool => "布尔值仅供预览",
            Self::Date => "日期类型仅供预览",
            Self::Error => "错误值仅供预览",
            Self::Gap => "只能填入已有行和使用范围内的空格",
            Self::LegacyGap => "旧版工作表只能修改已有文本或数值",
        })
    }
}

pub(super) const PROTECTED: &str = "工作表受保护，请在 WPS 或 Excel 中取消保护";
pub(super) const SPECIAL_SHEET: &str = "此工作表包含特殊数据区域或兼容分支，仅供预览";
pub(super) const INVALID: &str = "工作表结构不支持轻编辑";
pub(super) const TOO_BIG: &str = "工作表超过轻编辑安全上限";
pub(super) const EDIT_XML_LIMIT: usize = 32 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Ranges { spans: Vec<Span>, bounds: Option<Merge> }
struct Span { node: u16, lo: u32, hi: u32, why: Reason }

impl Ranges {
    pub fn add(&mut self, r: Merge, why: Reason) {
        if r.c0 >= MAX_COLS || r.r0 > MAX_ROWS { return; }
        let b = self.bounds.get_or_insert(r);
        b.r0 = b.r0.min(r.r0); b.r1 = b.r1.max(r.r1); b.c0 = b.c0.min(r.c0); b.c1 = b.c1.max(r.c1);
        let (mut lo, mut hi) = (MAX_COLS + r.c0, MAX_COLS + r.c1.min(MAX_COLS - 1) + 1);
        let mut push = |n| self.spans.push(Span { node: n as u16, lo: r.r0, hi: r.r1, why });
        while lo < hi {
            if lo & 1 != 0 { push(lo); lo += 1; }
            if hi & 1 != 0 { hi -= 1; push(hi); }
            lo >>= 1; hi >>= 1;
        }
    }

    pub fn finish(&mut self) {
        self.spans.sort_unstable_by_key(|s| (s.node, s.lo));
        let (mut node, mut hi) = (0, 0);
        self.spans.retain(|s| {
            if s.node != node { node = s.node; hi = 0; }
            if s.hi <= hi { false } else { hi = s.hi; true }
        });
    }

    pub fn at(&self, row: u32, col: u32) -> Reason {
        if self.bounds.is_some_and(|b| b.contains(row, col)) {
            let mut node = (MAX_COLS + col) as u16;
            while node != 0 {
                let i = self.spans.partition_point(|s| (s.node, s.lo) <= (node, row));
                if i != 0 {
                    let s = &self.spans[i - 1];
                    if s.node == node && row <= s.hi { return s.why; }
                }
                node >>= 1;
            }
        }
        Reason::None
    }
}
