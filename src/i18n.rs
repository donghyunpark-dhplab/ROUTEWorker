//! 화면 문구 사전 (SockWorker `infra/i18n.rs` 꼴). 영역별 한·영 표는 `i18n/*.rs` 에 있고 여기서 합친다.
//!
//! - 키 꼴: `영역.snake_name`. 툴팁 `_tip`, 입력 오류 `err_`, 버튼 문구는 마지막 마디가 `btn_`(RULES U-10),
//!   영어 단수는 `_one`(SockWorker `log.paused_new_one` 꼴, [`tn`] 이 고른다).
//! - 자리표시는 `{name}`. 두 언어의 자리표시가 같아야 한다(시험).
//! - 두 언어에서 글자가 같은 문자열은 사전에 넣지 않고 `crate::text` 에 둔다.

mod common;
mod linux;
mod screen;
mod windows;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Ko,
    En,
}

/// 영역 하나의 한·영 표.
pub struct Area {
    // 영역별 키를 보는 시험만 읽는다.
    #[cfg_attr(not(test), allow(dead_code))]
    pub name: &'static str,
    #[cfg_attr(not(test), allow(dead_code))]
    pub prefixes: &'static [&'static str],
    pub ko: &'static [(&'static str, &'static str)],
    pub en: &'static [(&'static str, &'static str)],
}

const AREAS: &[Area] = &[common::AREA, screen::AREA, linux::AREA, windows::AREA];

/// 지금 화면 언어. 앱은 시작할 때 설정·OS 언어로 정한다([`set_lang`]). 처음 값은 0.3.0 까지의 화면 언어인
/// 한국어다(시험도 따로 정하지 않으면 한국어로 돈다).
static LANG: AtomicU8 = AtomicU8::new(LANG_KO);
const LANG_KO: u8 = 0;
const LANG_EN: u8 = 1;

type Map = HashMap<&'static str, &'static str>;

struct Dict {
    ko: Map,
    en: Map,
}

/// 모든 영역을 합친 표. 같은 키가 두 번 있으면 앞의 것 (시험이 막는다).
fn dict() -> &'static Dict {
    static DICT: OnceLock<Dict> = OnceLock::new();
    DICT.get_or_init(|| {
        let mut d = Dict {
            ko: Map::new(),
            en: Map::new(),
        };
        for area in AREAS {
            for (k, v) in area.ko {
                d.ko.entry(k).or_insert(v);
            }
            for (k, v) in area.en {
                d.en.entry(k).or_insert(v);
            }
        }
        d
    })
}

/// `lang` 의 `key`, 없으면 영어.
fn lookup(lang: Lang, key: &str) -> Option<&'static str> {
    let d = dict();
    let primary = match lang {
        Lang::Ko => &d.ko,
        Lang::En => &d.en,
    };
    primary.get(key).or_else(|| d.en.get(key)).copied()
}

/// 없는 키: 키 자체 (키마다 한 번 `'static` 으로 만든다). 시험이 코드에 쓴 키가 사전에 있는지 본다.
fn missing(key: &str) -> &'static str {
    static MISSING: OnceLock<Mutex<HashMap<String, &'static str>>> = OnceLock::new();
    let map = MISSING.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = map.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = map.get(key) {
        return s;
    }
    let leaked: &'static str = Box::leak(key.to_owned().into_boxed_str());
    map.insert(key.to_owned(), leaked);
    leaked
}

/// 지금 언어 → 영어 → 키 자체.
pub fn t(key: &str) -> &'static str {
    lookup(current(), key).unwrap_or_else(|| missing(key))
}

/// `{name}` 자리표시를 채운다. 값이 없는 자리표시는 그대로 둔다.
pub fn tf(key: &str, args: &[(&str, &str)]) -> String {
    substitute(t(key), args)
}

/// 수가 든 문구: `count` 가 1 이면 `{key}_one`(영어 단수), 아니면 `key`. `{count}` 는 여기서 채운다.
pub fn tn(key: &str, count: usize, args: &[(&str, &str)]) -> String {
    let n = count.to_string();
    let mut all: Vec<(&str, &str)> = vec![("count", n.as_str())];
    all.extend_from_slice(args);
    if count == 1 {
        substitute(t(&format!("{key}_one")), &all)
    } else {
        substitute(t(key), &all)
    }
}

/// 화면 언어를 바꾼다. 다음 프레임부터 모든 문구가 바뀐다.
///
/// 시험에서는 그 시험의 스레드에만 건다 ([`test_lang`]). 프로세스 전체를 바꾸면 언어를 정하지 않은 다른
/// 시험(도우미 오류 문구 등 한국어를 보는 시험)이 함께 돌다가 영어를 보게 된다.
pub fn set_lang(lang: Lang) {
    #[cfg(test)]
    TEST_LANG.with(|l| l.set(Some(lang)));
    #[cfg(not(test))]
    LANG.store(
        if lang == Lang::Ko { LANG_KO } else { LANG_EN },
        Ordering::Relaxed,
    );
}

pub fn current() -> Lang {
    #[cfg(test)]
    {
        if let Some(lang) = TEST_LANG.with(std::cell::Cell::get) {
            return lang;
        }
    }
    match LANG.load(Ordering::Relaxed) {
        LANG_EN => Lang::En,
        _ => Lang::Ko,
    }
}

#[cfg(test)]
thread_local! {
    static TEST_LANG: std::cell::Cell<Option<Lang>> = const { std::cell::Cell::new(None) };
}

/// 시험의 언어 (SockWorker `set_lang_test_lock` 자리). 이 스레드에만 `lang` 을 걸고, 돌려준 값이 사라지면
/// 처음 값(한국어)으로 돌아간다. 스레드마다 따로라 잠그지 않아도 다른 시험과 섞이지 않는다.
#[cfg(test)]
pub(crate) fn test_lang(lang: Lang) -> TestLang {
    set_lang(lang);
    TestLang
}

#[cfg(test)]
pub(crate) struct TestLang;

#[cfg(test)]
impl Drop for TestLang {
    fn drop(&mut self) {
        TEST_LANG.with(|l| l.set(None));
    }
}

/// OS 언어가 한국어면 Ko, 아니면 En.
pub fn os_lang() -> Lang {
    match ui_language_is_korean() {
        Some(true) => Lang::Ko,
        Some(false) => Lang::En,
        None => lang_from_env(|name| std::env::var(name).ok()),
    }
}

/// Windows 사용자의 화면 언어가 한국어인지 (`GetUserDefaultUILanguage`). 다른 OS 는 `None`.
#[cfg(windows)]
fn ui_language_is_korean() -> Option<bool> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    // SAFETY: 인자가 없고 앞선 조건도 없다. LANGID 하나만 돌려준다.
    let langid = unsafe { GetUserDefaultUILanguage() };
    // LANGID 의 아래 10비트가 주 언어다. LANG_KOREAN = 0x12.
    Some(langid & 0x03ff == 0x12)
}

#[cfg(not(windows))]
fn ui_language_is_korean() -> Option<bool> {
    None
}

/// Linux: `LC_ALL`, `LC_MESSAGES`, `LANG` 가운데 처음으로 비어 있지 않은 것("ko", "ko_KR.UTF-8" 등).
fn lang_from_env(get: impl Fn(&str) -> Option<String>) -> Lang {
    let value = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|n| get(n).filter(|v| !v.is_empty()));
    match value {
        Some(v) if is_korean_locale(&v) => Lang::Ko,
        _ => Lang::En,
    }
}

fn is_korean_locale(v: &str) -> bool {
    let lower = v.to_ascii_lowercase();
    match lower.strip_prefix("ko") {
        Some(rest) => rest.is_empty() || rest.starts_with(['_', '.', '@', '-']),
        None => false,
    }
}

/// 문구의 `{name}` 자리표시 (차례대로).
#[cfg(test)]
fn placeholders(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            break;
        };
        out.push(&after[..close]);
        rest = &after[close + 1..];
    }
    out
}

/// `template` 을 한 번만 훑는다. 채운 값 안의 `{...}` 는 다시 보지 않는다.
fn substitute(template: &str, args: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after.find('}') {
            Some(close) => {
                let name = &after[..close];
                match args.iter().find(|(k, _)| *k == name) {
                    Some((_, v)) => out.push_str(v),
                    None => {
                        out.push('{');
                        out.push_str(name);
                        out.push('}');
                    }
                }
                rest = &after[close + 1..];
            }
            None => {
                out.push_str(&rest[open..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests;
