//! Sağlayıcılar arası token defteri (ADR-0084): her kaynak `Use` satırına indirgenir, arayüz yalnız süzüp toplar.
//! Yalnız sayaçlar, model, zaman ve çalışma klasörü okunur; konuşma içeriği okunmaz. Ağ yok.
//!
//! Alan anlamı: `input` önbelleksiz girdi, `output` düşünme (reasoning) dahil. Codex girdisi önbelleği
//! içerir (çıkarılır), çıktısı düşünmeyi içerir; OpenCode düşünmeyi ayrı verir (eklenir).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::breakdown::{CACHE_READ_WEIGHT, CACHE_WRITE_WEIGHT, OUTPUT_WEIGHT};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Provider {
    #[default]
    Claude,
    Codex,
    Antigravity,
    OpenCode,
}

pub const PROVIDERS: [Provider; 4] = [
    Provider::Claude,
    Provider::Codex,
    Provider::Antigravity,
    Provider::OpenCode,
];

impl Provider {
    pub fn name(self) -> &'static str {
        match self {
            Provider::Claude => "Claude",
            Provider::Codex => "Codex",
            Provider::Antigravity => "Antigravity",
            Provider::OpenCode => "OpenCode",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Use {
    /// Unix s
    pub at: i64,
    pub provider: Provider,
    pub project: String,
    pub model: String,
    pub session: String,
    pub input: f64,
    pub cache_read: f64,
    pub cache_write: f64,
    pub output: f64,
}

impl Use {
    pub fn total(&self) -> f64 {
        self.input + self.cache_read + self.cache_write + self.output
    }

    /// Ağırlıklı (maliyet benzeri) token; fatura değildir.
    pub fn effective(&self) -> f64 {
        self.input
            + CACHE_READ_WEIGHT * self.cache_read
            + CACHE_WRITE_WEIGHT * self.cache_write
            + OUTPUT_WEIGHT * self.output
    }
}

/// Çalışma klasörü → proje adı: worktree ana projeye katılır, son klasör adı alınır.
pub fn project_of(dir: &str) -> String {
    let d = dir.trim_start_matches("file:///").replace('\\', "/");
    let d = d.split("/.claude/worktrees/").next().unwrap_or(&d);
    d.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("")
        .replace("%20", " ")
}

/// (yol) → (değişme zamanı + boyut, satırlar): değişmeyen dosya yeniden okunmaz.
type Cache = HashMap<PathBuf, ((u128, u64), Vec<Use>)>;
/// `dirty`: diske yazılmamış yeni satır var.
#[derive(Default)]
struct Store {
    files: Cache,
    dirty: bool,
}
static CACHE: Mutex<Option<Store>> = Mutex::new(None);

/// Arayüz her açılışta yeni süreç: yüzlerce MB SQLite'ı yeniden okumak saniyeler sürer, önbellek diske de
/// yazılır. Okunamayan / bozuk dosya boş sayılır. Ayrıştırma mantığı değişirse dosya adındaki sürüm artar.
fn load_cache(file: &Path) {
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    guard.get_or_insert_with(|| Store {
        files: std::fs::read(file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default(),
        dirty: false,
    });
}

fn save_cache(file: &Path) {
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(s) = guard.as_mut().filter(|s| s.dirty) else {
        return;
    };
    s.files.retain(|p, _| p.exists());
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Yazılamazsa bir sonraki açılış yine kaynaktan okur
    s.dirty = serde_json::to_vec(&s.files)
        .ok()
        .is_none_or(|b| lowmon_core::fs::write_atomic(file, &b).is_err());
}

fn stamp(p: &Path) -> Option<(u128, u64, i64)> {
    let m = std::fs::metadata(p).ok()?;
    let t = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some((t.as_millis(), m.len(), t.as_secs() as i64))
}

fn cached(path: &Path, extra: &Path, from: i64, read: impl FnOnce() -> Vec<Use>) -> Vec<Use> {
    let Some((mut ms, mut len, mut secs)) = stamp(path) else {
        return Vec::new();
    };
    // SQLite WAL: yeni satırlar ana dosyaya sonra geçer. Boş WAL'ı salt okunur açılış da yaratır: veri
    // taşımaz, damgayı değiştirmesin
    if let Some((m, l, s)) = stamp(extra).filter(|e| e.1 > 0) {
        ms = ms.max(m);
        len += l;
        secs = secs.max(s);
    }
    if secs < from {
        return Vec::new();
    }
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let store = guard.get_or_insert_default();
    match store.files.get(path) {
        Some((k, rows)) if *k == (ms, len) => rows.clone(),
        _ => {
            let rows = read();
            store
                .files
                .insert(path.to_path_buf(), ((ms, len), rows.clone()));
            store.dirty = true;
            rows
        }
    }
}

/// Codex `rollout-*.jsonl`: `total_token_usage` birikimlidir; satır = bir öncekiyle fark.
pub fn codex_lines(text: &str, session: &str) -> Vec<Use> {
    let (mut project, mut model) = (String::new(), String::new());
    let mut last = [0.0f64; 3];
    let mut out = Vec::new();
    for line in text.lines() {
        // Büyük mesaj satırları JSON'a çevrilmeden elenir
        if !(line.contains("\"token_count\"")
            || line.contains("\"turn_context\"")
            || line.contains("\"session_meta\""))
        {
            continue;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let p = &v["payload"];
        if let Some(c) = p["cwd"].as_str() {
            project = project_of(c);
        }
        if let Some(m) = p["model"].as_str() {
            model = m.to_string();
        }
        if p["type"] != "token_count" {
            continue;
        }
        let t = &p["info"]["total_token_usage"];
        let n = |k: &str| t[k].as_f64().unwrap_or(0.0);
        let now = [
            n("input_tokens"),
            n("cached_input_tokens"),
            n("output_tokens"),
        ];
        if now == last || now == [0.0; 3] {
            continue;
        }
        // Sayaç küçüldüyse (yeni bağlam) sıfırdan say
        if now[0] < last[0] || now[2] < last[2] {
            last = [0.0; 3];
        }
        let d: [f64; 3] = std::array::from_fn(|i| (now[i] - last[i]).max(0.0));
        last = now;
        let Some(at) = v["timestamp"].as_str().and_then(crate::api::parse_iso8601) else {
            continue;
        };
        out.push(Use {
            at,
            provider: Provider::Codex,
            project: project.clone(),
            model: model.clone(),
            session: session.to_string(),
            input: (d[0] - d[1]).max(0.0),
            cache_read: d[1],
            cache_write: 0.0,
            output: d[2],
        });
    }
    out
}

fn walk(dir: &Path, ext: &str, depth: u8, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            if depth > 0 {
                walk(&p, ext, depth - 1, out);
            }
        } else if p.extension().is_some_and(|x| x == ext) {
            out.push(p);
        }
    }
}

fn file_id(p: &Path) -> String {
    p.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// `~/.codex/sessions/<yıl>/<ay>/<gün>/*.jsonl`
pub fn codex(root: &Path, from: i64) -> Vec<Use> {
    let mut files = Vec::new();
    walk(root, "jsonl", 3, &mut files);
    files
        .iter()
        .flat_map(|f| {
            cached(f, f, from, || {
                std::fs::read_to_string(f)
                    .map(|t| codex_lines(&t, &file_id(f)))
                    .unwrap_or_default()
            })
        })
        .filter(|u| u.at >= from)
        .collect()
}

// ---------------- Protobuf (yalnız okuma; Antigravity `gen_metadata`) ----------------

fn varint(b: &[u8], i: &mut usize) -> Option<u64> {
    let mut n = 0u64;
    for shift in (0..64).step_by(7) {
        let c = *b.get(*i)?;
        *i += 1;
        n |= u64::from(c & 0x7f) << shift;
        if c < 0x80 {
            return Some(n);
        }
    }
    None
}

enum Field<'a> {
    Int(u64),
    Bytes(&'a [u8]),
}

/// `b` iletisinde `num` numaralı ilk alan; bozuk veride `None`.
fn field(b: &[u8], num: u64) -> Option<Field<'_>> {
    let mut i = 0;
    while i < b.len() {
        let key = varint(b, &mut i)?;
        let value = match key & 7 {
            0 => Some(Field::Int(varint(b, &mut i)?)),
            2 => {
                let n = usize::try_from(varint(b, &mut i)?).ok()?;
                let end = i.checked_add(n)?;
                let s = b.get(i..end)?;
                i = end;
                Some(Field::Bytes(s))
            }
            1 => {
                i = i.checked_add(8)?;
                None
            }
            5 => {
                i = i.checked_add(4)?;
                None
            }
            _ => return None,
        };
        if key >> 3 == num {
            return value;
        }
    }
    None
}

fn msg(b: &[u8], num: u64) -> Option<&[u8]> {
    match field(b, num)? {
        Field::Bytes(s) => Some(s),
        Field::Int(_) => None,
    }
}

fn int(b: &[u8], num: u64) -> f64 {
    match field(b, num) {
        Some(Field::Int(v)) => v as f64,
        _ => 0.0,
    }
}

fn text(b: &[u8], num: u64) -> String {
    msg(b, num)
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .unwrap_or_default()
}

/// Bir üretimin kullanımı: (model, girdi, önbellek okuma, çıktı). Alan numaraları tersine mühendislikle
/// bulundu (2026-12-25): `1.4.{2 girdi, 3 çıktı, 5 önbellek}`, `1.19` model.
pub fn antigravity_gen(blob: &[u8]) -> Option<(String, f64, f64, f64)> {
    let gen_msg = msg(blob, 1)?;
    let usage = msg(gen_msg, 4)?;
    let (input, output, cached) = (int(usage, 2), int(usage, 3), int(usage, 5));
    // Saçma büyüklük = biçim değişmiş
    if input + output + cached <= 0.0 || input.max(output).max(cached) > 5e7 {
        return None;
    }
    Some((text(gen_msg, 19), input, cached, output))
}

/// Antigravity: konuşma başına bir SQLite; `dirs` = `~/.gemini/antigravity*/conversations`.
pub fn antigravity(dirs: &[PathBuf], from: i64) -> Vec<Use> {
    let mut files = Vec::new();
    for d in dirs {
        walk(d, "db", 0, &mut files);
    }
    files
        .iter()
        .flat_map(|f| cached(f, &f.with_extension("db-wal"), from, || antigravity_db(f)))
        .filter(|u| u.at >= from)
        .collect()
}

fn antigravity_db(path: &Path) -> Vec<Use> {
    let Some(db) = sqlite::Db::open(path) else {
        return Vec::new();
    };
    let blob = |sql: &str| db.query(sql, |r| r.blob(0));
    let project = blob("select data from trajectory_metadata_blob limit 1")
        .first()
        .and_then(|b| msg(b, 1).map(|w| project_of(&text(w, 1))))
        .unwrap_or_default();
    // Üretim satırında zaman yok; adım zamanlarından orantılı alınır (yaklaşık)
    let times: Vec<i64> = blob("select metadata from steps order by idx")
        .iter()
        .filter_map(|m| msg(m, 1).map(|t| int(t, 1) as i64))
        .filter(|&t| t > 0)
        .collect();
    let gens = blob("select data from gen_metadata order by idx");
    let n = gens.len();
    gens.iter()
        .enumerate()
        .filter_map(|(i, g)| {
            let (model, input, cache_read, output) = antigravity_gen(g)?;
            let at = *times.get(i * times.len() / n)?;
            Some(Use {
                at,
                provider: Provider::Antigravity,
                project: project.clone(),
                model,
                session: file_id(path),
                input,
                cache_read,
                cache_write: 0.0,
                output,
            })
        })
        .collect()
}

/// OpenCode `opencode.db`: oturum başına tek satır (tur zamanı yok; son güncelleme anına yazılır).
pub fn opencode(db_path: &Path, from: i64) -> Vec<Use> {
    let Some(db) = sqlite::Db::open(db_path) else {
        return Vec::new();
    };
    let sql = "select id, directory, model, time_updated, tokens_input, tokens_output, tokens_reasoning, \
               tokens_cache_read, tokens_cache_write from session";
    db.query(sql, |r| {
        let model = serde_json::from_str::<serde_json::Value>(&r.text(2))
            .ok()
            .and_then(|v| v["id"].as_str().map(str::to_string))
            .unwrap_or_else(|| r.text(2));
        Some(Use {
            at: r.int(3) / 1000,
            provider: Provider::OpenCode,
            project: project_of(&r.text(1)),
            model,
            session: r.text(0),
            input: r.int(4) as f64,
            output: (r.int(5) + r.int(6)) as f64,
            cache_read: r.int(7) as f64,
            cache_write: r.int(8) as f64,
        })
    })
    .into_iter()
    .filter(|u| u.at >= from && u.total() > 0.0)
    .collect()
}

/// Claude oturum özetlerinin 10 dk kovaları; `name` klasör adını proje adına çevirir.
pub fn claude(
    sessions: &[crate::breakdown::Session],
    from: i64,
    name: fn(&str) -> &str,
) -> Vec<Use> {
    sessions
        .iter()
        .flat_map(|s| {
            s.spend
                .iter()
                .filter(move |b| b.at >= from)
                .map(move |b| Use {
                    at: b.at,
                    provider: Provider::Claude,
                    project: name(&s.project).to_string(),
                    model: b.model.clone(),
                    session: s.session_id.clone(),
                    input: b.input,
                    cache_read: b.cache_read,
                    cache_write: b.cache_write,
                    output: b.output,
                })
        })
        .collect()
}

/// Claude dışındaki kaynaklar, kullanıcı klasöründen.
pub fn others(home: &Path, from: i64, cache: &Path) -> Vec<Use> {
    load_cache(cache);
    let mut out = codex(&crate::codex::home_dir().join("sessions"), from);
    let gemini = home.join(".gemini");
    let dirs: Vec<PathBuf> = ["antigravity-cli", "antigravity", "antigravity-ide"]
        .iter()
        .map(|d| gemini.join(d).join("conversations"))
        .collect();
    out.extend(antigravity(&dirs, from));
    out.extend(opencode(
        &home.join(".local/share/opencode/opencode.db"),
        from,
    ));
    save_cache(cache);
    out
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Windows'un kendi SQLite'ı (`winsqlite3.dll`, Win10+): yeni bağımlılık yok. Yalnız salt okunur.
#[cfg(windows)]
mod sqlite {
    use std::ffi::{CString, c_char, c_int, c_void};
    use std::path::Path;

    #[link(name = "winsqlite3")]
    unsafe extern "system" {
        fn sqlite3_open_v2(
            name: *const c_char,
            db: *mut *mut c_void,
            flags: c_int,
            vfs: *const c_char,
        ) -> c_int;
        fn sqlite3_close(db: *mut c_void) -> c_int;
        fn sqlite3_busy_timeout(db: *mut c_void, ms: c_int) -> c_int;
        fn sqlite3_prepare_v2(
            db: *mut c_void,
            sql: *const c_char,
            len: c_int,
            stmt: *mut *mut c_void,
            tail: *mut *const c_char,
        ) -> c_int;
        fn sqlite3_step(stmt: *mut c_void) -> c_int;
        fn sqlite3_finalize(stmt: *mut c_void) -> c_int;
        fn sqlite3_column_blob(stmt: *mut c_void, i: c_int) -> *const u8;
        fn sqlite3_column_bytes(stmt: *mut c_void, i: c_int) -> c_int;
        fn sqlite3_column_int64(stmt: *mut c_void, i: c_int) -> i64;
    }

    const READONLY: c_int = 1;
    const OK: c_int = 0;
    const ROW: c_int = 100;

    pub struct Db(*mut c_void);
    pub struct Row(*mut c_void);

    impl Db {
        pub fn open(path: &Path) -> Option<Db> {
            if !path.is_file() {
                return None;
            }
            let name = CString::new(path.to_str()?).ok()?;
            let mut db = std::ptr::null_mut();
            // SAFETY: `name` NUL sonlu ve çağrı boyunca yaşar; `db` geçerli çıkış işaretçisi.
            let rc = unsafe { sqlite3_open_v2(name.as_ptr(), &mut db, READONLY, std::ptr::null()) };
            let db = Db(db); // hata durumunda da kapatılmalı (Drop)
            if rc != OK {
                return None;
            }
            // SAFETY: `db.0` açık bağlantı.
            unsafe { sqlite3_busy_timeout(db.0, 200) };
            Some(db)
        }

        pub fn query<T>(&self, sql: &str, mut map: impl FnMut(&Row) -> Option<T>) -> Vec<T> {
            let mut out = Vec::new();
            let Ok(sql) = CString::new(sql) else {
                return out;
            };
            let mut stmt = std::ptr::null_mut();
            // SAFETY: bağlantı açık, `sql` NUL sonlu; `stmt` geçerli çıkış işaretçisi.
            let rc = unsafe {
                sqlite3_prepare_v2(self.0, sql.as_ptr(), -1, &mut stmt, std::ptr::null_mut())
            };
            if rc != OK || stmt.is_null() {
                return out;
            }
            let row = Row(stmt);
            // SAFETY: `stmt` hazırlanmış ve henüz sonlandırılmamış.
            while unsafe { sqlite3_step(stmt) } == ROW {
                out.extend(map(&row));
            }
            // SAFETY: `stmt` bir kez sonlandırılır.
            unsafe { sqlite3_finalize(stmt) };
            out
        }
    }

    impl Drop for Db {
        fn drop(&mut self) {
            // SAFETY: `open_v2`'nin verdiği (ya da null) işaretçi; bir kez kapatılır.
            unsafe { sqlite3_close(self.0) };
        }
    }

    impl Row {
        fn bytes(&self, i: c_int) -> &[u8] {
            // SAFETY: satır `step` ile hazır; işaretçi + uzunluk bir sonraki `step`'e dek geçerli ve
            // dönen dilim `&self`'ten uzun yaşamaz.
            unsafe {
                let p = sqlite3_column_blob(self.0, i);
                let n = sqlite3_column_bytes(self.0, i);
                if p.is_null() || n <= 0 {
                    &[]
                } else {
                    std::slice::from_raw_parts(p, n as usize)
                }
            }
        }

        pub fn blob(&self, i: c_int) -> Option<Vec<u8>> {
            Some(self.bytes(i).to_vec())
        }

        pub fn text(&self, i: c_int) -> String {
            String::from_utf8_lossy(self.bytes(i)).into_owned()
        }

        pub fn int(&self, i: c_int) -> i64 {
            // SAFETY: satır `step` ile hazır.
            unsafe { sqlite3_column_int64(self.0, i) }
        }
    }
}

#[cfg(not(windows))]
mod sqlite {
    pub struct Db;
    pub struct Row;
    impl Db {
        pub fn open(_: &std::path::Path) -> Option<Db> {
            None
        }
        pub fn query<T>(&self, _: &str, _: impl FnMut(&Row) -> Option<T>) -> Vec<T> {
            Vec::new()
        }
    }
    impl Row {
        pub fn blob(&self, _: i32) -> Option<Vec<u8>> {
            None
        }
        pub fn text(&self, _: i32) -> String {
            String::new()
        }
        pub fn int(&self, _: i32) -> i64 {
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_counts_deltas_once() {
        let line = |ts: &str, i: u32, c: u32, o: u32| {
            format!(
                r#"{{"timestamp":"{ts}","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":{i},"cached_input_tokens":{c},"output_tokens":{o}}}}}}}}}"#
            )
        };
        let text = [
            r#"{"type":"session_meta","payload":{"cwd":"E:\\p\\app\\.claude\\worktrees\\x"}}"#
                .to_string(),
            r#"{"type":"turn_context","payload":{"model":"gpt-x"}}"#.to_string(),
            line("2026-12-25T10:00:00Z", 100, 40, 10),
            line("2026-12-25T10:00:01Z", 100, 40, 10),
            line("2026-12-25T10:05:00Z", 250, 140, 30),
        ]
        .join("\n");
        let u = codex_lines(&text, "s");
        assert_eq!(u.len(), 2);
        assert_eq!(
            (u[0].input, u[0].cache_read, u[0].output),
            (60.0, 40.0, 10.0)
        );
        assert_eq!(
            (u[1].input, u[1].cache_read, u[1].output),
            (50.0, 100.0, 20.0)
        );
        assert_eq!(
            (u[1].project.as_str(), u[1].model.as_str()),
            ("app", "gpt-x")
        );
        assert_eq!(u[0].effective(), 60.0 + 4.0 + 50.0);
    }

    #[test]
    fn antigravity_usage_from_protobuf() {
        // 1.{4.{2:300, 3:20, 5:1000}, 19:"g"}
        let usage = [0x10, 0xac, 0x02, 0x18, 20, 0x28, 0xe8, 0x07];
        let mut gen_msg = vec![0x22, usage.len() as u8];
        gen_msg.extend(usage);
        gen_msg.extend([0x9a, 0x01, 1, b'g']);
        let mut blob = vec![0x0a, gen_msg.len() as u8];
        blob.extend(gen_msg);
        assert_eq!(
            antigravity_gen(&blob),
            Some(("g".into(), 300.0, 1000.0, 20.0))
        );
        assert_eq!(antigravity_gen(&blob[..5]), None);
        assert_eq!(antigravity_gen(&[0xff; 4]), None);
    }

    /// Diske yazılan önbellek yeni süreçte dosyayı yeniden okutmaz; dosya değişince okutur.
    #[test]
    fn disk_cache_survives_a_restart() {
        let dir = std::env::temp_dir().join(format!("lowmon-ledger-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (file, store) = (dir.join("a.db"), dir.join("cache.json"));
        std::fs::write(&file, "x").unwrap();
        let row = Use {
            at: 5,
            provider: Provider::Antigravity,
            project: "p".into(),
            output: 7.0,
            ..Use::default()
        };
        let wal = file.with_extension("db-wal");
        load_cache(&store);
        let first = cached(&file, &wal, 0, || vec![row.clone()]);
        assert_eq!(first, std::slice::from_ref(&row));
        save_cache(&store);
        *CACHE.lock().unwrap() = None; // yeni süreç
        std::fs::write(&wal, "").unwrap(); // boş WAL damgayı değiştirmez
        load_cache(&store);
        assert_eq!(cached(&file, &wal, 0, || panic!("yeniden okudu")), [row]);
        std::fs::write(&wal, "yeni").unwrap();
        assert_eq!(cached(&file, &wal, 0, Vec::new), []);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn project_names() {
        assert_eq!(project_of("file:///E:/a/my%20app/"), "my app");
        assert_eq!(project_of(r"E:\a\lowmonitor"), "lowmonitor");
    }
}
