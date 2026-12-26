//! 学部・学科名から ISCED-F 2013 準拠の academic_field / academic_track を推定する。
//!
//! 公式の分類ではなく、日本語キーワードによる近似である。値は Handbook の
//! `academic_field_enum` / `academic_track_enum` と一致させ、分類できなければ空にする。

/// 上から順に評価し、最初に一致した分野を採る。部分文字列の衝突を避けるため順序に意味がある:
/// - 「獣医学」は「医学」を含むので agriculture を health より先に置く
/// - 「文化学」は「化学」を、「心理学」「地理学」は「理学」を含むので
///   arts / business / social を natural_sciences より先に置く
/// - 「健康スポーツ」は services、「化学工」「応用化学」は engineering として先に拾う
/// - ict の単独の「情報」は社会情報などと区別できないため、複合語だけを使う
#[rustfmt::skip]
const RULES: [(&str, &[&str]); 12] = [
    ("services", &[
        "スポーツ", "体育", "武道",
    ]),
    ("agriculture", &[
        "農", "獣医", "畜産", "酪農", "水産", "林学", "森林", "園芸", "生物資源", "生物生産", "アグリ",
        "醸造", "海洋生物", "食品科学", "食料", "生命環境",
    ]),
    ("health_and_welfare", &[
        "医学", "医療", "医科", "歯学", "歯科", "薬学", "薬科", "看護", "保健", "リハビリ", "理学療法",
        "作業療法", "言語聴覚", "臨床検査", "臨床工学", "診療放射線", "放射線技術", "病理", "福祉", "介護",
        "救急救命", "管理栄養", "栄養", "助産", "鍼灸", "柔道整復", "整復", "口腔", "視能", "義肢装具",
        "ヘルス", "ヒューマンケア", "医用工学", "健康",
    ]),
    ("education", &[
        "教育", "教員養成", "教職", "保育", "幼児", "児童", "初等", "こども", "子ども",
    ]),
    ("ict", &[
        "情報科学", "情報工", "情報通信", "情報システム", "情報メディア", "情報理工", "知能情報", "情報学",
        "総合情報", "コンピュータ", "データサイエンス", "データ科学", "人工知能", "ソフトウェア", "ネットワーク",
        "メディア情報", "情報に関する", "サイバー", "ＩＴ", "ICT", "情報技術",
    ]),
    ("engineering", &[
        "工学", "理工", "工業", "建築", "土木", "機械", "電気", "電子", "材料", "建設", "航空", "宇宙",
        "船舶", "造船", "金属", "資源工", "化学工", "応用化学", "工科", "エネルギー", "ロボ", "メカ",
        "デザイン工", "環境工", "都市", "精密", "原子", "システム工", "生産工", "経営工",
    ]),
    ("arts_and_humanities", &[
        "文学", "人文", "哲学", "倫理", "歴史", "史学", "言語", "国文", "国語", "英文", "英語", "外国語",
        "中国語", "日本語", "独文", "仏文", "文化", "芸術", "美術", "音楽", "デザイン", "造形", "映像",
        "演劇", "宗教", "神学", "仏教", "書道", "工芸", "文芸", "表現", "アート", "学芸",
    ]),
    ("business_and_law", &[
        "経営", "商学", "商業", "会計", "ビジネス", "法学", "法律", "法務", "司法", "流通", "マーケティング",
        "金融", "税理", "起業", "マネジメント", "政策", "公共", "行政",
    ]),
    ("social_sciences", &[
        "社会", "経済", "政治", "国際", "コミュニケーション", "心理", "人間", "地理", "ジャーナリズム",
        "メディア", "現代社会", "地域",
    ]),
    ("natural_sciences", &[
        "理学", "数学", "数理", "物理", "化学", "生物", "地球", "地学", "天文", "統計", "物質科学",
        "自然科学", "基礎科学", "生命科学", "ナノ", "環境",
    ]),
    ("services", &[
        "観光", "ホスピタリティ", "家政", "生活科学", "生活", "調理", "製菓", "美容", "ファッション", "服飾",
        "家庭", "危機管理", "防災", "リゾート",
    ]),
    ("generic_programmes", &[
        "教養", "リベラルアーツ", "総合科学", "学際", "共通教育", "総合学術", "総合学科", "普通科",
    ]),
];

pub fn classify_field(name: &str) -> &'static str {
    RULES.iter().find(|(_, keywords)| keywords.iter().any(|keyword| name.contains(keyword))).map_or("", |rule| rule.0)
}

/// 文系/理系の対応。generic_programmes と services は一意に決まらないため空にする。
pub fn track_of(field: &str) -> &'static str {
    match field {
        "natural_sciences" | "ict" | "engineering" | "agriculture" | "health_and_welfare" => "science",
        "arts_and_humanities" | "social_sciences" | "business_and_law" | "education" => "humanities",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_keywords_follow_the_documented_order() {
        for (name, field) in [
            ("獣医学部", "agriculture"),
            ("医学部", "health_and_welfare"),
            ("国際文化学部", "arts_and_humanities"),
            ("心理学部", "social_sciences"),
            ("応用化学科", "engineering"),
            ("化学科", "natural_sciences"),
            ("健康スポーツ学科", "services"),
            ("普通科", "generic_programmes"),
            ("本科", ""),
        ] {
            assert_eq!(classify_field(name), field, "{name}");
        }
        assert_eq!((track_of("ict"), track_of("education"), track_of("services")), ("science", "humanities", ""));
    }
}
