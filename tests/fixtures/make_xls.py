#!/usr/bin/env python3
# /// script
# requires-python = ">=3.9"
# dependencies = ["xlwt==1.3.0"]
# ///
"""Regenerate only the original BIFF8 sample: uv run tests/fixtures/make_xls.py"""

import datetime
from pathlib import Path

import xlwt


def main():
    book = xlwt.Workbook()
    survey = book.add_sheet("潮汐记录")
    survey.write(2, 1, "海岬观测站")  # B3; no cells above or to its left.
    survey.write(3, 2, 17.25)
    survey.write(3, 3, False)
    survey.write(3, 4, datetime.date(2024, 2, 29), xlwt.easyxf(num_format_str="yyyy/m/d"))
    survey.write_merge(5, 6, 1, 2, "潮位")  # B6:C7
    survey.write(7, 4, -3.5)

    notes = book.add_sheet("航标 Notes")
    notes.write(3, 2, "North pier · 北堤")
    book.add_sheet("空白页")
    book.save(str(Path(__file__).with_name("sample.xls")))


if __name__ == "__main__":
    main()
