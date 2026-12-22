"""Regression tests for MEXT source discovery, download and school-code parsing."""

from __future__ import annotations

import csv
import hashlib
import io
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))

import build_high_school_db_csv as high_school
import build_mext_db_csv as mext_build
import build_vocational_school_db_csv as vocational
import download_mext_excels as excels
import download_mext_school_codes as codes

PAGE = """
<h2>2．学校コード一覧</h2>
<p>〇令和8年5月1日時点（暫定版）</p>
<table><tr><td>
<a href="/c/r8_e1.csv">csv形式（1）（csv：4,567KB）</a><a href="/c/r8_e2.csv">csv形式（2）</a>
<a href="/c/r8_h.csv">csv形式</a></td></tr><tr><td><a href="/c/r8_w.csv">csv形式</a></td></tr></table>
<p>〇令和7年5月1日時点（確定版）【幼稚園、高等学校、専修学校】・東日本：<a href="/c/r7_e.csv">csv</a>
・西日本：<a href="/c/r7_w.csv">csv</a>【大学、短期大学、高等専門学校】<a href="/c/r7_h.csv">csv</a></p>
<h2>4．変更履歴</h2><p>令和9年5月1日時点の学校コード（暫定版）を公表しました。</p>
"""

OLD_HEADER = ["学校コード", "学校種", "都道府県番号", "設置区分", "本分校", "学校名", "学校所在地", "郵便番号",
              "属性情報設定年月日", "属性情報廃止年月日", "旧学校調査番号", "移行後の学校コード"]
NEW_HEADER = [*OLD_HEADER[:3], "設置\r\n区分", *OLD_HEADER[4:8], "属性情報\n設定年月日", "属性情報\r\n廃止年月日",
              "旧学校\n調査番号", "移行後の学校コード"]


def row(kind: str, prefecture: int, suffix: str = "", closed: str = "") -> list[str]:
    code = f"{kind[:2]}{prefecture:02d}{suffix or '0'}"
    return [code, kind, f"{prefecture:02d}(県)", "2(公)", "1(本)", f"第{code}学校", f"県{prefecture}", "", "2020/12/22", closed, "", ""]


def old_csv(rows: list[list[str]]) -> bytes:
    buffer = io.StringIO(newline="")
    csv.writer(buffer).writerows([OLD_HEADER, *rows])
    return buffer.getvalue().encode("cp932")


def new_csv(rows: list[list[str]]) -> bytes:
    buffer = io.StringIO(newline="")
    csv.writer(buffer).writerows([["文部科学省　学校コード一覧", *[""] * 9, "更新日：", "2026/5/20"], NEW_HEADER, *rows])
    return buffer.getvalue().encode("utf-8-sig")


def k12(prefectures: range) -> list[list[str]]:
    return [row(kind, p) for p in prefectures for kind in ("D1(高校)", "H1(専修)")]


def higher() -> list[list[str]]:
    return [row("F1(大学)", p) for p in range(1, 48)] + [row("F2(短大)", 1), row("G1(高専)", 1)]


FILES = {
    "r8_e1": new_csv(k12(range(1, 22))), "r8_e2": new_csv(k12(range(22, 25))),
    "r8_h": new_csv(higher()), "r8_w": new_csv(k12(range(25, 48))),
    "r7_e": old_csv(k12(range(1, 25))), "r7_w": old_csv(k12(range(25, 48))), "r7_h": old_csv(higher()),
}


def fake_fetch(url: str) -> bytes:
    return PAGE.encode() if url.endswith(".html") else FILES[Path(url).stem]


class SchoolCodeDownloadTest(unittest.TestCase):
    def setUp(self) -> None:
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.out = Path(temp.name) / "codes"

    def download(self, status: str, **overrides: bytes) -> list[dict[str, str]]:
        with mock.patch.object(codes, "fetch", fake_fetch), mock.patch.dict(FILES, overrides):
            codes.download(codes.START_URL, self.out, status)
        with (self.out / "manifest.csv").open(encoding="utf-8", newline="") as file:
            return list(csv.DictReader(file))

    def test_releases_are_identified_by_heading_not_by_link_position(self) -> None:
        releases = codes.parse_releases(PAGE, codes.START_URL)
        self.assertEqual([(r.as_of, r.status, len(r.urls)) for r in releases],
                         [("2026-05-01", "provisional", 4), ("2025-05-01", "confirmed", 3)])

    def test_all_parts_of_the_provisional_release_are_kept(self) -> None:
        rows = [r for r in self.download("provisional") if r["as_of"] == "2026-05-01"]
        self.assertEqual([r["coverage"] for r in rows], ["k12", "k12", "higher", "k12"])
        self.assertTrue(all(r["sha256"] == hashlib.sha256(FILES[Path(r["source_url"]).stem]).hexdigest() for r in rows))

    def test_confirmed_release_keeps_every_higher_education_list_as_identity_evidence(self) -> None:
        rows = self.download("confirmed")
        self.assertEqual({r["as_of"] for r in rows if r["coverage"] == "k12"}, {"2025-05-01"})
        self.assertEqual([r["as_of"] for r in rows if r["coverage"] == "higher"], ["2026-05-01", "2025-05-01"])

    def test_missing_prefecture_fails_and_leaves_no_output(self) -> None:
        with self.assertRaisesRegex(RuntimeError, "47"):
            self.download("confirmed", r7_w=old_csv(k12(range(25, 47))))
        self.assertFalse(self.out.exists())

    def test_overlapping_parts_and_missing_school_type_fail(self) -> None:
        with self.assertRaisesRegex(RuntimeError, "duplicate"):
            self.download("confirmed", r7_w=old_csv(k12(range(24, 48))))
        with self.assertRaisesRegex(RuntimeError, "H1"):
            self.download("confirmed", r7_w=old_csv([r for r in k12(range(25, 48)) if r[1][:2] == "D1"]))

    def test_builders_read_both_formats_and_label_the_actual_year(self) -> None:
        for status, year in (("confirmed", "2025"), ("provisional", "2026")):
            with self.subTest(status=status):
                self.out = self.out.parent / status
                self.download(status)
                schools, faculties, _, _ = high_school.build_rows(self.out, False, "inferred")
                vocational_schools, _ = vocational.build_institutions(self.out, False)
                self.assertEqual((len(schools), len(vocational_schools)), (47, 47))
                self.assertEqual({r.source_fiscal_year_ad for r in [*schools, *vocational_schools]}, {year})
                self.assertEqual({r.name_source for r in faculties}, {"default_general_course"})


class ExcelSourceTest(unittest.TestCase):
    def setUp(self) -> None:
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.out = Path(temp.name) / "excels"

    def record(self, category: str = "university", year: int = 2025, sequence: str = "01") -> excels.ExcelRecord:
        return excels.ExcelRecord(
            index=1, category=category, category_label="", fiscal_year_label=f"令和{year - 2018}年度",
            fiscal_year_reiwa=year - 2018, fiscal_year_ad=year, source_page_title="", source_page_url="",
            file_label="", file_sequence=sequence, url="https://example.invalid/a.xlsx",
            output_path=str(self.out / "a.xlsx"), status="discovered", http_status=None, content_type=None,
            content_length=None, last_modified=None, bytes_written=None, sha256=None, downloaded_at=None, error=None)

    def test_correction_with_same_name_and_size_is_downloaded(self) -> None:
        self.out.mkdir()
        (self.out / "a.xlsx").write_bytes(b"old!")
        record = self.record()
        with mock.patch.object(excels, "fetch_bytes", return_value=(b"new!", {"content-length": "4"}, 200)):
            excels.download_record(record)
        self.assertEqual((self.out / "a.xlsx").read_bytes(), b"new!")
        self.assertEqual(record.sha256, hashlib.sha256(b"new!").hexdigest())

    def test_latest_year_is_selected_per_category(self) -> None:
        records = [self.record("university", 2026), self.record("university", 2025), self.record("junior_college", 2025)]
        self.assertEqual([(r.category, r.fiscal_year_ad) for r in excels.latest_per_category(records)],
                         [("university", 2026), ("junior_college", 2025)])
        rows = [{"category": r.category, "fiscal_year_ad": str(r.fiscal_year_ad)} for r in records]
        self.assertEqual([(r["category"], r["fiscal_year_ad"]) for r in mext_build.latest_rows(rows)],
                         [("university", "2026"), ("junior_college", "2025")])

    def test_only_course_names_become_part_of_a_department_name(self) -> None:
        def line(**cells: str) -> list[str | None]:
            return [None if f"c{n}" not in cells else cells[f"c{n}"] for n in range(1, 12)]
        rows = [
            line(c2="学科"), line(c2="学科", c4="専攻", c7="都道府県", c9="市区町村"),
            line(c2="生活学科_x000D_\n", c4="栄養専攻", c7="北海道", c9="旭川市"),
            line(c2="電子学科", c4="令和７年４月に改組（2029年に廃止）", c7="北海道", c9="旭川市"),
            line(c2="専攻科"), line(c2="専攻", c4="設置年月日", c5="都道府県", c7="市区町村"),
            line(c2="保育専攻", c4="昭和54年4月1日", c5="北海道", c7="旭川市"),
        ]
        self.assertEqual([(name, prefecture, city) for section in ("学科", "専攻科")
                          for _number, name, prefecture, city in mext_build.section_departments(rows, section)],
                         [("生活学科 栄養専攻", "北海道", "旭川市"), ("電子学科", "北海道", "旭川市"), ("保育専攻", "北海道", "旭川市")])
        kosen = [line(c2="専攻科"), line(c2="専攻", c4="入学定員", c5="修業年限"), line(c2="生産専攻", c4="8", c5="2")]
        self.assertEqual([item[1:] for item in mext_build.section_departments(kosen, "専攻科")], [("生産専攻", "", "")])
        with self.assertRaisesRegex(RuntimeError, "column D"):
            mext_build.section_departments([kosen[0], line(c2="専攻", c4="備考"), kosen[2]], "専攻科")


if __name__ == "__main__":
    unittest.main()
