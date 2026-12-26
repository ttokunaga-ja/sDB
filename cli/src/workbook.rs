//! 全国大学一覧・短期大学一覧・高等専門学校一覧の Excel を解析する。1シートが1校に対応する。

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::LazyLock;

use anyhow::{Context, Result, bail, ensure};
use calamine::{Data, Range, Reader, Xlsx, open_workbook};
use rayon::prelude::*;
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::academic_field::{classify_field, track_of};
use crate::history::History;
use crate::model::{
    DISPLAY_LANGUAGE, Department, Faculty, Institution, InstitutionPrefecture, REGION_CODE, Table, is_wrapper,
    normalize, public_id, read_manifest,
};

const PREFECTURES: [&str; 47] = [
    "北海道",
    "青森県",
    "岩手県",
    "宮城県",
    "秋田県",
    "山形県",
    "福島県",
    "茨城県",
    "栃木県",
    "群馬県",
    "埼玉県",
    "千葉県",
    "東京都",
    "神奈川県",
    "新潟県",
    "富山県",
    "石川県",
    "福井県",
    "山梨県",
    "長野県",
    "岐阜県",
    "静岡県",
    "愛知県",
    "三重県",
    "滋賀県",
    "京都府",
    "大阪府",
    "兵庫県",
    "奈良県",
    "和歌山県",
    "鳥取県",
    "島根県",
    "岡山県",
    "広島県",
    "山口県",
    "徳島県",
    "香川県",
    "愛媛県",
    "高知県",
    "福岡県",
    "佐賀県",
    "長崎県",
    "熊本県",
    "大分県",
    "宮崎県",
    "鹿児島県",
    "沖縄県",
];

/// 所在地の節の見出しは大学と短大・高専で異なる。
const UNIVERSITY_CAMPUSES: &str = "学部・研究科所在地（キャンパス名など）";
const COLLEGE_CAMPUSES: &str = "学科所在地（キャンパス名など）";

static TITLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:(国立|公立|私立) )?(.+?)(?:（(.+)）)?$").expect("valid pattern"));

#[derive(Clone, Deserialize)]
struct Source {
    index: String,
    category: String,
    fiscal_year_label: String,
    fiscal_year_ad: u32,
    file_label: String,
    file_sequence: String,
    output_path: String,
}

#[derive(Default, Serialize)]
pub struct Excluded {
    source_index: String,
    category: String,
    fiscal_year_label: String,
    file_label: String,
    file_sequence: String,
    output_path: String,
    reason: &'static str,
}

pub struct Output {
    pub latest: Table,
    pub history: History,
    pub excluded: Vec<Excluded>,
}

fn exclusion(source: &Source) -> Option<&'static str> {
    let sequence = source.file_sequence.as_str();
    match source.category.as_str() {
        "university" if matches!(sequence, "01" | "02" | "05") || sequence.starts_with("03-") => None,
        "junior_college" if sequence == "01" || sequence.starts_with("02-") => None,
        "university" | "junior_college" => Some("not_an_institution_workbook_for_current_schema"),
        "kosen" if sequence == "01" => None,
        "kosen" => Some("kosen_supplement_not_in_current_schema"),
        _ => Some("no_target_table_in_current_schema"),
    }
}

fn prefecture_code(address: &str) -> String {
    PREFECTURES
        .iter()
        .position(|name| address.starts_with(name))
        .map_or_else(String::new, |index| format!("JP-{:02}", index + 1))
}

/// 「国立 名称（英語名）」を (設置者, 名称, 英語名) に分ける。
fn parse_title(title: &str) -> (String, String, String) {
    let part =
        |found: &regex::Captures, index| found.get(index).map_or_else(String::new, |text| normalize(text.as_str()));
    TITLE.captures(title).map_or_else(Default::default, |found| (part(&found, 1), part(&found, 2), part(&found, 3)))
}

/// 同じシートから作る大学院・専攻科の機関名に付ける (英語, 日本語) の接尾辞。
fn suffixes(institution_type: &str, display: &str, english: &str) -> (&'static str, &'static str) {
    let lower = english.to_lowercase();
    match institution_type {
        "graduate_school" if display.contains("大学院大学") || display.ends_with("大学院") => ("", ""),
        "graduate_school" if english.is_empty() || lower.contains("graduate") => ("", "大学院"),
        "graduate_school" => (" Graduate School", "大学院"),
        "technical_college_advanced" => (
            if english.is_empty() || lower.contains("advanced") { "" } else { " Advanced Course" },
            if display.ends_with("専攻科") { "" } else { "専攻科" },
        ),
        _ => ("", ""),
    }
}

/// 学科・専攻の節で、名称の続き・都道府県・市区町村が入る列。節によって並びが異なるため見出しから読む。
struct Columns {
    detail: Option<usize>,
    prefecture: Option<usize>,
    city: Option<usize>,
}

impl Columns {
    fn of(header: &[String]) -> Result<Self> {
        let column = |name: &str| header.iter().position(|value| value == name).map(|index| index + 1);
        let detail = match cell(header, 4) {
            "学科" | "専攻" | "コース等" => Some(4),
            // 短大の専攻科は設置年月日、高専の専攻科は入学定員で、名称ではない。
            "設置年月日" | "入学定員" => None,
            other => bail!("unknown column D in section header: {other:?}"),
        };
        Ok(Self { detail, prefecture: column("都道府県"), city: column("市区町村") })
    }
}

fn optional(row: &[String], column: Option<usize>) -> &str {
    column.map_or("", |column| cell(row, column))
}

/// Excel の列番号 (A = 1) で読む。
fn cell(row: &[String], column: usize) -> &str {
    row.get(column - 1).map_or("", String::as_str)
}

fn is_heading(row: &[String]) -> bool {
    !cell(row, 2).is_empty() && row.iter().filter(|value| !value.is_empty()).count() == 1
}

struct Sheet<'a> {
    source: &'a Source,
    name: String,
    title: String,
    rows: Vec<Vec<String>>,
}

impl<'a> Sheet<'a> {
    fn new(source: &'a Source, name: String, range: &Range<Data>) -> Self {
        // Range は最初の値から始まるため、A1 起点の行・列番号に揃える。
        let (top, left) = range.start().map_or((0, 0), |(row, column)| (row as usize, column as usize));
        let mut rows = vec![Vec::new(); top];
        rows.extend(range.rows().map(|row| {
            let values = row.iter().map(|value| normalize(&value.to_string()));
            std::iter::repeat_n(String::new(), left).chain(values).collect()
        }));
        let title = rows.first().map_or("", |row| cell(row, 2)).to_owned();
        Self { source, name, title, rows }
    }

    fn heading(&self, heading: &str) -> Option<usize> {
        self.rows.iter().position(|row| cell(row, 2) == heading && is_heading(row))
    }

    fn columns(&self, heading: &str) -> Result<Columns> {
        let header = self.heading(heading).and_then(|start| self.rows.get(start + 1));
        Columns::of(header.context("section header not found")?)
            .with_context(|| format!("sheet {}, section {heading}", self.name))
    }

    /// 見出しと列名行に続くデータ行を (Excel の行番号, 行) で返す。
    fn section(&self, heading: &str) -> Vec<(usize, &[String])> {
        let Some(start) = self.heading(heading) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        let mut blanks = 0;
        for (index, row) in self.rows.iter().enumerate().skip(start + 2) {
            if is_heading(row) {
                break;
            }
            if row.iter().all(String::is_empty) {
                blanks += usize::from(!found.is_empty());
                if blanks >= 10 {
                    break;
                }
                continue;
            }
            blanks = 0;
            if cell(row, 2) != heading {
                found.push((index + 1, row.as_slice()));
            }
        }
        found
    }

    fn address(&self) -> String {
        let campus = (self.source.category != "university")
            .then(|| self.section(COLLEGE_CAMPUSES))
            .and_then(|rows| rows.into_iter().map(|(_, row)| cell(row, 9)).find(|address| !address.is_empty()));
        campus.unwrap_or_else(|| self.rows.get(4).map_or("", |row| cell(row, 12))).to_owned()
    }

    fn parse(&self) -> Result<Table> {
        let mut tables = Table::default();
        if self.source.category == "university" {
            for (institution_type, section) in [("university", "学部"), ("graduate_school", "研究科")] {
                let rows: Vec<_> = self
                    .section(section)
                    .into_iter()
                    .filter(|(_, row)| !cell(row, 2).is_empty() && !cell(row, 4).is_empty())
                    .collect();
                if rows.is_empty() {
                    continue;
                }
                let columns = self.columns(section)?;
                let institution = self.institution(&mut tables, institution_type);
                for (number, row) in rows {
                    let faculty = self.faculty(&mut tables, &institution, cell(row, 2), section, number);
                    self.department(&mut tables, &faculty, cell(row, 4), number, row, &columns);
                }
            }
            if let Some(university) = tables.institutions.iter().find(|row| row.institution_type == "university") {
                let id = university.public_id.clone();
                self.courses(&mut tables, &id)?;
            }
            return Ok(tables);
        }
        let kosen = self.source.category == "kosen";
        let (institution_type, wrapper) =
            if kosen { ("technical_college", "本科") } else { ("junior_college", "短期大学") };
        let institution = self.institution(&mut tables, institution_type);
        let faculty = self.faculty(&mut tables, &institution, wrapper, "学科", 0);
        self.named(&mut tables, &faculty, "学科")?;
        if self.section("専攻科").is_empty() {
            return Ok(tables);
        }
        let parent = if kosen { self.institution(&mut tables, "technical_college_advanced") } else { institution };
        self.courses(&mut tables, &parent)?;
        Ok(tables)
    }

    fn courses(&self, tables: &mut Table, institution: &str) -> Result<()> {
        if self.section("専攻科").is_empty() {
            return Ok(());
        }
        let faculty = self.faculty(tables, institution, "専攻科", "専攻科", 0);
        self.named(tables, &faculty, "専攻科")
    }

    /// 節の各行を、名称の続きの列があれば「学科名 専攻名」とつないで学科にする。
    fn named(&self, tables: &mut Table, faculty: &Faculty, section: &str) -> Result<()> {
        let rows = self.section(section);
        if rows.is_empty() {
            return Ok(());
        }
        let columns = self.columns(section)?;
        for (number, row) in rows {
            // コース名の欄に書かれた「令和７年４月に改組（…）」のような注記は名称ではない。
            let detail = optional(row, columns.detail).split(' ').filter(|part| !part.contains("改組"));
            let name = normalize(&std::iter::once(cell(row, 2)).chain(detail).collect::<Vec<_>>().join(" "));
            if !name.is_empty() {
                self.department(tables, faculty, &name, number, row, &columns);
            }
        }
        Ok(())
    }

    fn institution(&self, tables: &mut Table, institution_type: &str) -> String {
        let (prefix, mut base, english) = parse_title(&self.title);
        if base.is_empty() {
            base.clone_from(&self.name);
        }
        let (suffix_english, suffix) = suffixes(institution_type, &base, &english);
        let display_name = format!("{base}{suffix}");
        let (name, name_source) = if english.is_empty() {
            (display_name.clone(), "fallback_display_name")
        } else {
            (format!("{english}{suffix_english}"), "source_english")
        };
        let id = public_id("institution", &format!("{institution_type}|{display_name}|{REGION_CODE}"));
        let address = self.address();
        let prefecture = prefecture_code(&address);

        // 機関は単一の住所しか持たないため、本部と全キャンパスの県は別表に持つ。
        let campuses = [UNIVERSITY_CAMPUSES, COLLEGE_CAMPUSES].into_iter().flat_map(|heading| self.section(heading));
        let codes = campuses.map(|(_, row)| prefecture_code(cell(row, 9))).chain([prefecture.clone()]);
        tables.prefectures.extend(
            codes
                .filter(|code| !code.is_empty())
                .map(|prefecture_code| InstitutionPrefecture { institution_public_id: id.clone(), prefecture_code }),
        );
        tables.institutions.push(Institution {
            public_id: id.clone(),
            name,
            display_name,
            display_language: DISPLAY_LANGUAGE.into(),
            region_code: REGION_CODE.into(),
            institution_type: institution_type.into(),
            prefecture_code: prefecture,
            address,
            source_fiscal_year_label: self.source.fiscal_year_label.clone(),
            source_fiscal_year_ad: self.source.fiscal_year_ad.to_string(),
            source_category: self.source.category.clone(),
            source_file_label: self.source.file_label.clone(),
            source_workbook_path: self.source.output_path.clone(),
            source_sheet_name: self.name.clone(),
            source_title: self.title.clone(),
            source_name_prefix: prefix,
            source_name_english: english,
            name_source: name_source.into(),
            school_code: self.rows.get(4).map_or("", |row| cell(row, 2)).into(),
            ..Default::default()
        });
        id
    }

    fn faculty(&self, tables: &mut Table, institution: &str, name: &str, section: &str, row: usize) -> Faculty {
        let faculty = Faculty {
            public_id: public_id("faculty", &format!("{institution}|{name}")),
            institution_public_id: institution.into(),
            name: name.into(),
            display_name: name.into(),
            display_language: DISPLAY_LANGUAGE.into(),
            region_code: REGION_CODE.into(),
            academic_field: classify_field(name).into(),
            source_section: section.into(),
            source_row: row,
            source_fiscal_year_label: self.source.fiscal_year_label.clone(),
            source_category: self.source.category.clone(),
            source_file_label: self.source.file_label.clone(),
            source_workbook_path: self.source.output_path.clone(),
            source_sheet_name: self.name.clone(),
            name_source: "fallback_display_name".into(),
            ..Default::default()
        };
        tables.faculties.push(faculty.clone());
        faculty
    }

    fn department(
        &self,
        tables: &mut Table,
        faculty: &Faculty,
        name: &str,
        number: usize,
        row: &[String],
        columns: &Columns,
    ) {
        // 学科名で分類できなければ学部の分野を継承する。
        let field = Some(classify_field(name)).filter(|field| !field.is_empty()).unwrap_or(&faculty.academic_field);
        tables.departments.push(Department {
            public_id: public_id("department", &format!("{}|{name}", faculty.public_id)),
            faculty_public_id: faculty.public_id.clone(),
            name: name.into(),
            display_name: name.into(),
            display_language: DISPLAY_LANGUAGE.into(),
            region_code: REGION_CODE.into(),
            academic_field: field.into(),
            academic_track: track_of(field).into(),
            source_section: faculty.source_section.clone(),
            source_row: number,
            source_prefecture_code: prefecture_code(optional(row, columns.prefecture)),
            source_prefecture_name: optional(row, columns.prefecture).into(),
            source_city: optional(row, columns.city).into(),
            source_fiscal_year_label: self.source.fiscal_year_label.clone(),
            source_category: self.source.category.clone(),
            source_file_label: self.source.file_label.clone(),
            source_workbook_path: self.source.output_path.clone(),
            source_sheet_name: self.name.clone(),
            name_source: "fallback_display_name".into(),
            ..Default::default()
        });
    }
}

fn read_workbook(source: &Source) -> Result<Vec<Table>> {
    let mut workbook: Xlsx<_> = open_workbook(&source.output_path)?;
    let names = workbook.sheet_names();
    ensure!(!names.is_empty(), "no worksheets");
    names
        .into_iter()
        .map(|name| {
            let range = workbook.worksheet_range(&name)?;
            Sheet::new(source, name, &range).parse()
        })
        .collect()
}

/// 同じ親の同じ名称は最初に現れた行を採る。
fn first_wins<T>(rows: impl Iterator<Item = T>, key: impl Fn(&T) -> (String, String)) -> Vec<T> {
    let mut seen = HashSet::new();
    rows.filter(|row| seen.insert(key(row))).collect()
}

/// 資料の記載順に結合し、同じ機関・学部・学科の重複を除く。
fn combine<'a>(parts: impl Iterator<Item = &'a Table>) -> Table {
    let mut all = Table::default();
    for tables in parts.cloned() {
        all.extend(tables);
    }
    all.institutions =
        first_wins(all.institutions.into_iter(), |row| (row.institution_type.clone(), row.display_name.clone()));
    all.faculties =
        first_wins(all.faculties.into_iter(), |row| (row.institution_public_id.clone(), row.display_name.clone()));
    all.departments =
        first_wins(all.departments.into_iter(), |row| (row.faculty_public_id.clone(), row.display_name.clone()));
    let types: HashMap<&str, &str> =
        all.institutions.iter().map(|row| (row.public_id.as_str(), row.institution_type.as_str())).collect();
    for faculty in &mut all.faculties {
        if is_wrapper(types[faculty.institution_public_id.as_str()], &faculty.display_name) {
            faculty.name_source = "presentation_wrapper".into();
        }
    }
    all
}

/// 区分ごとの最新年度の表と、取得した全年度の行を返す。
pub fn build(manifest: &Path) -> Result<Output> {
    let sources: Vec<Source> = read_manifest(manifest)?;
    // 公開時期は区分で異なるため、最新年度は区分ごとに選ぶ。
    let mut latest: HashMap<&str, u32> = HashMap::new();
    for source in &sources {
        let year = latest.entry(&source.category).or_default();
        *year = source.fiscal_year_ad.max(*year);
    }
    let is_latest = |source: &Source| source.fiscal_year_ad == latest[source.category.as_str()];
    let (included, skipped): (Vec<&Source>, Vec<&Source>) =
        sources.iter().partition(|source| exclusion(source).is_none());
    let parsed: Vec<(&Source, Vec<Table>)> = included
        .into_par_iter()
        .map(|source| Ok((source, read_workbook(source).with_context(|| source.output_path.clone())?)))
        .collect::<Result<_>>()?;

    let latest_table = combine(parsed.iter().filter(|(source, _)| is_latest(source)).flat_map(|(_, sheets)| sheets));
    let excluded: Vec<Excluded> = skipped
        .into_iter()
        .filter(|source| is_latest(source))
        .map(|source| Excluded {
            source_index: source.index.clone(),
            category: source.category.clone(),
            fiscal_year_label: source.fiscal_year_label.clone(),
            file_label: source.file_label.clone(),
            file_sequence: source.file_sequence.clone(),
            output_path: source.output_path.clone(),
            reason: exclusion(source).expect("skipped sources have a reason"),
        })
        .collect();

    let mut history = History::default();
    for year in parsed.iter().map(|(source, _)| source.fiscal_year_ad).collect::<BTreeSet<_>>() {
        history.add(combine(
            parsed.iter().filter(|(source, _)| source.fiscal_year_ad == year).flat_map(|(_, sheets)| sheets),
        ));
    }
    Ok(Output { latest: latest_table, history, excluded })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(category: &str, title: &str, rows: &[(u32, u32, &str)]) -> Table {
        let source = Source {
            index: "1".into(),
            category: category.into(),
            fiscal_year_label: "令和7年度".into(),
            fiscal_year_ad: 2025,
            file_label: "一覧".into(),
            file_sequence: "01".into(),
            output_path: "book.xlsx".into(),
        };
        let mut range = Range::new((0, 1), (40, 11));
        range.set_value((0, 1), Data::String(title.into()));
        for (row, column, value) in rows {
            range.set_value((row - 1, column - 1), Data::String((*value).into()));
        }
        Sheet::new(&source, "sheet".into(), &range).parse().unwrap()
    }

    fn names<T>(rows: &[T], name: impl Fn(&T) -> &String) -> Vec<&str> {
        rows.iter().map(|row| name(row).as_str()).collect()
    }

    #[test]
    fn university_sheet_yields_university_and_graduate_school() {
        let tables = sheet(
            "university",
            "国立　北海道大学（Hokkaido University）",
            &[
                (5, 12, "北海道札幌市"),
                (7, 2, "学部"),
                (8, 2, "学部"),
                (8, 4, "学科"),
                (8, 7, "都道府県"),
                (8, 9, "市区町村"),
                (9, 2, "文学部"),
                (9, 4, "人文科学科"),
                (9, 7, "北海道"),
                (9, 9, "札幌市"),
                (11, 2, "研究科"),
                (12, 2, "研究科"),
                (12, 4, "専攻"),
                (13, 2, "工学研究科"),
                (13, 4, "機械専攻"),
                (15, 2, UNIVERSITY_CAMPUSES),
                (16, 2, "名称"),
                (16, 9, "所在地"),
                (17, 2, "東京"),
                (17, 9, "東京都港区"),
            ],
        );
        assert_eq!(names(&tables.institutions, |row| &row.display_name), ["北海道大学", "北海道大学大学院"]);
        assert_eq!(
            names(&tables.institutions, |row| &row.name),
            ["Hokkaido University", "Hokkaido University Graduate School"]
        );
        assert_eq!(tables.institutions[0].public_id, "PKXleWFN");
        assert_eq!(names(&tables.departments, |row| &row.public_id)[0], "hPdGtI6k");
        assert_eq!(
            (tables.departments[0].source_row, tables.departments[0].source_prefecture_code.as_str()),
            (9, "JP-01")
        );
        let codes: Vec<_> = tables.prefectures.iter().map(|row| row.prefecture_code.as_str()).collect();
        assert_eq!(codes.len(), 4);
        assert!(codes.contains(&"JP-13"));
    }

    #[test]
    fn establishment_date_of_a_junior_college_course_is_not_part_of_its_name() {
        let tables = sheet(
            "junior_college",
            "私立 旭川短期大学",
            &[
                (7, 2, "学科"),
                (8, 2, "学科"),
                (8, 4, "専攻"),
                (8, 7, "都道府県"),
                (9, 2, "食物栄養学科"),
                (9, 4, "栄養専攻"),
                (9, 7, "北海道"),
                (11, 2, "専攻科"),
                (12, 2, "専攻"),
                (12, 4, "設置年月日"),
                (12, 5, "都道府県"),
                (12, 7, "市区町村"),
                (13, 2, "保育専攻"),
                (13, 4, "昭和54年4月1日"),
                (13, 5, "北海道"),
                (13, 7, "旭川市"),
            ],
        );
        assert_eq!(names(&tables.departments, |row| &row.display_name), ["食物栄養学科 栄養専攻", "保育専攻"]);
        assert_eq!(
            (tables.departments[1].source_prefecture_code.as_str(), tables.departments[1].source_city.as_str()),
            ("JP-01", "旭川市")
        );
    }

    #[test]
    fn kosen_sheet_separates_the_advanced_course_institution() {
        let tables = sheet(
            "kosen",
            "国立 函館工業高等専門学校",
            &[
                (7, 2, "学科"),
                (8, 2, "学科"),
                (8, 4, "コース等"),
                (9, 2, "生産システム工学科"),
                (9, 4, "電気工学科が統合して改組\r\n機械コース"),
                (11, 2, "専攻科"),
                (12, 2, "専攻"),
                (12, 4, "入学定員"),
                (13, 2, "物質環境工学専攻"),
                (13, 4, "4"),
                (15, 2, COLLEGE_CAMPUSES),
                (16, 9, "所在地"),
                (17, 2, "本校"),
                (17, 9, "北海道函館市"),
            ],
        );
        assert_eq!(
            names(&tables.institutions, |row| &row.display_name),
            ["函館工業高等専門学校", "函館工業高等専門学校専攻科"]
        );
        assert_eq!(names(&tables.faculties, |row| &row.display_name), ["本科", "専攻科"]);
        assert_eq!(
            names(&tables.departments, |row| &row.display_name),
            ["生産システム工学科 機械コース", "物質環境工学専攻"]
        );
        assert_eq!(tables.institutions[0].prefecture_code, "JP-01");
    }
}
