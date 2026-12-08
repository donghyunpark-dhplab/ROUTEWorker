//! 설정 파일 (SockWorker `infra/settings.rs` 꼴). 지금은 화면 언어 하나다.
//!
//! - 위치: OS 설정 폴더 아래 `RouteWorker/settings.ini`. Windows `%APPDATA%\RouteWorker`,
//!   Linux `$XDG_CONFIG_HOME/RouteWorker`(없으면 `~/.config/RouteWorker`).
//! - 꼴: `key=value` 줄, 첫 줄 `schemaVersion=1`. 모르는 키는 건너뛰고, 틀린 값은 그 칸만 기본값으로 둔다.
//! - 시험은 실제 사용자 폴더를 쓰지 않는다: 환경 변수를 읽는 자리를 [`config_dir_from`] 으로 바꿔 끼워
//!   `APPDATA`·`XDG_CONFIG_HOME` 이 임시 폴더를 가리키게 한다.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// OS 설정 폴더 아래의 폴더 이름.
const DIR_NAME: &str = "RouteWorker";
const FILE_NAME: &str = "settings.ini";
const SCHEMA_VERSION: u32 = 1;

/// 화면 언어 설정. `System` 은 OS 언어를 따른다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LangSetting {
    #[default]
    System,
    Ko,
    En,
}

impl LangSetting {
    pub const ALL: [LangSetting; 3] = [LangSetting::System, LangSetting::Ko, LangSetting::En];

    fn name(self) -> &'static str {
        match self {
            LangSetting::System => "system",
            LangSetting::Ko => "ko",
            LangSetting::En => "en",
        }
    }

    fn parse(v: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|x| x.name() == v)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub lang: LangSetting,
}

// ───────────────────────────── 위치 ─────────────────────────────

/// 설정 폴더 (`<OS 설정 폴더>/RouteWorker`). 환경 변수는 `env` 로 읽는다. 기준 폴더가 없으면 `None`.
///
/// - Windows: `APPDATA`.
/// - 그 밖(Linux): 절대 경로인 `XDG_CONFIG_HOME`, 아니면 `HOME/.config`.
///
/// 빈 값은 없는 것으로 본다.
pub fn config_dir_from(env: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let non_empty = |name: &str| env(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = if cfg!(windows) {
        non_empty("APPDATA")
    } else {
        non_empty("XDG_CONFIG_HOME")
            .filter(|p| p.is_absolute())
            .or_else(|| non_empty("HOME").map(|h| h.join(".config")))
    };
    base.map(|b| b.join(DIR_NAME))
}

fn file_path() -> Option<PathBuf> {
    config_dir_from(|name| std::env::var_os(name)).map(|d| d.join(FILE_NAME))
}

// ───────────────────────────── 파일 꼴 ─────────────────────────────

/// `s` 의 `settings.ini` 글.
fn to_text(s: &Settings) -> String {
    format!("schemaVersion={SCHEMA_VERSION}\nlang={}\n", s.lang.name())
}

/// 파일 글에서 읽은 설정. 틀린 칸은 기본값으로 둔다.
fn from_text(text: &str) -> Settings {
    let mut s = Settings::default();
    for (i, raw) in text.lines().enumerate() {
        let raw = if i == 0 {
            raw.trim_start_matches('\u{feff}')
        } else {
            raw
        };
        if raw.trim().is_empty() || raw.starts_with('#') || raw.starts_with(';') {
            continue;
        }
        let Some((key, value)) = raw.split_once('=') else {
            continue;
        };
        if key.trim() == "lang"
            && let Some(v) = LangSetting::parse(value.trim())
        {
            s.lang = v;
        }
    }
    s
}

// ───────────────────────────── 읽기·쓰기 ─────────────────────────────

/// `path` 를 읽는다. 파일이 없거나(처음 실행) 읽을 수 없으면 기본값.
pub fn load_from(path: &Path) -> Settings {
    match fs::read(path) {
        Ok(bytes) => String::from_utf8(bytes)
            .map(|text| from_text(&text))
            .unwrap_or_default(),
        Err(_) => Settings::default(),
    }
}

/// `path` 에 쓴다: 같은 폴더의 임시 파일에 쓰고 이름을 바꾼다. 폴더가 없으면 만든다.
pub fn save_to(path: &Path, s: &Settings) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("ini.tmp");
    let result = (|| {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(to_text(s).as_bytes())?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// 사용자의 설정. 설정 폴더를 정할 수 없으면 기본값.
pub fn load() -> Settings {
    file_path().map_or_else(Settings::default, |p| load_from(&p))
}

/// 사용자의 설정 파일에 쓴다.
pub fn save(s: &Settings) -> io::Result<()> {
    let path = file_path().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            if cfg!(windows) {
                "APPDATA is not set"
            } else {
                "neither XDG_CONFIG_HOME nor HOME is set"
            },
        )
    })?;
    save_to(&path, s)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 이 시험만 쓰는 임시 폴더 (실제 사용자 폴더가 아님).
    fn temp_base(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("routeworker-settings-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    /// 환경 변수 하나가 `value` 인 가짜 환경.
    fn env_with(name: &'static str, value: OsString) -> impl Fn(&str) -> Option<OsString> {
        move |n: &str| (n == name).then(|| value.clone())
    }

    /// OS 의 설정 폴더 변수(`APPDATA` / `XDG_CONFIG_HOME`)가 임시 폴더를 가리키는 환경.
    fn env_at(base: &Path) -> impl Fn(&str) -> Option<OsString> {
        let name = if cfg!(windows) {
            "APPDATA"
        } else {
            "XDG_CONFIG_HOME"
        };
        env_with(name, base.as_os_str().to_owned())
    }

    #[test]
    fn the_folder_is_routeworker_under_the_os_config_folder() {
        let base = temp_base("dir");
        assert_eq!(
            config_dir_from(env_at(&base)),
            Some(base.join("RouteWorker"))
        );
        // 변수가 없거나 비어 있으면 정하지 않는다 (Linux 는 HOME 으로 간다).
        assert_eq!(config_dir_from(|_| None), None);
        assert_eq!(config_dir_from(|_| Some(OsString::new())), None);
        if !cfg!(windows) {
            let home = temp_base("home");
            assert_eq!(
                config_dir_from(env_with("HOME", home.as_os_str().to_owned())),
                Some(home.join(".config").join("RouteWorker"))
            );
            // 상대 경로 XDG_CONFIG_HOME 은 무시한다 (XDG 규칙).
            assert_eq!(
                config_dir_from(env_with("XDG_CONFIG_HOME", OsString::from("rel"))),
                None
            );
        }
    }

    #[test]
    fn the_language_survives_a_save_and_a_load() {
        let base = temp_base("roundtrip");
        let path = config_dir_from(env_at(&base))
            .expect("temp base")
            .join(FILE_NAME);
        // 파일이 없으면 기본값 (시스템 설정 따름).
        assert_eq!(load_from(&path), Settings::default());
        for lang in LangSetting::ALL {
            let s = Settings { lang };
            save_to(&path, &s).expect("save");
            assert_eq!(load_from(&path), s);
        }
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("schemaVersion=1\n"), "{text}");
        assert!(!path.with_extension("ini.tmp").exists());
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn broken_values_keep_the_default() {
        assert_eq!(from_text("schemaVersion=1\nlang=fr\n"), Settings::default());
        assert_eq!(
            from_text("\u{feff}schemaVersion=1\r\n lang = ko \r\nunknown=1\nbroken line\n").lang,
            LangSetting::Ko
        );
        assert_eq!(from_text("").lang, LangSetting::System);
    }
}
