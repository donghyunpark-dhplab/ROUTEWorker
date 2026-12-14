//! 사전 검사 (SockWorker `infra/i18n.rs` 시험을 옮겨 RouteWorker 에 맞춤): 두 언어의 키·자리표시, 빈 값,
//! 버튼 키 `btn_`(U-10)와 버튼 문구(WRD-2), 상태 표시줄 문구(STS-1), 숫자 표기(WRD-3, U-13), 용어(GLOSSARY),
//! 영어 값의 한글, 그리고 코드에 남은 한글 문자열과 코드가 쓰는 키.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use super::*;

fn keys(list: &[(&'static str, &'static str)]) -> BTreeSet<&'static str> {
    list.iter().map(|(k, _)| *k).collect()
}

fn all(lang: Lang) -> impl Iterator<Item = (&'static str, &'static str)> {
    AREAS.iter().flat_map(move |a| {
        match lang {
            Lang::Ko => a.ko,
            Lang::En => a.en,
        }
        .iter()
        .copied()
    })
}

fn value(lang: Lang, key: &str) -> &'static str {
    all(lang)
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("{lang:?} {key}"))
}

fn placeholder_set(s: &str) -> BTreeSet<&str> {
    placeholders(s).into_iter().collect()
}

fn is_hangul(c: char) -> bool {
    matches!(c, '\u{AC00}'..='\u{D7A3}' | '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}')
}

/// 키의 마지막 마디.
fn last_segment(key: &str) -> &str {
    key.rsplit('.').next().unwrap_or(key)
}

// ---- 사전의 모양 ----

#[test]
fn ko_and_en_have_the_same_keys_in_every_area() {
    for a in AREAS {
        assert_eq!(keys(a.ko), keys(a.en), "area {}", a.name);
        assert_eq!(
            a.ko.len(),
            keys(a.ko).len(),
            "area {} (ko) repeats a key",
            a.name
        );
        assert_eq!(
            a.en.len(),
            keys(a.en).len(),
            "area {} (en) repeats a key",
            a.name
        );
    }
}

#[test]
fn placeholders_match_between_ko_and_en() {
    for a in AREAS {
        for (k, ko) in a.ko {
            assert_eq!(
                placeholder_set(ko),
                placeholder_set(value(Lang::En, k)),
                "area {} key {k}",
                a.name
            );
        }
    }
}

#[test]
fn values_are_not_empty() {
    for lang in [Lang::Ko, Lang::En] {
        for (k, v) in all(lang) {
            assert!(!v.trim().is_empty(), "{lang:?} {k}");
        }
    }
}

#[test]
fn keys_do_not_overlap_between_areas() {
    let mut owner: HashMap<&str, &str> = HashMap::new();
    for a in AREAS {
        for k in keys(a.ko).into_iter().chain(keys(a.en)) {
            if let Some(prev) = owner.insert(k, a.name) {
                assert_eq!(prev, a.name, "key {k} is in areas {prev} and {}", a.name);
            }
        }
    }
}

#[test]
fn keys_start_with_the_prefix_of_their_area() {
    for a in AREAS {
        for k in keys(a.ko).into_iter().chain(keys(a.en)) {
            assert!(
                a.prefixes.iter().any(|p| k.starts_with(p)),
                "area {} key {k}",
                a.name
            );
        }
    }
}

#[test]
fn area_prefixes_do_not_overlap() {
    for (i, a) in AREAS.iter().enumerate() {
        for b in &AREAS[i + 1..] {
            for p in a.prefixes {
                for q in b.prefixes {
                    assert!(
                        !p.starts_with(q) && !q.starts_with(p),
                        "{p} ({}) vs {q} ({})",
                        a.name,
                        b.name
                    );
                }
            }
        }
    }
}

/// 영어 단수 `_one` 은 복수 키와 짝이고, 같은 자리표시를 쓴다 (SockWorker `_one` 꼴, PM 답 5).
#[test]
fn singular_keys_pair_with_a_plural_key() {
    for (k, v) in all(Lang::En) {
        if let Some(base) = k.strip_suffix("_one") {
            let plural = value(Lang::En, base);
            assert_eq!(placeholder_set(v), placeholder_set(plural), "{k}");
            assert!(
                v.contains("{count}") || k == "persistent.group_interfaces_one",
                "{k}"
            );
        }
    }
}

// ---- 문구 규칙 ----

/// 영어 화면에 한글이 섞이지 않는다.
#[test]
fn english_values_have_no_hangul() {
    for (k, v) in all(Lang::En) {
        assert!(!v.chars().any(is_hangul), "{k}: {v}");
    }
}

/// U-10: 버튼 문구 키는 마지막 마디가 `btn_` 이다. 토글 버튼(자동 새로 고침, 연결 끊긴 인터페이스 포함,
/// fe80::/64 숨김)도 버튼이다 (PM 답 13). WRD-2: 버튼 문구 키끼리 값이 같지 않다.
#[test]
fn button_keys_start_with_btn_and_differ() {
    for key in [
        "toolbar.btn_auto_refresh",
        "filter.btn_show_disconnected",
        "filter.btn_hide_link_local",
    ] {
        value(Lang::Ko, key);
    }
    for lang in [Lang::Ko, Lang::En] {
        let mut seen: HashMap<&str, &str> = HashMap::new();
        for (k, v) in all(lang).filter(|(k, _)| last_segment(k).starts_with("btn_")) {
            if let Some(prev) = seen.insert(v, k) {
                panic!("{lang:?}: {prev} and {k} are both {v:?}");
            }
        }
    }
}

/// 상태 표시줄에 보이는 문구의 키 (STS-1). 상태 표시줄의 성공·실패 문구, 실패 틀에 들어가는 작업 이름과 이유.
///
/// 툴팁에만 쓰는 키는 처음부터 여기 들지 않는다 (예외 목록이 아니다). 예: `common.target_error`
/// "{target}: {error}" 는 꺼진 삭제 버튼의 툴팁에만 쓰고, 상태 표시줄은 목적지와 이유를 " · " 로 잇는다
/// (`app.rs`, PM 답 2026-12-08). `common.shortcut_tip`, `*_tip`, `toolbar.no_*` 도 툴팁이다.
fn is_status_line_key(key: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "status.", "result.", "error.", "op.", "helper.", "windows.", "nm.err_",
    ];
    const KEYS: &[&str] = &[
        "linux.no_edit_table",
        "linux.no_edit_type",
        "linux.no_edit_multipath",
        "linux.no_edit_nhid",
        "linux.no_edit_tos",
        "linux.no_edit_duplicate",
        "linux.no_delete_table",
        "linux.no_delete_type",
        "linux.no_delete_unspec",
        "linux.not_supported",
        "linux.persistent_entry_not_found",
        "linux.saved_new_profile_but",
        "nm.unknown_device",
        "nm.unmanaged_device",
        "nm.no_active_profile",
        "nm.external_blocked",
        "nm.external_refused",
        "nm.profile_saved_but",
        "nm.route_data_invalid",
        "nm.route_data_build_failed",
        "nm.attrs_not_addable",
        "nm.no_family_section",
        "nm.family_disabled",
        "nm.remove_not_in_profile",
        "nm.duplicate_in_profile",
        "persistent.nm_read_thread_died",
    ];
    PREFIXES.iter().any(|p| key.starts_with(p)) || KEYS.contains(&key)
}

/// STS-1: 상태 표시줄 항목은 " · " 로 잇고, 쌍점과 끝 마침표가 없다. " — " 도 쓰지 않는다 (PM 답 9).
/// 상태 표시줄에 나오는 `error.*` 값도 본다.
#[test]
fn status_line_texts_follow_sts_1() {
    for lang in [Lang::Ko, Lang::En] {
        let mut checked = 0;
        for (k, v) in all(lang).filter(|(k, _)| is_status_line_key(k)) {
            checked += 1;
            assert!(!v.contains(':'), "{lang:?} {k}: colon in {v:?}");
            assert!(
                !v.trim_end().ends_with('.'),
                "{lang:?} {k}: period at the end of {v:?}"
            );
            assert!(!v.contains('\u{2014}'), "{lang:?} {k}: em dash in {v:?}");
            assert!(!v.contains(". \u{b7}"), "{lang:?} {k}: \". ·\" in {v:?}");
        }
        assert!(checked > 100, "{checked}");
    }
    // 툴팁 틀은 상태 표시줄 키가 아니다 (쌍점이 있어도 된다).
    for key in ["common.target_error", "common.shortcut_tip"] {
        assert!(!is_status_line_key(key), "{key}");
    }
    // 실패 틀의 잇는 글자는 " · " 하나다 (PM 답 3).
    assert_eq!(
        value(Lang::Ko, "error.op_failed"),
        "{op} 실패 \u{b7} {reason}"
    );
    assert_eq!(
        value(Lang::En, "error.op_failed"),
        "Could not {op} \u{b7} {reason}"
    );
}

/// GM-33: 문장 안에서도 em dash 를 쓰지 않는다.
#[test]
fn no_em_dash_anywhere() {
    for lang in [Lang::Ko, Lang::En] {
        for (k, v) in all(lang) {
            assert!(!v.contains('\u{2014}'), "{lang:?} {k}: {v}");
        }
    }
}

/// U-13 허용 키 목록: 실제 수량을 적은 문구의 키. 지금은 없다.
const ACTUAL_QUANTITY_KEYS: &[&str] = &[];

/// WRD-3: 불확실 표기 "(?)" 와 한국어 숫자 바로 뒤의 "만·천·억"이 없다 (허용 키 목록은 U-13).
#[test]
fn values_follow_wrd_3() {
    for lang in [Lang::Ko, Lang::En] {
        for (k, v) in all(lang) {
            assert!(!v.contains("(?)"), "{lang:?} {k}: {v}");
        }
    }
    for (k, v) in all(Lang::Ko).filter(|(k, _)| !ACTUAL_QUANTITY_KEYS.contains(k)) {
        let chars: Vec<char> = v.chars().collect();
        for (i, c) in chars.iter().enumerate() {
            if !c.is_ascii_digit() {
                continue;
            }
            let next = chars[i + 1..].iter().find(|c| **c != ' ');
            assert!(!matches!(next, Some('만' | '천' | '억')), "{k}: {v}");
        }
    }
}

/// GLOSSARY: RouteWorker 말 (G-73~G-109, GM-32~GM-43).
#[test]
fn screen_words_follow_the_glossary() {
    // 쓰지 않는 말.
    let ko_banned = [
        "대상 네트워크",
        "대상 주소",
        "보기 전용",
        "읽기 전용 모드",
        "장치",
        "완료",
        "접속",
        "관리자 권한으로 다시 시작",
        "일반 사용자",
    ];
    for (k, v) in all(Lang::Ko) {
        for word in ko_banned {
            assert!(!v.contains(word), "{k}: {word} in {v}");
        }
    }
    for (k, v) in all(Lang::En) {
        let lower = v.to_lowercase();
        assert!(!lower.contains("device"), "{k}: {v}");
        assert!(!lower.contains("time limit"), "{k}: {v}");
    }
    // 정한 말.
    for (key, ko, en) in [
        ("toolbar.btn_new_route", "새 라우트", "New route"),
        ("form.title_new", "새 라우트", "New route"),
        ("form.btn_add", "추가", "Add"),
        ("op.add_route", "라우트 추가", "add the route"),
        ("table.col_destination", "목적지 네트워크", "Destination"),
        ("status.refreshed", "새로 고침됨", "Refreshed"),
        ("status.read_only", "읽기 전용", "Read-only"),
        (
            "status.read_only_appimage",
            "읽기 전용(AppImage)",
            "Read-only (AppImage)",
        ),
        (
            "status.edit_auth",
            "편집 가능(인증 필요)",
            "Editable (authentication required)",
        ),
        ("status.priv_standard", "일반 권한", "Standard user"),
        (
            "banner.btn_restart_admin",
            "관리자로 다시 시작",
            "Restart as administrator",
        ),
        (
            "about.third_party",
            "서드파티 라이선스",
            "Third-party licenses",
        ),
        ("persistent.storage", "저장 위치", "Storage"),
    ] {
        assert_eq!(value(Lang::Ko, key), ko, "{key}");
        assert_eq!(value(Lang::En, key), en, "{key}");
    }
    // 제품 페이지 주소는 화면 언어를 따른다 (PM 답 14).
    assert_eq!(
        value(Lang::Ko, "about.product_url"),
        "https://dhplab.com/ko/routeworker/"
    );
    assert_eq!(
        value(Lang::En, "about.product_url"),
        "https://dhplab.com/routeworker/"
    );
}

/// 두 언어에서 글자가 같은 값은 사전에 넣지 않는다 (PM 답 14). 틀(자리표시와 기호만)과 커널·원문 낱말은 예외.
#[test]
fn values_differ_between_languages_unless_they_are_templates() {
    let same_allowed = [
        "common.shortcut_tip",
        "common.target_error",
        "type.blackhole",
        "type.unreachable",
        "type.prohibit",
    ];
    for (k, ko) in all(Lang::Ko) {
        if ko == value(Lang::En, k) {
            assert!(same_allowed.contains(&k), "{k}: {ko}");
        }
    }
}

// ---- 찾기 ----

#[test]
fn lookup_prefers_the_language_then_english() {
    assert_eq!(lookup(Lang::En, "status.ready"), Some("Ready"));
    assert_eq!(lookup(Lang::Ko, "status.ready"), Some("준비"));
    assert_eq!(lookup(Lang::Ko, "no.such.key"), None);
    assert_eq!(lookup(Lang::En, "no.such.key"), None);
}

#[test]
fn missing_keys_return_the_key_and_stay_the_same_string() {
    let a = missing("test.missing.key");
    let b = missing("test.missing.key");
    assert_eq!(a, "test.missing.key");
    assert!(std::ptr::eq(a, b), "leaked once per key");
    assert_eq!(t("test.another.missing"), "test.another.missing");
}

/// 시험의 언어는 그 스레드에만 걸린다. 다른 시험(언어를 정하지 않은 시험)은 처음 값(한국어)을 본다.
#[test]
fn set_lang_switches_t_tf_and_tn() {
    assert_eq!(current(), Lang::Ko);
    {
        let _lang = test_lang(Lang::En);
        assert_eq!(current(), Lang::En);
        assert_eq!(t("common.btn_close"), "Close");
        assert_eq!(
            tf("about.version", &[("version", "0.4.0")]),
            "Version 0.4.0"
        );
        assert_eq!(tn("result.routes_deleted", 1, &[]), "1 route deleted");
        assert_eq!(tn("result.routes_deleted", 3, &[]), "3 routes deleted");
        let other = std::thread::spawn(current).join().unwrap();
        assert_eq!(other, Lang::Ko, "other threads keep their language");
        set_lang(Lang::Ko);
        assert_eq!(t("common.btn_close"), "닫기");
        assert_eq!(tf("about.version", &[("version", "0.4.0")]), "버전 0.4.0");
        assert_eq!(tn("result.routes_deleted", 1, &[]), "라우트 1개 삭제됨");
    }
    assert_eq!(current(), Lang::Ko);
}

#[test]
fn substitute_rules() {
    assert_eq!(
        substitute("a {x} b {y}", &[("x", "1"), ("y", "2")]),
        "a 1 b 2"
    );
    assert_eq!(
        substitute("{x}{x}", &[("x", "{y}")]),
        "{y}{y}",
        "values are not rescanned"
    );
    assert_eq!(substitute("a {z} b", &[("x", "1")]), "a {z} b");
    assert_eq!(substitute("open { brace", &[]), "open { brace");
    assert_eq!(substitute("", &[("x", "1")]), "");
}

#[test]
fn placeholder_scan() {
    assert_eq!(placeholders("a {x} {y} {x}"), ["x", "y", "x"]);
    assert!(placeholders("none").is_empty());
    assert!(placeholders("{open").is_empty());
}

// ---- OS 언어 ----

#[test]
fn env_language_rules() {
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |n: &str| {
            pairs
                .iter()
                .find(|(k, _)| *k == n)
                .map(|(_, v)| v.to_string())
        }
    };
    assert_eq!(lang_from_env(env(&[("LANG", "ko_KR.UTF-8")])), Lang::Ko);
    assert_eq!(lang_from_env(env(&[("LANG", "en_US.UTF-8")])), Lang::En);
    assert_eq!(lang_from_env(env(&[])), Lang::En);
    // LC_ALL 이 LC_MESSAGES 를, LC_MESSAGES 가 LANG 을 이긴다. 빈 값은 건너뛴다.
    assert_eq!(
        lang_from_env(env(&[("LC_ALL", "en_US"), ("LANG", "ko_KR")])),
        Lang::En
    );
    assert_eq!(
        lang_from_env(env(&[
            ("LC_ALL", ""),
            ("LC_MESSAGES", "ko_KR"),
            ("LANG", "en_US")
        ])),
        Lang::Ko
    );
    assert_eq!(
        lang_from_env(env(&[("LC_ALL", ""), ("LANG", "ko")])),
        Lang::Ko
    );
    assert_eq!(lang_from_env(env(&[("LANG", "C")])), Lang::En);
    assert!(!is_korean_locale("kok_IN"), "Konkani is not Korean");
    assert!(is_korean_locale("KO_kr"));
    assert!(is_korean_locale("ko@euro"));
}

#[test]
fn os_lang_returns_something() {
    let l = os_lang();
    assert!(l == Lang::Ko || l == Lang::En);
}

// ---- 코드 ----

/// 코드의 문자열 리터럴 하나.
struct Literal {
    line: usize,
    text: String,
    /// `#[cfg(test)]` 항목(시험 모듈 등) 안에 있는지.
    in_test: bool,
    /// 리터럴을 감싼 호출의 이름, 안쪽부터 (예: `["t", "", "egui::Button::new"]`, 튜플은 빈 이름).
    /// 감싼 블록(`{`)이나 문장 끝(`;`)에서 멈춘다.
    calls: Vec<String>,
}

/// `code[pos]` 를 감싼 호출의 이름들 (안쪽부터). 블록이나 문장 끝에서 멈춘다.
fn enclosing_calls(code: &[char], pos: usize) -> Vec<String> {
    let name_char = |c: char| c.is_alphanumeric() || matches!(c, '_' | ':' | '.' | '!');
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut k = pos;
    while k > 0 {
        k -= 1;
        match code[k] {
            ')' | ']' | '}' => depth += 1,
            '(' | '[' | '{' if depth > 0 => depth -= 1,
            '(' => {
                let mut s = k;
                while s > 0 && name_char(code[s - 1]) {
                    s -= 1;
                }
                out.push(code[s..k].iter().collect());
            }
            '[' => {}
            '{' | ';' => break,
            _ => {}
        }
    }
    out
}

/// Rust 소스에서 문자열 리터럴을 꺼낸다. 주석은 건너뛰고, `#[cfg(test)]`·`#[cfg(all(test, ...))]` 가 붙은
/// 항목(시험 모듈, 시험 함수)의 리터럴은 `in_test` 로 표시한다. 문자·바이트 리터럴과 라이프타임도 가린다.
fn scan(src: &str) -> Vec<Literal> {
    let chars: Vec<char> = src.chars().collect();
    // 리터럴과 주석을 지운 코드 (리터럴 자리는 '"' 하나), 그 자리마다 리터럴 번호.
    let mut code: Vec<char> = Vec::new();
    let mut found: Vec<(usize, usize, String)> = Vec::new(); // (code 위치, 줄, 글)
    let mut line = 1;
    let mut i = 0;
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && next == Some('*') {
            let mut depth = 0;
            while i < chars.len() {
                if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    if chars[i] == '\n' {
                        line += 1;
                    }
                    i += 1;
                }
            }
            code.push(' ');
            continue;
        }
        let prev_ident = code.last().is_some_and(|p| ident(*p));
        // 접두어: r"..", r#".."#, b"..", br"..", c"..".
        let mut j = i;
        if !prev_ident && matches!(c, 'b' | 'c') && matches!(next, Some('"' | 'r')) {
            j += 1;
        }
        let raw = !prev_ident && chars.get(j) == Some(&'r') && {
            let mut k = j + 1;
            while chars.get(k) == Some(&'#') {
                k += 1;
            }
            chars.get(k) == Some(&'"')
        };
        if raw {
            let mut k = j + 1;
            let mut hashes = 0;
            while chars[k] == '#' {
                hashes += 1;
                k += 1;
            }
            let start_line = line;
            let mut text = String::new();
            k += 1;
            loop {
                if chars[k] == '"' && (0..hashes).all(|h| chars.get(k + 1 + h) == Some(&'#')) {
                    k += 1 + hashes;
                    break;
                }
                if chars[k] == '\n' {
                    line += 1;
                }
                text.push(chars[k]);
                k += 1;
            }
            found.push((code.len(), start_line, text));
            code.push('"');
            i = k;
            continue;
        }
        if chars.get(j) == Some(&'"') && (j == i || !prev_ident) {
            let start_line = line;
            let mut text = String::new();
            let mut k = j + 1;
            while chars[k] != '"' {
                if chars[k] == '\\' {
                    // 줄 끝 `\` 는 다음 줄의 앞 공백까지 건너뛴다. 그 밖의 이스케이프는 글자 하나로 본다.
                    if chars[k + 1] == '\n' {
                        line += 1;
                        k += 2;
                        while chars[k].is_whitespace() {
                            if chars[k] == '\n' {
                                line += 1;
                            }
                            k += 1;
                        }
                        continue;
                    }
                    text.push(chars[k]);
                    text.push(chars[k + 1]);
                    k += 2;
                    continue;
                }
                if chars[k] == '\n' {
                    line += 1;
                }
                text.push(chars[k]);
                k += 1;
            }
            found.push((code.len(), start_line, text));
            code.push('"');
            i = k + 1;
            continue;
        }
        if c == '\'' {
            // 문자 리터럴('x', '\n', '\u{..}')인지 라이프타임('a)인지.
            if next == Some('\\') {
                // 이스케이프 다음 글자는 건너뛴다 ('\'' 의 가운데 따옴표).
                let mut k = i + 3;
                while chars[k] != '\'' {
                    k += 1;
                }
                code.push('#');
                i = k + 1;
                continue;
            }
            if chars.get(i + 2) == Some(&'\'') {
                code.push('#');
                i += 3;
                continue;
            }
        }
        if c == '\n' {
            line += 1;
        }
        code.push(c);
        i += 1;
    }

    // 시험 항목: `#[cfg(test)]`·`#[cfg(all(test, ..))]` 뒤 첫 `{` 부터 짝 `}` 까지 (`;` 가 먼저면 없음).
    let text: String = code.iter().collect();
    let positions: Vec<usize> = text.char_indices().map(|(b, _)| b).collect();
    let byte_of = |ci: usize| positions.get(ci).copied().unwrap_or(text.len());
    let mut test_ranges: Vec<(usize, usize)> = Vec::new();
    let mut from = 0;
    while let Some(off) = text[byte_of(from)..].find("#[cfg(") {
        let start = text[..byte_of(from) + off].chars().count();
        let mut k = start + "#[cfg(".len();
        let mut depth = 1;
        let mut pred = String::new();
        while k < code.len() && depth > 0 {
            match code[k] {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            if depth > 0 && !code[k].is_whitespace() {
                pred.push(code[k]);
            }
            k += 1;
        }
        from = k;
        let is_test = pred == "test" || pred.starts_with("all(test,");
        if !is_test {
            continue;
        }
        let mut open = None;
        while k < code.len() {
            match code[k] {
                ';' => break,
                '{' => {
                    open = Some(k);
                    break;
                }
                _ => k += 1,
            }
        }
        let Some(open) = open else { continue };
        let mut depth = 0;
        let mut end = open;
        for (n, c) in code.iter().enumerate().skip(open) {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = n;
                        break;
                    }
                }
                _ => {}
            }
        }
        test_ranges.push((open, end));
        from = end;
    }

    found
        .into_iter()
        .map(|(pos, line, text)| Literal {
            line,
            in_test: test_ranges.iter().any(|(a, b)| pos > *a && pos < *b),
            text,
            calls: enclosing_calls(&code, pos),
        })
        .collect()
}

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// 화면 코드 파일 (`src/**/*.rs` 와 `build.rs`). 사전 표, 이 시험, 시험 전용 파일(`container_tests.rs`)은 뺀다.
fn code_files() -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|e| e == "rs") {
                out.push(p);
            }
        }
    }
    let root = manifest_dir();
    let mut files = Vec::new();
    walk(&root.join("src"), &mut files);
    files.push(root.join("build.rs"));
    let dictionary = root.join("src").join("i18n");
    files.retain(|p| {
        p.parent() != Some(dictionary.as_path())
            && p.file_name().is_some_and(|n| n != "container_tests.rs")
    });
    files
}

fn relative(p: &Path) -> String {
    p.strip_prefix(manifest_dir())
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}

/// 사전에 넣지 않고 코드에 두는 한글: 언어 고르기의 "한국어"(어느 화면에서나 그 언어의 글자, `crate::text`).
const HANGUL_IN_CODE_ALLOWED: &[(&str, &str)] = &[("src/text.rs", "한국어")];

/// 코드에 한글 문자열 리터럴이 남지 않았다 (시험 항목과 주석은 뺀다). 화면 문구는 모두 사전에 있다.
#[test]
fn no_hangul_string_literals_in_code() {
    let mut left = Vec::new();
    for file in code_files() {
        let src = std::fs::read_to_string(&file).unwrap();
        let name = relative(&file);
        for lit in scan(&src) {
            if lit.in_test || !lit.text.chars().any(is_hangul) {
                continue;
            }
            if HANGUL_IN_CODE_ALLOWED.contains(&(name.as_str(), lit.text.as_str())) {
                continue;
            }
            left.push(format!("{name}:{}: {:?}", lit.line, lit.text));
        }
    }
    assert!(
        left.is_empty(),
        "Hangul literals in code:\n{}",
        left.join("\n")
    );
}

/// 키 모양이지만 키가 아닌 리터럴.
const NOT_KEYS: &[&str] = &["settings.ini"];

/// 사전 키 모양의 리터럴 (`영역.이름`, 영역 접두어가 사전에 있는 것).
fn looks_like_key(s: &str) -> bool {
    if NOT_KEYS.contains(&s) {
        return false;
    }
    let Some((head, tail)) = s.split_once('.') else {
        return false;
    };
    let word = |w: &str| {
        !w.is_empty()
            && w.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    };
    word(head)
        && word(tail)
        && AREAS
            .iter()
            .flat_map(|a| a.prefixes.iter())
            .any(|p| s.starts_with(p))
}

/// [`tn`] 에 변수로 넘기는 키 (리터럴 바로 앞이 `tn(` 가 아닌 것). 이 키들도 `_one` 이 있어야 한다.
const COUNT_KEYS_BY_VARIABLE: &[&str] = &[
    "confirm.comeback_kernel",
    "confirm.comeback_leased",
    "confirm.comeback_other",
    "confirm.comeback_manual",
    "confirm.also_registry",
    "confirm.also_profile",
];

/// 코드(시험 포함)가 쓰는 키가 두 언어 사전에 모두 있다. `tn` 으로 고르는 키는 `_one` 도 있다.
/// Linux 파일도 여기서 함께 본다 (Windows 에서 컴파일하지 않는 코드의 키 오타를 잡는다).
#[test]
fn keys_used_in_code_are_in_the_dictionary() {
    let ko: BTreeSet<&str> = all(Lang::Ko).map(|(k, _)| k).collect();
    let en: BTreeSet<&str> = all(Lang::En).map(|(k, _)| k).collect();
    let mut missing = Vec::new();
    let mut used = 0;
    for file in code_files() {
        let name = relative(&file);
        for lit in scan(&std::fs::read_to_string(&file).unwrap()) {
            if !looks_like_key(&lit.text) {
                continue;
            }
            used += 1;
            let mut wanted = vec![lit.text.clone()];
            let by_tn = lit
                .calls
                .first()
                .is_some_and(|c| c == "tn" || c.ends_with("::tn"));
            if by_tn || COUNT_KEYS_BY_VARIABLE.contains(&lit.text.as_str()) {
                wanted.push(format!("{}_one", lit.text));
            }
            for key in wanted {
                if !ko.contains(key.as_str()) || !en.contains(key.as_str()) {
                    missing.push(format!("{name}:{}: {key}", lit.line));
                }
            }
        }
    }
    assert!(used > 250, "{used}");
    assert!(
        missing.is_empty(),
        "keys not in the dictionary:\n{}",
        missing.join("\n")
    );
}

/// U-10: 버튼(`Button::new(..)`, `.button(..)`)에 바로 넘기는 키는 `btn_` 이다. 체크 상자로 그리는 토글 버튼도
/// `btn_` 이다. 폼의 "영구 라우트" 체크 상자는 버튼이 아니다.
#[test]
fn keys_given_to_buttons_are_button_keys() {
    let not_buttons = ["form.persistent_check_registry", "form.persistent_check_nm"];
    let mut wrong = Vec::new();
    let mut seen = 0;
    for file in code_files() {
        let name = relative(&file);
        for lit in scan(&std::fs::read_to_string(&file).unwrap()) {
            if lit.in_test || !looks_like_key(&lit.text) {
                continue;
            }
            let call = lit.calls.iter().any(|c| {
                c.ends_with("Button::new")
                    || c.ends_with(".button")
                    || c.ends_with("widgets::button")
                    || c.ends_with(".checkbox")
                    || c.ends_with("widgets::checkbox")
            });
            if !call || not_buttons.contains(&lit.text.as_str()) {
                continue;
            }
            seen += 1;
            if !last_segment(&lit.text).starts_with("btn_") {
                wrong.push(format!("{name}:{}: {}", lit.line, lit.text));
            }
        }
    }
    assert!(seen > 5, "{seen}");
    assert!(
        wrong.is_empty(),
        "button keys without btn_:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn the_scanner_finds_literals_outside_comments_and_tests() {
    let src = r##"
        // "주석 1"
        /* "주석 2" /* 안 */ */
        fn a() -> &'static str { let c = '"'; let d = '\''; t("x.y"); r#"raw "q""# }
        #[cfg(not(test))]
        fn b() { "보임" }
        #[cfg(test)]
        mod tests { fn c() { "시험" } }
        #[cfg(all(test, target_os = "linux"))]
        mod container_tests;
        fn e() { "끝\
                  줄" }
    "##;
    let lits = scan(src);
    let texts: Vec<(&str, bool)> = lits.iter().map(|l| (l.text.as_str(), l.in_test)).collect();
    assert_eq!(
        texts,
        [
            ("x.y", false),
            ("raw \"q\"", false),
            ("보임", false),
            ("시험", true),
            ("linux", false),
            ("끝줄", false),
        ]
    );
    assert_eq!(lits[0].calls, ["t"]);
    let buttons = scan(
        r#"fn f() { ui.add(egui::Button::new((rich(x), t("a.btn_b")))).on_hover_text(t("a.c")); }"#,
    );
    assert_eq!(buttons[0].calls, ["t", "", "egui::Button::new", "ui.add"]);
    assert_eq!(buttons[1].calls, ["t", ".on_hover_text"]);
    assert_eq!(lits[2].line, 6);
    assert_eq!(lits[5].line, 11);
}

/// 한국어 조사는 영문 낱말·숫자·닫는 괄호나 따옴표 바로 뒤에 붙여 쓴다 ("NetworkManager가", "NM이"). 영문·숫자·`)`·`]`·
/// `'`·`"` 뒤의 " 가/이/는/은/를/을/의/에/로/와/과/도" 꼴이 없다. 자리표시(`{interface}`)는 받침을 알 수 없어 보지 않는다.
#[test]
fn korean_particles_follow_their_word_without_a_space() {
    const PARTICLES: &[&str] = &[
        "가", "이", "는", "은", "를", "을", "의", "에", "로", "와", "과", "도",
    ];
    for (k, v) in all(Lang::Ko) {
        let chars: Vec<char> = v.chars().collect();
        for (i, c) in chars.iter().enumerate() {
            if *c != ' ' || i == 0 {
                continue;
            }
            let before = chars[i - 1];
            if !(before.is_ascii_alphanumeric() || matches!(before, ')' | ']' | '\'' | '"')) {
                continue;
            }
            let rest: String = chars[i + 1..].iter().take(2).collect();
            let word: String = rest.chars().take_while(|c| is_hangul(*c)).take(1).collect();
            let after = chars.get(i + 2).copied();
            let standalone = after.is_none_or(|c| !is_hangul(c));
            assert!(
                !(PARTICLES.contains(&word.as_str()) && standalone),
                "{k}: a particle after a space in {v}"
            );
        }
    }
}

/// G-68: 저장된 것을 없애는 일은 "삭제 / Delete" 로 쓴다. 한국어에 "지우다" 꼴이 없고(입력·기록을 비우는 "지우기"는
/// 예외, G-28), 영구 라우트를 "영구 항목" 이라 부르지 않는다 (G-75). 영어는 remove 가 아니라 delete 다.
#[test]
fn deleting_is_worded_delete_everywhere() {
    for (k, v) in all(Lang::Ko) {
        let without_clear = v.replace("지우기", "");
        for stem in ["지우", "지워", "지웠", "지울", "지웁", "지운"] {
            assert!(!without_clear.contains(stem), "{k}: {stem} in {v}");
        }
        assert!(!v.contains("영구 항목"), "{k}: {v}");
    }
    for (k, v) in all(Lang::En) {
        let lower = v.to_lowercase();
        assert!(
            !lower.contains("removed") && !lower.contains("removes"),
            "{k}: {v}"
        );
        assert!(!lower.contains("persistent entry"), "{k}: {v}");
    }
}
