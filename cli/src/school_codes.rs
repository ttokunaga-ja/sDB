//! 学校コード一覧を読み、高校 (D1) と専修学校 (H1) の表と、対象の学校種の一覧を作る。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::academic_field::classify_field;
use crate::history::History;
use crate::model::{
    DISPLAY_LANGUAGE, Faculty, Institution, InstitutionPrefecture, REGION_CODE, Table, normalize, public_id,
    read_manifest, sha256_hex,
};
use crate::school_code_sources::{Coverage, Status};

/// 高等学校学科コード表の (コード, 名称)。
const CATALOG: [(&str, &str); 18] = [
    ("110", "普通科"),
    ("120", "学際領域学科"),
    ("130", "地域社会学科"),
    ("140", "その他普通科"),
    ("200", "農業に関する学科"),
    ("300", "工業に関する学科"),
    ("400", "商業に関する学科"),
    ("500", "水産に関する学科"),
    ("600", "家庭に関する学科"),
    ("700", "看護に関する学科"),
    ("720", "情報に関する学科"),
    ("750", "福祉に関する学科"),
    ("800", "その他の専門教育を施す学科"),
    ("801", "理数関係"),
    ("802", "外国語関係"),
    ("803", "音楽・美術関係"),
    ("804", "体育関係"),
    ("900", "総合学科"),
];

/// 校名からの推定に使う語。上から順に評価する。
const INFERENCE_ORDER: [(&[&str], &str); 13] = [
    (&["総合"], "900"),
    (&["農業", "農林", "園芸"], "200"),
    (&["工業", "工科", "工芸", "機械", "電気", "科学技術"], "300"),
    (&["商業", "ビジネス"], "400"),
    (&["水産", "海洋"], "500"),
    (&["家庭", "家政", "生活"], "600"),
    (&["看護"], "700"),
    (&["情報"], "720"),
    (&["福祉"], "750"),
    (&["理数"], "801"),
    (&["国際", "外国語"], "802"),
    (&["音楽", "美術", "芸術"], "803"),
    (&["体育", "スポーツ"], "804"),
];

#[derive(Deserialize)]
struct Source {
    as_of: String,
    status: Status,
    coverage: Coverage,
    output_path: String,
    sha256: String,
}

pub struct School {
    pub code: String,
    /// 学校種コードの先頭2文字 (D1 = 高校、F1 = 大学など)。
    pub kind: String,
    /// 学校種の表記 (「D1(高校)」)。
    kind_label: String,
    pub prefecture: String,
    main_campus: bool,
    name: String,
    address: String,
    closed_on: String,
    successor: String,
}

/// 学校コード一覧の1行。改称・廃止・移行を年度をまたいで追うために、時点ごとに残す。
#[derive(Default, Serialize)]
pub struct SchoolCode {
    as_of: String,
    status: Status,
    school_code: String,
    school_type: String,
    prefecture_code: String,
    main_campus: bool,
    name: String,
    address: String,
    closed_on: String,
    successor_code: String,
}

pub struct Output {
    pub latest: Table,
    pub history: History,
    pub codes: Vec<SchoolCode>,
}

/// 令和7年までは CP932、令和8年からは UTF-8 BOM + タイトル行 + 改行入り列名で公開されている。
pub fn parse(data: &[u8]) -> Result<Vec<School>> {
    let text = match data.strip_prefix(b"\xef\xbb\xbf") {
        Some(utf8) => std::str::from_utf8(utf8)?.to_owned(),
        None => {
            let (text, _, malformed) = encoding_rs::SHIFT_JIS.decode(data);
            ensure!(!malformed, "invalid CP932 data");
            text.into_owned()
        }
    };
    let mut reader = csv::ReaderBuilder::new().has_headers(false).flexible(true).from_reader(text.as_bytes());
    let mut records = reader.records();
    let header: Vec<String> = loop {
        let record = records.next().context("school-code header not found")??;
        let names: Vec<String> = record.iter().map(|name| name.split_whitespace().collect()).collect();
        if names.first().is_some_and(|name| name == "学校コード") {
            break names;
        }
    };
    let column =
        |name: &str| header.iter().position(|item| item == name).with_context(|| format!("missing column {name}"));
    let (code, kind, prefecture, branch) =
        (column("学校コード")?, column("学校種")?, column("都道府県番号")?, column("本分校")?);
    let (name, address) = (column("学校名")?, column("学校所在地")?);
    let (closed, successor) = (column("属性情報廃止年月日")?, column("移行後の学校コード")?);
    let mut schools = Vec::new();
    for record in records {
        let record = record?;
        if record.iter().all(str::is_empty) {
            continue;
        }
        ensure!(record.len() == header.len(), "column count mismatch: {record:?}");
        let number: String = record[prefecture].chars().take_while(char::is_ascii_digit).collect();
        ensure!(matches!(number.parse(), Ok(1..=47)), "unknown prefecture: {}", &record[prefecture]);
        schools.push(School {
            code: record[code].into(),
            kind: record[kind].chars().take(2).collect(),
            kind_label: record[kind].into(),
            prefecture: format!("JP-{number:0>2}"),
            main_campus: record[branch].starts_with('1'),
            name: normalize(&record[name]),
            address: normalize(&record[address]),
            closed_on: record[closed].into(),
            successor: record[successor].into(),
        });
    }
    Ok(schools)
}

fn infer_faculty(school: &str) -> (&'static str, &'static str, &'static str) {
    let inferred = INFERENCE_ORDER.iter().find(|(words, _)| words.iter().any(|word| school.contains(word)));
    let (code, source) = match inferred {
        Some((_, code)) => (*code, "inferred_from_school_name"),
        None => ("110", "default_general_course"),
    };
    let (_, name) = CATALOG.iter().find(|row| row.0 == code).expect("inferred code is in the catalog");
    (code, name, source)
}

/// 公開元で CP932 にない文字が「?」に置き換わった値か。元からの全角の「？」は含まない。
fn is_damaged(value: &str) -> bool {
    value.contains('?')
}

/// 「?」の位置だけが異なる、同じ学校の別の年度の値で直す。根拠がなければ公開されたままにする。
fn restore(damaged: &mut String, others: &[String]) {
    let matches = |other: &&String| {
        other.chars().count() == damaged.chars().count()
            && damaged.chars().zip(other.chars()).all(|(broken, intact)| broken == '?' || broken == intact)
    };
    if let Some(intact) = others.iter().find(matches) {
        *damaged = intact.clone();
    }
}

/// 各版は新しい順に参照し、最も新しい無傷の表記を採る。
fn restore_damaged(releases: &mut [(&str, Vec<School>)]) {
    let codes: BTreeSet<String> = releases
        .iter()
        .flat_map(|(_, schools)| schools)
        .filter(|school| is_damaged(&school.name) || is_damaged(&school.address))
        .map(|school| school.code.clone())
        .collect();
    let mut newest_first: Vec<&(&str, Vec<School>)> = releases.iter().collect();
    newest_first.sort_by(|a, b| b.0.cmp(a.0));
    let mut intact: BTreeMap<String, (Vec<String>, Vec<String>)> = BTreeMap::new();
    for school in
        newest_first.into_iter().flat_map(|(_, schools)| schools).filter(|school| codes.contains(&school.code))
    {
        let (names, addresses) = intact.entry(school.code.clone()).or_default();
        names.extend((!is_damaged(&school.name)).then(|| school.name.clone()));
        addresses.extend((!is_damaged(&school.address)).then(|| school.address.clone()));
    }
    for school in releases.iter_mut().flat_map(|(_, schools)| schools) {
        let Some((names, addresses)) = intact.get(&school.code) else { continue };
        if is_damaged(&school.name) {
            restore(&mut school.name, names);
        }
        if is_damaged(&school.address) {
            restore(&mut school.address, addresses);
        }
    }
}

fn high_school_faculty(school: &School, institution: &Institution) -> Faculty {
    let (code, name, name_source) = infer_faculty(&school.name);
    Faculty {
        public_id: public_id("high_school_faculty", &format!("{}|{code}|{name}", school.code)),
        institution_public_id: institution.public_id.clone(),
        name: name.into(),
        display_name: name.into(),
        display_language: DISPLAY_LANGUAGE.into(),
        region_code: REGION_CODE.into(),
        academic_field: classify_field(name).into(),
        source_section: format!("high_school_department_code:{code}"),
        source_fiscal_year_label: institution.source_fiscal_year_label.clone(),
        source_category: "school_code_with_department_code_catalog".into(),
        source_file_label: "学校コード一覧 + 高等学校学科コード表".into(),
        source_workbook_path: institution.source_workbook_path.clone(),
        name_source: name_source.into(),
        ..Default::default()
    }
}

/// 1つの公表分から、廃止・分校を除いた高校と専修学校の表を作る。
fn table(parts: &[(&Source, &[School])]) -> Result<Table> {
    let mut table = Table::default();
    for (kind, institution_type, namespace) in
        [("D1", "high_school", "high_school_institution"), ("H1", "vocational_school", "vocational_school_institution")]
    {
        for (source, schools) in parts {
            let [year, month, day] = source.as_of.split('-').collect::<Vec<_>>()[..] else {
                bail!("invalid as_of: {}", source.as_of);
            };
            let (reiwa, month, day) = (year.parse::<u32>()? - 2018, month.parse::<u32>()?, day.parse::<u32>()?);
            for school in
                schools.iter().filter(|school| school.kind == kind && school.closed_on.is_empty() && school.main_campus)
            {
                let institution = Institution {
                    public_id: public_id(namespace, &school.code),
                    name: school.name.clone(),
                    display_name: school.name.clone(),
                    display_language: DISPLAY_LANGUAGE.into(),
                    region_code: REGION_CODE.into(),
                    institution_type: institution_type.into(),
                    prefecture_code: school.prefecture.clone(),
                    address: school.address.clone(),
                    source_fiscal_year_label: format!("令和{reiwa}年度"),
                    source_fiscal_year_ad: year.into(),
                    source_category: "school_code".into(),
                    source_file_label: format!("令和{reiwa}年{month}月{day}日時点 学校コード一覧"),
                    source_workbook_path: source.output_path.clone(),
                    source_title: format!("{} {}", school.kind_label, school.name),
                    name_source: "fallback_display_name".into(),
                    school_code: school.code.clone(),
                    ..Default::default()
                };
                table.prefectures.insert(InstitutionPrefecture {
                    institution_public_id: institution.public_id.clone(),
                    prefecture_code: school.prefecture.clone(),
                });
                if kind == "D1" {
                    table.faculties.push(high_school_faculty(school, &institution));
                }
                table.institutions.push(institution);
            }
        }
    }
    Ok(table)
}

/// 最新の公表分の表、取得した全公表分の行、対象の学校種の学校コード一覧を返す。
pub fn build(manifest: &Path) -> Result<Output> {
    let sources: Vec<Source> = read_manifest(manifest)?;
    let parsed: Vec<Vec<School>> = sources
        .par_iter()
        .map(|source| {
            let data = std::fs::read(&source.output_path).with_context(|| source.output_path.clone())?;
            ensure!(sha256_hex(&data) == source.sha256, "checksum mismatch: {}", source.output_path);
            parse(&data).with_context(|| source.output_path.clone())
        })
        .collect::<Result<_>>()?;
    let mut releases: Vec<(&str, Vec<School>)> =
        sources.iter().map(|source| source.as_of.as_str()).zip(parsed).collect();
    restore_damaged(&mut releases);
    let parsed: Vec<Vec<School>> = releases.into_iter().map(|(_, schools)| schools).collect();

    let k12: Vec<(&Source, &[School])> = sources
        .iter()
        .zip(&parsed)
        .filter(|(source, _)| source.coverage == Coverage::K12)
        .map(|(source, schools)| (source, schools.as_slice()))
        .collect();
    let mut history = History::default();
    let mut latest = Table::default();
    for as_of in k12.iter().map(|(source, _)| source.as_of.as_str()).collect::<BTreeSet<_>>() {
        let parts: Vec<_> = k12.iter().filter(|(source, _)| source.as_of == as_of).copied().collect();
        latest = table(&parts)?;
        history.add(latest.clone());
    }
    ensure!(!latest.institutions.is_empty(), "no k12 schools in {}", manifest.display());

    let codes = sources
        .iter()
        .zip(parsed)
        .flat_map(|(source, schools)| schools.into_iter().map(move |school| (source, school)))
        .filter(|(_, school)| matches!(school.kind.as_str(), "D1" | "F1" | "F2" | "G1" | "H1"))
        .map(|(source, school)| SchoolCode {
            as_of: source.as_of.clone(),
            status: source.status,
            school_code: school.code,
            school_type: school.kind,
            prefecture_code: school.prefecture,
            main_campus: school.main_campus,
            name: school.name,
            address: school.address,
            closed_on: school.closed_on,
            successor_code: school.successor,
        })
        .collect();
    Ok(Output { latest, history, codes })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROW: &str = "D101,D1(高校),01(北海道),1(国),1(本),北海道　工業高校,札幌市,,,,,\r\n";

    fn old_format(row: &str) -> String {
        format!(
            "学校コード,学校種,都道府県番号,設置区分,本分校,学校名,学校所在地,郵便番号,属性情報設定年月日,属性情報廃止年月日,旧学校調査番号,移行後の学校コード\r\n{row}"
        )
    }

    #[test]
    fn both_published_formats_parse_to_the_same_rows() {
        let old = old_format(ROW);
        let new = format!(
            "\u{feff}文部科学省　学校コード一覧,,,,,,,,,,更新日：,2026/5/20\r\n学校コード,学校種,都道府県番号,\"設置\r\n区分\",本分校,学校名,学校所在地,郵便番号,\"属性情報\n設定年月日\",\"属性情報\r\n廃止年月日\",\"旧学校\n調査番号\",移行後の学校コード\r\n{ROW}"
        );
        let (cp932, _, _) = encoding_rs::SHIFT_JIS.encode(&old);
        for data in [cp932.as_ref(), new.as_bytes()] {
            let schools = parse(data).unwrap();
            assert_eq!(schools.len(), 1);
            assert_eq!((schools[0].name.as_str(), schools[0].prefecture.as_str()), ("北海道 工業高校", "JP-01"));
            assert!(schools[0].main_campus && schools[0].closed_on.is_empty());
        }
        // 令和4年版は都道府県番号がゼロ埋めされていない。
        let unpadded = parse(&encoding_rs::SHIFT_JIS.encode(&old_format(&ROW.replace("01(北海道)", "1"))).0).unwrap();
        assert_eq!(unpadded[0].prefecture, "JP-01");
        assert!(parse("別の表,x\r\n".as_bytes()).is_err());
    }

    #[test]
    fn faculty_is_marked_as_inferred_or_default() {
        assert_eq!(infer_faculty("総合工業高校"), ("900", "総合学科", "inferred_from_school_name"));
        assert_eq!(infer_faculty("県立第一高校"), ("110", "普通科", "default_general_course"));
    }

    #[test]
    fn characters_lost_by_the_publisher_come_from_another_year_of_the_same_school() {
        let read = |name: &str, address: &str| {
            let text = format!(
                "\u{feff}{}",
                old_format(&format!("D1A,D1(高校),13(東京),3(私),1(本),{name},{address},,,,,\r\n"))
            );
            parse(text.as_bytes()).unwrap()
        };
        let mut releases = [
            ("2024-05-01", read("麹町学園", "麹町３－８")),
            ("2025-05-01", read("麴町学園", "別の住所")),
            ("2026-05-01", read("?町学園", "麹町３?８")),
            ("2027-05-01", read("?町女学園", "麹町")),
        ];
        restore_damaged(&mut releases);
        let found: Vec<_> =
            releases.iter().map(|(_, rows)| (rows[0].name.as_str(), rows[0].address.as_str())).collect();
        assert_eq!(found[2], ("麴町学園", "麹町３－８"));
        assert_eq!(found[3], ("?町女学園", "麹町"), "a renamed school is left as published");
    }
}
