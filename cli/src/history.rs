//! 取得した全年度の行。public_id は各年度の名称から作るため、改称の前後では別の値になる。
//! 機関は学校コードで年度をまたいで対応付けられる。

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Result;
use serde::Serialize;

use crate::model::{Table, write_csv};

#[derive(Default, Serialize)]
struct InstitutionYear {
    fiscal_year: String,
    school_code: String,
    public_id: String,
    institution_type: String,
    name: String,
    display_name: String,
    prefecture_code: String,
    prefecture_codes: String,
}

#[derive(Default, Serialize)]
struct FacultyYear {
    fiscal_year: String,
    public_id: String,
    institution_public_id: String,
    name: String,
    display_name: String,
    academic_field: String,
    name_source: String,
}

#[derive(Default, Serialize)]
struct DepartmentYear {
    fiscal_year: String,
    public_id: String,
    faculty_public_id: String,
    name: String,
    display_name: String,
    academic_field: String,
    academic_track: String,
    name_source: String,
}

#[derive(Default)]
pub struct History {
    institutions: Vec<InstitutionYear>,
    faculties: Vec<FacultyYear>,
    departments: Vec<DepartmentYear>,
}

impl History {
    pub fn add(&mut self, table: Table) {
        let Some(fiscal_year) = table.institutions.first().map(|row| row.source_fiscal_year_ad.clone()) else {
            return;
        };
        let mut prefectures: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for row in table.prefectures {
            prefectures.entry(row.institution_public_id).or_default().push(row.prefecture_code);
        }
        self.institutions.extend(table.institutions.into_iter().map(|row| InstitutionYear {
            fiscal_year: fiscal_year.clone(),
            prefecture_codes: prefectures.get(&row.public_id).map_or_else(String::new, |codes| codes.join(";")),
            school_code: row.school_code,
            public_id: row.public_id,
            institution_type: row.institution_type,
            name: row.name,
            display_name: row.display_name,
            prefecture_code: row.prefecture_code,
        }));
        self.faculties.extend(table.faculties.into_iter().map(|row| FacultyYear {
            fiscal_year: fiscal_year.clone(),
            public_id: row.public_id,
            institution_public_id: row.institution_public_id,
            name: row.name,
            display_name: row.display_name,
            academic_field: row.academic_field,
            name_source: row.name_source,
        }));
        self.departments.extend(table.departments.into_iter().map(|row| DepartmentYear {
            fiscal_year: fiscal_year.clone(),
            public_id: row.public_id,
            faculty_public_id: row.faculty_public_id,
            name: row.name,
            display_name: row.display_name,
            academic_field: row.academic_field,
            academic_track: row.academic_track,
            name_source: row.name_source,
        }));
    }

    pub fn write(mut self, other: Self, directory: &Path) -> Result<()> {
        self.institutions.extend(other.institutions);
        self.faculties.extend(other.faculties);
        self.departments.extend(other.departments);
        write_csv(&directory.join("institutions.csv"), &self.institutions)?;
        write_csv(&directory.join("faculties.csv"), &self.faculties)?;
        write_csv(&directory.join("departments.csv"), &self.departments)
    }
}
