//! CSV の行定義と public_id の生成。

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};

pub const REGION_CODE: &str = "JP";
pub const DISPLAY_LANGUAGE: &str = "ja";
const ALPHABET: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

#[derive(Clone, Default, Serialize)]
pub struct Institution {
    pub public_id: String,
    pub name: String,
    pub display_name: String,
    pub display_language: String,
    pub region_code: String,
    pub institution_type: String,
    pub prefecture_code: String,
    pub address: String,
    pub website_url: String,
    pub deleted_at: String,
    pub source_fiscal_year_label: String,
    pub source_fiscal_year_ad: String,
    pub source_category: String,
    pub source_file_label: String,
    pub source_workbook_path: String,
    pub source_sheet_name: String,
    pub source_title: String,
    pub source_name_prefix: String,
    pub source_name_english: String,
    pub name_source: String,
    /// 改称しても変わらない文科省の学校コード。年度をまたぐ対応付けにだけ使う。
    #[serde(skip)]
    pub school_code: String,
}

#[derive(Clone, Default, Serialize)]
pub struct Faculty {
    pub public_id: String,
    pub institution_public_id: String,
    pub name: String,
    pub display_name: String,
    pub display_language: String,
    pub region_code: String,
    pub academic_field: String,
    pub deleted_at: String,
    pub source_section: String,
    pub source_row: usize,
    pub source_fiscal_year_label: String,
    pub source_category: String,
    pub source_file_label: String,
    pub source_workbook_path: String,
    pub source_sheet_name: String,
    pub name_source: String,
}

#[derive(Clone, Default, Serialize)]
pub struct Department {
    pub public_id: String,
    pub faculty_public_id: String,
    pub name: String,
    pub display_name: String,
    pub display_language: String,
    pub region_code: String,
    pub academic_field: String,
    pub academic_track: String,
    pub deleted_at: String,
    pub source_section: String,
    pub source_row: usize,
    pub source_prefecture_code: String,
    pub source_prefecture_name: String,
    pub source_city: String,
    pub source_fiscal_year_label: String,
    pub source_category: String,
    pub source_file_label: String,
    pub source_workbook_path: String,
    pub source_sheet_name: String,
    pub name_source: String,
}

#[derive(Clone, Default, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct InstitutionPrefecture {
    pub institution_public_id: String,
    pub prefecture_code: String,
}

pub fn normalize(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|byte| format!("{byte:02x}")).collect()
}

fn base62(mut number: u64) -> String {
    let mut digits = [0u8; 8];
    for digit in digits.iter_mut().rev() {
        *digit = ALPHABET[(number % 62) as usize];
        number /= 62;
    }
    digits.iter().map(|&digit| char::from(digit)).collect()
}

fn big_endian(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0, |number, &byte| number << 8 | u64::from(byte))
}

/// 公開済みの ID を決める規則。namespace と自然キーの sha256 先頭 8 バイトを使う。
pub fn public_id(namespace: &str, natural_key: &str) -> String {
    base62(big_endian(&Sha256::digest(format!("{namespace}:{natural_key}"))[..8]))
}

/// 学科を束ねるために補った階層の名称か。資料に載っている学部名ではない。
pub fn is_wrapper(institution_type: &str, faculty: &str) -> bool {
    matches!(
        (institution_type, faculty),
        ("junior_college", "短期大学" | "専攻科")
            | ("technical_college", "本科")
            | ("technical_college_advanced", "専攻科")
    )
}

fn ensure_unique<'a>(ids: impl Iterator<Item = &'a String>, label: &str) -> Result<()> {
    let mut seen = HashSet::new();
    for id in ids {
        ensure!(seen.insert(id), "duplicate public_id in {label}: {id}");
    }
    Ok(())
}

pub fn read_manifest<T: DeserializeOwned>(path: &Path) -> Result<Vec<T>> {
    let mut reader = csv::Reader::from_path(path)
        .with_context(|| format!("cannot read {}; run `sdb fetch` first", path.display()))?;
    reader.deserialize().map(|row| row.with_context(|| path.display().to_string())).collect()
}

/// 行が 0 件でもヘッダを書く。読む側が列の有無で分岐せずに済む。
pub fn write_csv<T: Serialize + Default>(path: &Path, rows: &[T]) -> Result<()> {
    std::fs::create_dir_all(path.parent().expect("output path has a parent"))?;
    let mut buffer = Vec::new();
    let writer = |out| csv::WriterBuilder::new().terminator(csv::Terminator::CRLF).from_writer(out);
    if rows.is_empty() {
        let mut header = Vec::new();
        writer(&mut header).serialize(T::default())?;
        let end = header.iter().position(|&byte| byte == b'\n').expect("header line") + 1;
        buffer.extend_from_slice(&header[..end]);
    } else {
        let mut csv = writer(&mut buffer);
        rows.iter().try_for_each(|row| csv.serialize(row))?;
        csv.flush()?;
    }
    Ok(std::fs::write(path, buffer)?)
}

/// 1時点の機関・学部・学科と、機関が拠点を置く都道府県。
#[derive(Clone, Default)]
pub struct Table {
    pub institutions: Vec<Institution>,
    pub faculties: Vec<Faculty>,
    pub departments: Vec<Department>,
    pub prefectures: BTreeSet<InstitutionPrefecture>,
}

impl Table {
    pub fn extend(&mut self, other: Self) {
        self.institutions.extend(other.institutions);
        self.faculties.extend(other.faculties);
        self.departments.extend(other.departments);
        self.prefectures.extend(other.prefectures);
    }

    pub fn write(&self, directory: &Path) -> Result<()> {
        ensure_unique(self.institutions.iter().map(|row| &row.public_id), "institutions")?;
        ensure_unique(self.faculties.iter().map(|row| &row.public_id), "faculties")?;
        ensure_unique(self.departments.iter().map(|row| &row.public_id), "departments")?;
        write_csv(&directory.join("institutions.csv"), &self.institutions)?;
        write_csv(&directory.join("faculties.csv"), &self.faculties)?;
        write_csv(&directory.join("departments.csv"), &self.departments)?;
        write_csv(
            &directory.join("institution_prefectures.csv"),
            &self.prefectures.iter().cloned().collect::<Vec<_>>(),
        )?;
        println!(
            "{}: institutions={} faculties={} departments={}",
            directory.display(),
            self.institutions.len(),
            self.faculties.len(),
            self.departments.len()
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_ids_are_stable() {
        assert_eq!(public_id("institution", "university|北海道大学|JP"), "PKXleWFN");
        assert_eq!(public_id("faculty", "PKXleWFN|文学部"), "AONm4aig");
        assert_eq!(public_id("department", "AONm4aig|人文科学科"), "hPdGtI6k");
    }

    #[test]
    fn only_added_levels_are_wrappers() {
        for (kind, name) in
            [("junior_college", "短期大学"), ("technical_college", "本科"), ("technical_college_advanced", "専攻科")]
        {
            assert!(is_wrapper(kind, name));
        }
        assert!(!is_wrapper("university", "専攻科"));
        assert!(!is_wrapper("high_school", "普通科"));
    }
}
