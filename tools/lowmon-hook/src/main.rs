//! `lowmon-hook`: Claude Code hook komutu (ADR-0034). stdin'deki hook JSON'undan yalnız
//! `hook_event_name`, `session_id`, `tool_name`, proje (`cwd` son parçası) ve güvenli özeti (`detail`,
//! ADR-0034 eki) ve plan aracının adımlarını (ADR-0067) çıkarır, tray penceresine `WM_COPYDATA` ile
//! küçük bir JSON olarak iletir ve çıkar.
//! Komut metni, tam yol, ileti ve araç çıktısı bu süreçten dışarı çıkmaz.
//! Her zaman sessiz ve çıkış kodu 0: tray kapalıysa da Claude Code bloklanmaz, hata görmez.
//! Pencere alt sistemi: konsol (conhost) açılmaz; stdin borusu yine okunur.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::io::Read;

/// Alanlar belgenin başındadır; gerisi (araç girdisi / çıktısı, MB'larca olabilir) okunup atılır.
const HEAD: usize = 8 * 1024;
/// Antigravity ortak alanları ve Claude Stop arka plan işleri sonda gelebilir.
const TAIL: usize = 64 * 1024;
const DETAIL_RAW_MAX: usize = 300;
/// Tray'in kabul ettiği `COPYDATASTRUCT.dwData` ("LMH1"); `lowmon-tray` ile aynı olmalı.
const MAGIC: usize = 0x4C4D_4831;
const TRAY_CLASS: &str = "LowMonitorTray";

/// Plan (ADR-0067): en çok bu kadar adım; ham adım metni bundan uzunsa boş yer tutucu gider.
const STEPS_MAX: usize = 20;
const STEP_RAW_MAX: usize = 120;
/// Antigravity `arg_keys` (veri toplama, ADR-0067) en çok bu kadar bayt.
const KEYS_MAX: usize = 200;
/// Ayrıntısı bilinen Antigravity araçları; diğerlerinin yalnız argüman adları toplanır.
const AG_KNOWN: [&[u8]; 7] = [
    b"run_command",
    b"read_file",
    b"edit_file",
    b"write_file",
    b"invoke_subagent",
    b"ask_question",
    b"update_focus",
];

fn skip_ws(doc: &[u8], mut i: usize) -> usize {
    while doc.get(i).is_some_and(|c| c.is_ascii_whitespace()) {
        i += 1;
    }
    i
}

/// `"key"` + `:` sonrası değerin başı; ilk geçtiği yer.
// shortcut: tam JSON ayrıştırma yok (belge 8 KB'ta kesik olabilir). Dizgi içinde tırnak kaçışlı olduğundan
// `"key":` yalnız nesne anahtarı olabilir; üst düzey alanlar iç içe nesnelerden önce gelir. Claude Code
// alan sırasını değiştirirse tam ayrıştırıcıya geç.
fn value_at(doc: &[u8], key: &str) -> Option<usize> {
    let pat = format!("\"{key}\"");
    let at = skip_ws(doc, find(doc, pat.as_bytes())? + pat.len());
    (doc.get(at) == Some(&b':')).then(|| skip_ws(doc, at + 1))
}

/// `doc[i]`'de başlayan değerin bir sonrası: dizgi (kaçışlı), iç içe `{}` / `[]`, ayraca dek skaler.
/// Belge değer bitmeden biterse `None` (kesik belge).
fn value_end(doc: &[u8], mut i: usize) -> Option<usize> {
    let mut depth = 0usize;
    loop {
        let c = *doc.get(i)?;
        match c {
            b'"' => {
                i += 1;
                while *doc.get(i)? != b'"' {
                    i += if doc[i] == b'\\' { 2 } else { 1 };
                }
            }
            b'{' | b'[' => depth += 1,
            b'}' | b']' | b',' if depth == 0 => return Some(i),
            b'}' | b']' => depth -= 1,
            _ => {}
        }
        i += 1;
        if depth == 0 && matches!(c, b'"' | b'}' | b']') {
            return Some(i);
        }
    }
}

/// `doc[open]`'daki dizi / nesnenin elemanları: (nesnede ham anahtar, dizide boş; değer).
/// İlk eksik elemanda durur (kesik belge): tamamlananlar döner.
fn items(doc: &[u8], open: usize) -> Vec<(&[u8], &[u8])> {
    let obj = doc.get(open) == Some(&b'{');
    let mut out = Vec::new();
    let mut i = open + 1;
    loop {
        i = skip_ws(doc, i);
        let mut key: &[u8] = b"";
        if obj {
            let Some(end) = value_end(doc, i).filter(|_| doc.get(i) == Some(&b'"')) else {
                break;
            };
            key = &doc[i + 1..end - 1];
            i = skip_ws(doc, end);
            if doc.get(i) != Some(&b':') {
                break;
            }
            i = skip_ws(doc, i + 1);
        }
        if matches!(doc.get(i), None | Some(b']' | b'}')) {
            break;
        }
        let Some(end) = value_end(doc, i) else { break };
        out.push((key, &doc[i..end]));
        i = skip_ws(doc, end);
        if doc.get(i) != Some(&b',') {
            break;
        }
        i += 1;
    }
    out
}

/// `"key"` + `:` + dizgi değerinin ham (kaçışlı) içeriği; ilk geçtiği yer.
fn field<'a>(doc: &'a [u8], key: &str) -> Option<&'a [u8]> {
    let at = value_at(doc, key).filter(|&i| doc.get(i) == Some(&b'"'))?;
    Some(&doc[at + 1..value_end(doc, at)? - 1])
}

/// Plan aracı (ADR-0067; yalnız `PreToolUse`, `PostToolUse` `advance`'ı ikinci kez uygulamasın):
/// `update_plan` `items` / `start` / `advance`, `TodoWrite` `todos` → `plan` + `step` (`"N"` 1-tabanlı,
/// `"0"` sürmekte olan yok, `"+"` sıradaki). Adım metni ham (kaçışlı) gider, `STEP_RAW_MAX`'tan uzunu
/// boş yer tutucu (kaçış yarıda kesilmesin). `intro`, `scope`, `activeForm` okunmaz.
fn plan(doc: &[u8], out: &mut Vec<u8>) {
    let Some(input) = value_at(doc, "tool_input").map(|i| &doc[i..]) else {
        return;
    };
    let list = value_at(input, "items")
        .or_else(|| value_at(input, "todos"))
        .filter(|&i| input.get(i) == Some(&b'['));
    let start = value_at(input, "start")
        .map(|i| {
            let n = input[i..].iter().take_while(|c| c.is_ascii_digit()).count();
            &input[i..i + n]
        })
        .filter(|n| (1..=3).contains(&n.len()));
    if let Some(at) = list {
        out.extend_from_slice(b"\",\"plan\":[");
        let mut cur = 0;
        for (n, (_, item)) in items(input, at).into_iter().take(STEPS_MAX).enumerate() {
            if n > 0 {
                out.push(b',');
            }
            out.push(b'"');
            let text = field(item, "content").filter(|t| t.len() <= STEP_RAW_MAX);
            out.extend_from_slice(text.unwrap_or_default());
            out.push(b'"');
            if cur == 0 && field(item, "status") == Some(b"in_progress") {
                cur = n + 1;
            }
        }
        out.extend_from_slice(format!("],\"step\":\"{cur}").as_bytes());
    } else if let Some(n) = start {
        out.extend_from_slice(b"\",\"step\":\"");
        out.extend_from_slice(n);
    } else if flag(input, "advance") {
        out.extend_from_slice(b"\",\"step\":\"+");
    }
}

/// Nesnenin üst düzey anahtar adları (değerler okunmaz):
/// yalnız `[A-Za-z0-9_]`, virgülle, en çok `KEYS_MAX` bayt.
fn obj_keys(doc: &[u8], at: usize) -> Vec<u8> {
    let mut keys = Vec::new();
    for (k, _) in items(doc, at) {
        if k.is_empty() || !k.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_') {
            continue;
        }
        if keys.len() + usize::from(!keys.is_empty()) + k.len() > KEYS_MAX {
            break;
        }
        if !keys.is_empty() {
            keys.push(b',');
        }
        keys.extend_from_slice(k);
    }
    keys
}

/// Tanınmayan Antigravity aracının `args` anahtar adları (veri toplama, ADR-0067; değerler okunmaz).
/// `args` nesnesi yoksa/boşsa `toolCall` kök anahtarlarını `tc:` önekiyle döner (ADR-0067 Faz 2 probu).
fn arg_keys(tc: &[u8]) -> Vec<u8> {
    if let Some(at) = value_at(tc, "args").filter(|&i| tc.get(i) == Some(&b'{')) {
        let keys = obj_keys(tc, at);
        if !keys.is_empty() {
            return keys;
        }
    }
    let Some(at) = find(tc, b"{").filter(|&i| i < 32) else {
        return Vec::new();
    };
    let raw = obj_keys(tc, at);
    if raw.is_empty() {
        return raw;
    }
    let mut out = Vec::with_capacity(3 + raw.len().min(KEYS_MAX - 3));
    out.extend_from_slice(b"tc:");
    out.extend_from_slice(&raw[..raw.len().min(KEYS_MAX - 3)]);
    out
}

/// Claude alt ajan olaylarının üst düzey anahtar adları (veri toplama, ADR-0068 Faz 0; değerler okunmaz).
fn root_keys(doc: &[u8]) -> Vec<u8> {
    doc.iter()
        .position(|c| !c.is_ascii_whitespace())
        .filter(|&i| doc.get(i) == Some(&b'{'))
        .map(|i| obj_keys(doc, i))
        .unwrap_or_default()
}

/// Ham (kaçışlı) yolun son parçası: `E:\\p\\lowmonitor` → `lowmonitor`.
fn last_part(raw: &[u8]) -> &[u8] {
    raw.split(|&c| c == b'\\' || c == b'/')
        .rfind(|p| !p.is_empty())
        .unwrap_or_default()
}

/// Proje adı: `…\\p\\.claude\\worktrees\\<rastgele ad>` → `p`, yoksa yolun son parçası (ADR-0071).
fn project(raw: &[u8]) -> &[u8] {
    let sep = |c: &u8| *c == b'\\' || *c == b'/';
    let at = raw
        .windows(b".claude".len())
        .position(|w| w == b".claude")
        .filter(|&i| {
            let rest = raw[i + b".claude".len()..].split(sep);
            rest.into_iter().find(|p| !p.is_empty()) == Some(b"worktrees".as_slice())
        });
    last_part(&raw[..at.unwrap_or(raw.len())])
}

/// Güvenli özet (ADR-0034 eki): Bash/Agent açıklaması, dosya araçlarında dosya adı, arama deseni.
/// Komut metni ve tam yol hiç okunmaz. Uzun değer gönderilmez (tray kısaltır; kaçış yarıda kesilmesin).
fn detail<'a>(doc: &'a [u8], tool: &[u8]) -> Option<&'a [u8]> {
    let v = match tool {
        b"Bash" | b"Agent" | b"Task" => field(doc, "description")?,
        b"Read" | b"Edit" | b"Write" | b"MultiEdit" | b"NotebookEdit" => {
            last_part(field(doc, "file_path").or_else(|| field(doc, "notebook_path"))?)
        }
        b"Grep" | b"Glob" => field(doc, "pattern")?,
        _ => return None,
    };
    (!v.is_empty() && v.len() <= DETAIL_RAW_MAX).then_some(v)
}

/// Yalnız tamamı görülen diziyi özetle. Kuyruk ilk 8 KiB'yi içermez.
fn background(head: &[u8], tail: &[u8], out: &mut Vec<u8>) {
    let joined;
    let doc = if !tail.is_empty() && tail.len() < TAIL {
        joined = [head, tail].concat();
        &joined[..]
    } else {
        head
    };
    let root = items(doc, skip_ws(doc, 0));
    let array = root
        .iter()
        .find(|(key, _)| *key == b"background_tasks")
        .map(|&(_, v)| v);
    // shortcut: arada boşluk varsa yalnız kuyrukta kalan tam alan okunur.
    let array = array.or_else(|| {
        if tail.len() < TAIL {
            return None;
        }
        let key = find(tail, br#""background_tasks""#)?;
        if tail[..key]
            .iter()
            .rfind(|c| !c.is_ascii_whitespace())
            .is_some_and(|&c| c != b',')
        {
            return None;
        }
        let at = value_at(&tail[key..], "background_tasks")? + key;
        Some(&tail[at..value_end(tail, at)?])
    });
    let Some(array) = array.filter(|v| v.starts_with(b"[") && v.ends_with(b"]")) else {
        return;
    };
    let running = items(array, 0).into_iter().filter_map(|(_, task)| {
        if task.first() != Some(&b'{') {
            return None;
        }
        let fields = items(task, 0);
        let get = |key: &[u8]| fields.iter().find(|(k, _)| *k == key).map(|&(_, v)| v);
        if get(b"status").is_some_and(|v| v != br#""running""#) {
            return None;
        }
        // `detail` ile aynı sınır; dizgi içeriği kaçışlarıyla aynen geçer
        let text = |key: &[u8]| get(key)?.strip_prefix(b"\"")?.strip_suffix(b"\"");
        let command = text(b"command").unwrap_or_default();
        // açıklama komutun kendisi ya da kesilmiş başıysa gönderilmez (komut metni hook'tan çıkmaz)
        Some(text(b"description").filter(|d| {
            let head = d.strip_suffix("…".as_bytes()).unwrap_or(d);
            !d.is_empty() && d.len() <= DETAIL_RAW_MAX && !command.starts_with(head)
        }))
    });
    let (mut count, mut first) = (0usize, None);
    for label in running {
        count += 1;
        first = first.or(label);
    }
    out.pop();
    out.extend_from_slice(format!(",\"bg\":{count}").as_bytes());
    if let Some(label) = first {
        out.extend_from_slice(b",\"bg_label\":\"");
        out.extend_from_slice(label);
        out.push(b'"');
    }
    out.push(b'}');
}

/// `"key": true` var mı (boolean alan; `field` yalnız dizgi okur).
fn flag(doc: &[u8], key: &str) -> bool {
    let pat = format!("\"{key}\"");
    let Some(at) = find(doc, pat.as_bytes()) else {
        return false;
    };
    let rest: Vec<u8> = doc[at + pat.len()..]
        .iter()
        .copied()
        .filter(|c| !c.is_ascii_whitespace())
        .take(5)
        .collect();
    rest == b":true"
}

/// `StopFailure` hata türü (`rate_limit`, `server_error` …): yalnız `[a-z_]`, ≤ 32 karakter (ADR-0051).
/// Serbest metin (`error_details`, araç hatasının çıktısı) hiç okunmaz.
fn error_kind(doc: &[u8]) -> Option<&[u8]> {
    field(doc, "error").filter(|e| {
        (1..=32).contains(&e.len()) && e.iter().all(|&c| c.is_ascii_lowercase() || c == b'_')
    })
}

/// Claude masaüstünün oturum kimliği (`CLAUDE_CODE_HOST_SESSION_ID`, `local_…`): balona tık
/// `claude://code/continue?session=…` ile o oturumu açar (ADR-0051 eki). Biçime uymayan değer gönderilmez.
fn valid_host(v: &str) -> bool {
    v.strip_prefix("local_").is_some_and(|r| {
        (1..=64).contains(&r.len()) && r.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
    })
}

fn host_session() -> Option<String> {
    std::env::var("CLAUDE_CODE_HOST_SESSION_ID")
        .ok()
        .filter(|v| valid_host(v))
}

/// Oturumun Claude org'u (`CLAUDE_CODE_ORGANIZATION_UUID`): tray aktif hesabı buna göre seçer
/// (ADR-0052). Yalnız UUID biçimi: tray'de dosya adına ve URL yoluna girer.
fn valid_org(v: &str) -> bool {
    v.len() == 36
        && v.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

/// Terminalde değişken yok: ek girişin (`CLAUDE_CONFIG_DIR=…\.claude-<ad>`) org'u tray'in `accounts.txt`'inden.
fn org() -> Option<String> {
    let env = |k: &str| std::env::var(k).ok();
    env("CLAUDE_CODE_ORGANIZATION_UUID")
        .or_else(|| {
            let dir = env("CLAUDE_CONFIG_DIR")?;
            let list =
                std::path::Path::new(&env("LOCALAPPDATA")?).join(r"LowMonitor\ai\accounts.txt");
            org_of(&std::fs::read_to_string(list).ok()?, &dir)
        })
        .filter(|v| valid_org(v))
}

/// `org\tad` satırlarından `dir` klasörünün girişi (`lowmon-ai` `account_label` ile aynı ad).
fn org_of(accounts: &str, dir: &str) -> Option<String> {
    let name = std::path::Path::new(dir).file_name()?.to_str()?;
    let label = name.strip_prefix(".claude-")?;
    let mut rows = accounts.lines().filter_map(|l| l.split_once('\t'));
    rows.find(|(_, l)| *l == label).map(|(o, _)| o.into())
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Pencere aranan olaylar: bekleme (izin istemi / soru) ve tur başı / sonu (ADR-0051). Araç olaylarında
/// aranmaz: süreç ağacı taraması araç başına tekrarlanmasın; tray oturumun son penceresini saklar.
fn wants_window(event: &[u8], tool: Option<&[u8]>) -> bool {
    matches!(
        event,
        b"Notification" | b"UserPromptSubmit" | b"Stop" | b"StopFailure"
    ) || (event == b"PreToolUse" && tool == Some(b"AskUserQuestion"))
}

fn ag_detail<'a>(tc: &'a [u8], tool: &[u8]) -> Option<&'a [u8]> {
    const MAX_RAW: usize = 300;
    let v = match tool {
        b"run_command" => field(tc, "toolSummary")?,
        b"read_file" | b"edit_file" | b"write_file" => last_part(field(tc, "Path")?),
        b"invoke_subagent" => field(tc, "Role")?,
        b"update_focus" => field(tc, "focus")?,
        _ => return None,
    };
    (!v.is_empty() && v.len() <= MAX_RAW).then_some(v)
}

/// `invocationNum` varsa tur başı mı (`0`) döner; yoksa `None`.
fn is_first_invocation_in(doc: &[u8]) -> Option<bool> {
    let at = find(doc, b"\"invocationNum\"")?;
    let mut i = at + b"\"invocationNum\"".len();
    while doc.get(i).is_some_and(|c| c.is_ascii_whitespace()) {
        i += 1;
    }
    if doc.get(i) != Some(&b':') {
        return None;
    }
    i += 1;
    while doc.get(i).is_some_and(|c| c.is_ascii_whitespace()) {
        i += 1;
    }
    Some(doc.get(i) == Some(&b'0') && !doc.get(i + 1).is_some_and(|c| c.is_ascii_digit()))
}

/// `invocationNum` yok ya da `0` ise tur başıdır (pencere aranır); büyük yükte önce `tail` okunur.
fn is_first_invocation_any(head: &[u8], tail: &[u8]) -> bool {
    let from_tail = (!tail.is_empty())
        .then(|| is_first_invocation_in(tail))
        .flatten();
    from_tail
        .or_else(|| is_first_invocation_in(head))
        .unwrap_or(true)
}

fn field_tail_first<'a>(head: &'a [u8], tail: &'a [u8], key: &str) -> Option<&'a [u8]> {
    if !tail.is_empty() {
        field(tail, key).or_else(|| field(head, key))
    } else {
        field(head, key)
    }
}

fn read_stdin(reader: &mut impl Read) -> (Vec<u8>, Vec<u8>) {
    let mut head = vec![0u8; HEAD];
    let mut n = 0;
    while n < HEAD {
        match reader.read(&mut head[n..]) {
            Ok(0) | Err(_) => break,
            Ok(k) => n += k,
        }
    }
    head.truncate(n);
    if n < HEAD {
        return (head, Vec::new());
    }
    // Kalanı boşalt: yazan taraf (Claude Code / Antigravity) kapalı boruya yazıp hata almasın;
    // aynı anda son `TAIL` baytı dairesel tamponda tut.
    let mut ring = vec![0u8; TAIL];
    let mut pos = 0usize;
    let mut total = 0usize;
    let mut sink = [0u8; 16 * 1024];
    while let Ok(k) = reader.read(&mut sink) {
        if k == 0 {
            break;
        }
        let chunk = &sink[..k];
        if chunk.len() >= TAIL {
            ring.copy_from_slice(&chunk[chunk.len() - TAIL..]);
            pos = 0;
        } else {
            let first = (TAIL - pos).min(chunk.len());
            ring[pos..pos + first].copy_from_slice(&chunk[..first]);
            let rest = chunk.len() - first;
            if rest > 0 {
                ring[..rest].copy_from_slice(&chunk[first..]);
            }
            pos = (pos + chunk.len()) % TAIL;
        }
        total = total.saturating_add(chunk.len());
    }
    if total == 0 {
        return (head, Vec::new());
    }
    let tail = if total < TAIL {
        ring[..total].to_vec()
    } else {
        let mut out = Vec::with_capacity(TAIL);
        out.extend_from_slice(&ring[pos..]);
        out.extend_from_slice(&ring[..pos]);
        out
    };
    (head, tail)
}

/// `child`: `agy`'yi Claude Code başlattı (alt ajan / konsey); normal bitişi "Bitti" balonu bırakmaz (ADR-0078).
fn ag_message(
    head: &[u8],
    tail: &[u8],
    window: impl FnOnce() -> Option<usize>,
    child: bool,
) -> Option<Vec<u8>> {
    let ag_ev = field_tail_first(head, tail, "hookEventName")?;
    let session = field_tail_first(head, tail, "conversationId").filter(|s| !s.is_empty())?;
    let err = field_tail_first(head, tail, "error").filter(|e| !e.is_empty());
    let event: &[u8] = match ag_ev {
        b"PreInvocation" => b"UserPromptSubmit",
        b"PreToolUse" => b"PreToolUse",
        b"PostToolUse" => {
            if err.is_some() {
                b"PostToolUseFailure"
            } else {
                b"PostToolUse"
            }
        }
        b"Stop" => {
            if err.is_some() || field_tail_first(head, tail, "terminationReason") == Some(b"ERROR")
            {
                b"StopFailure"
            } else if child {
                b"SessionEnd"
            } else {
                b"Stop"
            }
        }
        _ => return None,
    };
    let tc = find(head, b"\"toolCall\"").map(|i| &head[i..]);
    let tool = tc.and_then(|s| field(s, "name"));
    let mut out = Vec::with_capacity(256);
    out.extend_from_slice(b"{\"source\":\"antigravity\",\"hook_event_name\":\"");
    out.extend_from_slice(event);
    out.extend_from_slice(b"\",\"session_id\":\"");
    out.extend_from_slice(session);
    if let Some(p) = field_tail_first(head, tail, "cwd")
        .map(last_part)
        .filter(|p| !p.is_empty())
    {
        out.extend_from_slice(b"\",\"project\":\"");
        out.extend_from_slice(p);
    }
    if let Some(t) = tool {
        out.extend_from_slice(b"\",\"tool_name\":\"");
        out.extend_from_slice(t);
        if let Some(tc) = tc
            && let Some(d) = ag_detail(tc, t)
        {
            out.extend_from_slice(b"\",\"detail\":\"");
            out.extend_from_slice(d);
        }
        let keys = tc
            .filter(|_| !AG_KNOWN.contains(&t))
            .map(arg_keys)
            .unwrap_or_default();
        if !keys.is_empty() {
            out.extend_from_slice(b"\",\"arg_keys\":\"");
            out.extend_from_slice(&keys);
        }
    }
    let wants_win = matches!(event, b"Stop" | b"StopFailure")
        || (event == b"PreToolUse" && tool == Some(b"ask_question"))
        || (event == b"UserPromptSubmit" && is_first_invocation_any(head, tail));
    if wants_win && let Some(w) = window() {
        out.extend_from_slice(format!("\",\"hwnd\":\"{w}").as_bytes());
    }
    out.extend_from_slice(b"\"}");
    Some(out)
}

/// Tray'e gidecek küçük JSON + Antigravity stdout yanıtı (`PreToolUse` zorunlu `decision` taşır).
fn parse_message(
    head: &[u8],
    tail: &[u8],
    window: impl FnOnce() -> Option<usize>,
    host: Option<&str>,
    org: Option<&str>,
    child: bool,
) -> (Option<Vec<u8>>, Option<&'static [u8]>) {
    if let Some(event) = field(head, "hook_event_name") {
        let mut msg = message_as(event, head, window, host, org);
        if event == b"Stop"
            && let Some(out) = &mut msg
        {
            background(head, tail, out);
        }
        return (msg, None);
    }
    if let Some(ag_ev) = field_tail_first(head, tail, "hookEventName") {
        let reply: &'static [u8] = if ag_ev == b"PreToolUse" {
            let tool = find(head, b"\"toolCall\"")
                .map(|i| &head[i..])
                .and_then(|s| field(s, "name"));
            if tool == Some(b"ask_question") {
                b"{\"decision\":\"allow\"}\n"
            } else {
                // Eski `matcher: "*"` `hooks.json` için savunma: sessizce reddetme veya bypass etme
                b"{\"decision\":\"ask\"}\n"
            }
        } else {
            b"{}\n"
        };
        return (ag_message(head, tail, window, child), Some(reply));
    }
    (None, None)
}

/// `tool_use_id` biçim denetimi (ADR-0068 Faz 1): yalnız `[A-Za-z0-9_-]`, 1..=64 bayt.
fn valid_tool_id(id: &[u8]) -> bool {
    (1..=64).contains(&id.len())
        && id
            .iter()
            .all(|&c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}

/// Codex hook'u (`lowmon-hook.exe codex`, ADR-0079) ve OpenCode eklentisi (`opencode`, ADR-0081): Claude ile aynı alanlar; izin istemi "bekliyor" olur,
/// Claude'un başlattığı `codex exec` "bitti" balonu bırakmaz (ADR-0078 ile aynı kural).
fn codex_message(
    source: &str,
    doc: &[u8],
    window: impl FnOnce() -> Option<usize>,
    child: bool,
) -> Option<Vec<u8>> {
    let event: &[u8] = match field(doc, "hook_event_name")? {
        b"PermissionRequest" => b"Notification",
        // OpenCode alt ajanında da "bitti": tray onu kısa süre sonra kendisi kaldırır (ADR-0081)
        b"Stop" if child && source == "codex" => b"SessionEnd",
        e => e,
    };
    let mut out = format!("{{\"source\":\"{source}\",").into_bytes();
    out.extend_from_slice(&message_as(event, doc, window, None, None)?[1..]);
    Some(out)
}

/// Tray'e gidecek küçük JSON; olay türü ya da oturum yoksa `None` (hiçbir şey gönderilmez).
/// `window`: `wants_window` olaylarında oturumun penceresi (balona tık onu öne getirir, issue #101).
/// `host`: Claude masaüstü oturum kimliği (`host_session`), `org`: oturumun org'u; aynı olaylarda.
#[cfg(test)]
fn message(
    doc: &[u8],
    window: impl FnOnce() -> Option<usize>,
    host: Option<&str>,
    org: Option<&str>,
) -> Option<Vec<u8>> {
    parse_message(doc, &[], window, host, org, false).0
}

fn message_as(
    event: &[u8],
    doc: &[u8],
    window: impl FnOnce() -> Option<usize>,
    host: Option<&str>,
    org: Option<&str>,
) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(256);
    out.extend_from_slice(b"{\"hook_event_name\":\"");
    out.extend_from_slice(event);
    out.extend_from_slice(b"\",\"session_id\":\"");
    out.extend_from_slice(field(doc, "session_id")?);
    if let Some(p) = field(doc, "cwd").map(project).filter(|p| !p.is_empty()) {
        out.extend_from_slice(b"\",\"project\":\"");
        out.extend_from_slice(p);
    }
    let tool = field(doc, "tool_name");
    if let Some(tool) = tool {
        out.extend_from_slice(b"\",\"tool_name\":\"");
        out.extend_from_slice(tool);
        if let Some(d) = detail(doc, tool) {
            out.extend_from_slice(b"\",\"detail\":\"");
            out.extend_from_slice(d);
        }
        if event == b"PreToolUse" && matches!(tool, b"mcp__ccd_turn__update_plan" | b"TodoWrite") {
            plan(doc, &mut out);
        }
        if matches!(
            event,
            b"PreToolUse" | b"PostToolUse" | b"PostToolUseFailure"
        ) && matches!(tool, b"Agent" | b"Task")
            && let Some(id) = field(doc, "tool_use_id").filter(|id| valid_tool_id(id))
        {
            out.extend_from_slice(b"\",\"tool_use_id\":\"");
            out.extend_from_slice(id);
        }
        // Yalnız kök alan (`tool_input`'tan önce gelir): aracın kendi girdisindeki aynı ad sayılmaz
        let root = &doc[..value_at(doc, "tool_input").unwrap_or(doc.len())];
        if let Some(id) = field(root, "agent_id").filter(|id| valid_tool_id(id)) {
            out.extend_from_slice(b"\",\"agent\":\"");
            out.extend_from_slice(id);
        }
    }
    let probe_keys = event == b"SubagentStop"
        || (matches!(event, b"PreToolUse" | b"PostToolUse")
            && matches!(tool, Some(b"Agent" | b"Task")))
        || (event == b"PreToolUse"
            && (value_at(doc, "agent_id").is_some() || value_at(doc, "agent_type").is_some()));
    if probe_keys {
        let keys = root_keys(doc);
        if !keys.is_empty() {
            out.extend_from_slice(b"\",\"arg_keys\":\"");
            out.extend_from_slice(&keys);
        }
    }
    if event == b"StopFailure"
        && let Some(e) = error_kind(doc)
    {
        out.extend_from_slice(b"\",\"detail\":\"");
        out.extend_from_slice(e);
    }
    if event == b"PostToolUseFailure" && flag(doc, "is_interrupt") {
        out.extend_from_slice(b"\",\"interrupt\":\"1");
    }
    if wants_window(event, tool) {
        if let Some(w) = window() {
            out.extend_from_slice(format!("\",\"hwnd\":\"{w}").as_bytes());
        }
        if let Some(h) = host.filter(|h| valid_host(h)) {
            out.extend_from_slice(b"\",\"host\":\"");
            out.extend_from_slice(h.as_bytes());
        }
        if let Some(o) = org.filter(|o| valid_org(o)) {
            out.extend_from_slice(b"\",\"org\":\"");
            out.extend_from_slice(o.as_bytes());
        }
    }
    out.extend_from_slice(b"\"}");
    Some(out)
}

/// Bu sürecin atalarından ilk görünür, sahipsiz üst düzey penceresi olanınki (Windows Terminal,
/// VS Code, Claude masaüstü, conhost'taki kabuk). `explorer.exe`'ye varınca durur: masaüstü / taskbar
/// oturumun penceresi değildir.
// shortcut: ata PID'i yeniden kullanılmış olabilir (ata kapanmış); oluşturma zamanı denetlenmiyor,
// yanlış pencere öne gelirse ProcessEntry + GetProcessTimes karşılaştırmasına geç.
#[cfg(windows)]
fn window() -> Option<usize> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    // (pid, ata pid, explorer mi)
    let mut procs: Vec<(u32, u32, bool)> = Vec::with_capacity(512);
    // SAFETY: anlık görüntü yalnız bu blokta; giriş yapısı boyutuyla başlatılır.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
            let exe = String::from_utf16_lossy(&e.szExeFile[..n]);
            procs.push((
                e.th32ProcessID,
                e.th32ParentProcessID,
                exe.eq_ignore_ascii_case("explorer.exe"),
            ));
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    // SAFETY: argümansız.
    let mut pid = unsafe { GetCurrentProcessId() };
    for _ in 0..12 {
        let parent = procs.iter().find(|p| p.0 == pid)?.1;
        let explorer = procs.iter().find(|p| p.0 == parent)?.2;
        if parent == 0 || explorer {
            return None;
        }
        if let Some(w) = top_window(parent) {
            return Some(w);
        }
        pid = parent;
    }
    None
}

#[cfg(not(windows))]
fn window() -> Option<usize> {
    None
}

/// `pid`'in görünür, sahipsiz ilk üst düzey penceresi.
#[cfg(windows)]
fn top_window(pid: u32) -> Option<usize> {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GW_OWNER, GetWindow, GetWindowThreadProcessId, IsWindowVisible,
    };
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> i32 {
        // SAFETY: lp, `top_window`'daki `(pid, bulunan)` çiftini gösterir; EnumWindows dönene dek yaşar.
        let found = unsafe { &mut *(lp as *mut (u32, usize)) };
        let mut owner = 0;
        // SAFETY: h, EnumWindows'un verdiği geçerli tutamaç.
        unsafe {
            GetWindowThreadProcessId(h, &mut owner);
            if owner == found.0 && IsWindowVisible(h) != 0 && GetWindow(h, GW_OWNER).is_null() {
                found.1 = h as usize;
                return 0; // dur
            }
        }
        1
    }
    let mut found = (pid, 0usize);
    // SAFETY: geri çağrı yalnız `found`'a yazar; EnumWindows eşzamanlı.
    unsafe { EnumWindows(Some(each), (&raw mut found) as LPARAM) };
    (found.1 != 0).then_some(found.1)
}

#[cfg(windows)]
fn send(msg: &[u8]) {
    use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_COPYDATA,
    };
    let class: Vec<u16> = TRAY_CLASS.encode_utf16().chain([0]).collect();
    let cds = COPYDATASTRUCT {
        dwData: MAGIC,
        cbData: msg.len() as u32,
        lpData: msg.as_ptr() as *mut _,
    };
    // SAFETY: sınıf adı NUL sonlu; `cds` ve `msg` çağrı boyunca yaşar (SendMessage eşzamanlı, alıcı kopyalar).
    // Tray yoksa FindWindowW null döner; takılıysa 50 ms'de vazgeçilir.
    unsafe {
        let hwnd = FindWindowW(class.as_ptr(), std::ptr::null());
        if !hwnd.is_null() {
            SendMessageTimeoutW(
                hwnd,
                WM_COPYDATA,
                0,
                (&raw const cds) as isize,
                SMTO_ABORTIFHUNG,
                50,
                std::ptr::null_mut(),
            );
        }
    }
}

#[cfg(not(windows))]
fn send(_: &[u8]) {}

fn main() {
    let mut stdin = std::io::stdin().lock();
    let (head, tail) = read_stdin(&mut stdin);
    // Claude Code alt süreçlerine geçer; `agy` / `codex` hook'u da miras alır
    let child = std::env::var_os("CLAUDECODE").is_some();
    let arg = std::env::args().nth(1);
    let (msg, reply) = if let Some(source @ ("codex" | "opencode")) = arg.as_deref() {
        // `Stop` çıkış 0 ise stdout JSON ister
        let reply: &'static [u8] = b"{}\n";
        let stop = field(&head, "hook_event_name") == Some(b"Stop");
        (
            codex_message(source, &head, window, child),
            stop.then_some(reply),
        )
    } else {
        parse_message(
            &head,
            &tail,
            window,
            host_session().as_deref(),
            org().as_deref(),
            child,
        )
    };
    if let Some(msg) = msg {
        send(&msg);
    }
    if let Some(reply) = reply {
        use std::io::Write;
        let mut out = std::io::stdout().lock();
        let _ = out.write_all(reply);
        let _ = out.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(doc: &str) -> Option<String> {
        message(doc.as_bytes(), || None, None, None).map(|m| String::from_utf8(m).unwrap())
    }

    #[test]
    fn codex_events() {
        let m = |ev: &str, child| {
            let doc = format!(r#"{{"session_id":"s","hook_event_name":"{ev}"}}"#);
            String::from_utf8(codex_message("codex", doc.as_bytes(), || None, child).unwrap())
                .unwrap()
        };
        assert_eq!(
            m("PermissionRequest", false),
            r#"{"source":"codex","hook_event_name":"Notification","session_id":"s"}"#
        );
        assert!(m("Stop", false).contains(r#""hook_event_name":"Stop""#));
        assert!(m("Stop", true).contains(r#""hook_event_name":"SessionEnd""#));
    }

    #[test]
    fn window_only_on_waiting_events() {
        let m = |doc: &str| {
            String::from_utf8(message(doc.as_bytes(), || Some(42), None, None).unwrap()).unwrap()
        };
        let ask =
            r#"{"session_id":"s","hook_event_name":"PreToolUse","tool_name":"AskUserQuestion"}"#;
        assert_eq!(
            m(ask),
            r#"{"hook_event_name":"PreToolUse","session_id":"s","tool_name":"AskUserQuestion","hwnd":"42"}"#
        );
        let note = r#"{"session_id":"s","hook_event_name":"Notification","message":"x"}"#;
        assert_eq!(
            m(note),
            r#"{"hook_event_name":"Notification","session_id":"s","hwnd":"42"}"#
        );
        // pencere bulunamadı → alan yok
        let none = message(note.as_bytes(), || None, None, None).unwrap();
        assert!(!String::from_utf8(none).unwrap().contains("hwnd"));
        // tur başı / sonu da pencereyi taşır; araç olayları taşımaz
        let stop = r#"{"session_id":"s","hook_event_name":"Stop"}"#;
        assert!(m(stop).ends_with(r#""hwnd":"42"}"#));
        let pre = r#"{"session_id":"s","hook_event_name":"PreToolUse","tool_name":"Bash"}"#;
        assert!(!m(pre).contains("hwnd"));
    }

    #[test]
    fn worktree_reports_its_project() {
        assert_eq!(project(br"E:\\p\\lowmonitor"), b"lowmonitor");
        assert_eq!(
            project(br"E:\\p\\lowmonitor\\.claude\\worktrees\\brave-saha-1a"),
            b"lowmonitor"
        );
        assert_eq!(project(b"/home/x/.claude/worktrees"), b"x");
        assert_eq!(project(br"C:\\Users\\x\\.claude"), b".claude");
    }

    #[test]
    fn host_session_on_window_events_only() {
        let stop = r#"{"session_id":"s","hook_event_name":"Stop"}"#;
        let m = |doc: &str, h| {
            String::from_utf8(message(doc.as_bytes(), || None, h, None).unwrap()).unwrap()
        };
        assert_eq!(
            m(stop, Some("local_b6b68151-0cfe-4ffd")),
            r#"{"hook_event_name":"Stop","session_id":"s","host":"local_b6b68151-0cfe-4ffd"}"#
        );
        let pre = r#"{"session_id":"s","hook_event_name":"PreToolUse","tool_name":"Bash"}"#;
        assert!(!m(pre, Some("local_x")).contains("host"));
        // biçime uymayan değer gönderilmez (tırnak / kaçış JSON'u bozmasın)
        assert!(!m(stop, Some("local_a\"b")).contains("host"));
        assert!(!m(stop, Some("session_x")).contains("host"));
        assert!(!valid_host("local_") && valid_host("local_A-9"));
    }

    #[test]
    fn org_on_window_events_only() {
        let org = "11111111-2222-4333-8444-555555555555";
        let m = |doc: &str, o| {
            String::from_utf8(message(doc.as_bytes(), || None, None, o).unwrap()).unwrap()
        };
        let prompt = r#"{"session_id":"s","hook_event_name":"UserPromptSubmit"}"#;
        assert!(m(prompt, Some(org)).ends_with(&format!(",\"org\":\"{org}\"}}")));
        let pre = r#"{"session_id":"s","hook_event_name":"PreToolUse","tool_name":"Bash"}"#;
        assert!(!m(pre, Some(org)).contains("org"));
        assert!(!m(prompt, Some("11111111-2222-4333-8444-55555555555\"")).contains("org"));
        assert!(!valid_org("111111112222433384445555555555550000") && valid_org(org));
    }

    #[test]
    fn failures_carry_only_safe_fields() {
        let api = r#"{"session_id":"s","hook_event_name":"StopFailure","error":"rate_limit","error_details":"429 Too Many Requests","last_assistant_message":"API Error: sk-ant-x"}"#;
        let m = String::from_utf8(message(api.as_bytes(), || None, None, None).unwrap()).unwrap();
        assert_eq!(
            m,
            r#"{"hook_event_name":"StopFailure","session_id":"s","detail":"rate_limit"}"#
        );
        // tür beklenmedik biçimdeyse gönderilmez
        let odd =
            r#"{"session_id":"s","hook_event_name":"StopFailure","error":"Rate limit: sk-ant"}"#;
        assert!(
            !String::from_utf8(message(odd.as_bytes(), || None, None, None).unwrap())
                .unwrap()
                .contains("detail")
        );
        let tool = r#"{"session_id":"s","hook_event_name":"PostToolUseFailure","tool_name":"Bash","tool_input":{"command":"x","description":"Testler"},"error":"Exit code 1 sk-ant","is_interrupt": true}"#;
        let m = msg(tool).unwrap();
        assert_eq!(
            m,
            r#"{"hook_event_name":"PostToolUseFailure","session_id":"s","tool_name":"Bash","detail":"Testler","interrupt":"1"}"#
        );
        assert!(
            !msg(&tool.replace("true", "false"))
                .unwrap()
                .contains("interrupt")
        );
    }

    /// Gerçek ata zinciri: test süreci cargo / terminal altında; pencere bulunursa geçerli olmalı.
    #[cfg(windows)]
    #[test]
    fn real_window_is_valid_or_none() {
        if let Some(w) = window() {
            use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;
            // SAFETY: yalnız doğrulama.
            assert_ne!(unsafe { IsWindow(w as _) }, 0);
        }
    }

    #[test]
    fn extracts_three_fields() {
        let doc = r#"{"session_id":"abc","transcript_path":"C:\\Users\\x\\t.jsonl","cwd":"E:\\p","hook_event_name" : "PreToolUse","tool_name":"Bash","tool_input":{"command":"echo \"tool_name\":\"Evil\" sk-ant-secret"}}"#;
        assert_eq!(
            msg(doc).as_deref(),
            Some(
                r#"{"hook_event_name":"PreToolUse","session_id":"abc","project":"p","tool_name":"Bash"}"#
            )
        );
        // araç yok
        assert_eq!(
            msg(r#"{"session_id":"s","hook_event_name":"Stop"}"#).as_deref(),
            Some(r#"{"hook_event_name":"Stop","session_id":"s"}"#)
        );
    }

    #[test]
    fn safe_detail_only() {
        let bash = r#"{"session_id":"s","cwd":"E:\\Projects\\lowmonitor","hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"curl -H \"x-api-key: sk-ant-secret\" x","description":"Release build al"}}"#;
        let m = msg(bash).unwrap();
        assert!(
            m.contains(r#""project":"lowmonitor""#) && m.contains(r#""detail":"Release build al""#)
        );
        assert!(!m.contains("sk-ant") && !m.contains("curl"), "{m}");
        let edit = r#"{"session_id":"s","hook_event_name":"PreToolUse","tool_name":"Edit","tool_input":{"file_path":"C:\\Users\\xan\\secret\\main.rs","old_string":"a"}}"#;
        let m = msg(edit).unwrap();
        assert!(
            m.contains(r#""detail":"main.rs""#) && !m.contains("xan"),
            "{m}"
        );
        // bilinmeyen araç / çok uzun açıklama → ayrıntı yok
        let mcp = r#"{"session_id":"s","hook_event_name":"PreToolUse","tool_name":"mcp__x__y","tool_input":{"description":"z"}}"#;
        assert!(!msg(mcp).unwrap().contains("detail"));
        let long = format!(
            r#"{{"session_id":"s","hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{{"description":"{}"}}}}"#,
            "a".repeat(400)
        );
        assert!(!msg(&long).unwrap().contains("detail"));
    }

    #[test]
    fn stop_background_summary() {
        let plain = r#"{"hook_event_name":"Stop","session_id":"s"}"#;
        assert_eq!(msg(plain).as_deref(), Some(plain));
        let tasks = r#"[{"status":"done"},{"status":"running","description":"scan api","command":"secret"},{"command":"secret"},{"status":null}]"#;
        for size in [0, HEAD - 80, HEAD + TAIL + 1] {
            let doc = format!(
                r#"{{"session_id":"s","hook_event_name":"Stop","last_assistant_message":"{}","background_tasks":{tasks}}}"#,
                "x".repeat(size)
            );
            let (head, tail) = read_stdin(&mut doc.as_bytes());
            let (out, _) = parse_message(&head, &tail, || None, None, None, false);
            assert_eq!(
                out.unwrap().as_slice(),
                br#"{"hook_event_name":"Stop","session_id":"s","bg":2,"bg_label":"scan api"}"#
            );
        }
        let cut = r#"{"session_id":"s","hook_event_name":"Stop","background_tasks":[{"description":"scan"}"#;
        assert_eq!(msg(cut).as_deref(), Some(plain));
        let empty = r#"{"session_id":"s","hook_event_name":"Stop","background_tasks":[]}"#;
        assert_eq!(
            msg(empty).unwrap(),
            r#"{"hook_event_name":"Stop","session_id":"s","bg":0}"#
        );
        // açıklama komutun aynısı ya da başıysa gönderilmez; sıradaki işin açıklaması alınır
        for d in ["curl -H key", "curl -H…"] {
            let doc = format!(
                r#"{{"session_id":"s","hook_event_name":"Stop","background_tasks":[{{"description":"{d}","command":"curl -H key"}},{{"description":"later"}}]}}"#
            );
            assert_eq!(
                msg(&doc).unwrap(),
                r#"{"hook_event_name":"Stop","session_id":"s","bg":2,"bg_label":"later"}"#
            );
        }
    }

    #[test]
    fn truncated_or_incomplete() {
        // 8 KB'ta kesilmiş belge: baştaki alanlar yeter
        let doc = r#"{"session_id":"s","hook_event_name":"PostToolUse","tool_name":"Read","tool_response":"aaaa"#;
        assert_eq!(
            msg(doc).as_deref(),
            Some(r#"{"hook_event_name":"PostToolUse","session_id":"s","tool_name":"Read"}"#)
        );
        assert_eq!(msg(r#"{"hook_event_name":"Stop"}"#), None);
        assert_eq!(msg(r#"{"session_id":"s"}"#), None);
        assert_eq!(msg(r#"{"session_id":"s","hook_event_name":"St"#), None);
        assert_eq!(msg(r#"{"session_id":5,"hook_event_name":"Stop"}"#), None);
        assert_eq!(msg(""), None);
    }

    #[test]
    fn escaped_quote_in_value() {
        let doc = r#"{"session_id":"a\"b","hook_event_name":"Stop"}"#;
        assert_eq!(
            msg(doc).as_deref(),
            Some(r#"{"hook_event_name":"Stop","session_id":"a\"b"}"#)
        );
    }

    #[test]
    fn antigravity_pre_tool_and_safe_detail() {
        let cmd_doc = br#"{"conversationId":"conv-1","cwd":"E:\\Projects\\lowmonitor","hookEventName":"PreToolUse","toolCall":{"id":"t1","name":"run_command","args":{"CommandLine":"curl -H secret","toolSummary":"Run unit tests"}}}"#;
        let (out, reply) = parse_message(cmd_doc, &[], || Some(77), None, None, false);
        assert_eq!(reply, Some(b"{\"decision\":\"ask\"}\n".as_slice()));
        let s = String::from_utf8(out.unwrap()).unwrap();
        assert!(s.contains(r#""source":"antigravity""#) && s.contains(r#""project":"lowmonitor""#));
        assert!(
            s.contains(r#""tool_name":"run_command""#)
                && s.contains(r#""detail":"Run unit tests""#)
        );
        assert!(!s.contains("curl") && !s.contains("secret") && !s.contains("hwnd"));

        let edit_doc = br#"{"conversationId":"conv-1","hookEventName":"PreToolUse","toolCall":{"name":"edit_file","args":{"Path":"C:\\Users\\xan\\secret\\bar.rs"}}}"#;
        let (out, reply) = parse_message(edit_doc, &[], || Some(77), None, None, false);
        assert_eq!(reply, Some(b"{\"decision\":\"ask\"}\n".as_slice()));
        let s = String::from_utf8(out.unwrap()).unwrap();
        assert!(s.contains(r#""detail":"bar.rs""#) && !s.contains("xan"));

        let ask_doc = br#"{"conversationId":"conv-1","hookEventName":"PreToolUse","toolCall":{"name":"ask_question","args":{}}}"#;
        let (out, reply) = parse_message(ask_doc, &[], || Some(77), None, None, false);
        assert_eq!(reply, Some(b"{\"decision\":\"allow\"}\n".as_slice()));
        let s = String::from_utf8(out.unwrap()).unwrap();
        assert!(s.contains(r#""hwnd":"77""#));

        // Claude Code olayı stdout yanıtı üretmez
        let claude_doc = br#"{"session_id":"s","hook_event_name":"PreToolUse","tool_name":"Bash"}"#;
        assert!(
            parse_message(claude_doc, &[], || None, None, None, false)
                .1
                .is_none()
        );
    }

    #[test]
    fn antigravity_post_tool_error_and_stop() {
        let fail = br#"{"conversationId":"c1","hookEventName":"PostToolUse","error":"exit status 1","toolCall":{"name":"run_command","args":{"toolSummary":"Build"}}}"#;
        let (out, reply) = parse_message(fail, &[], || None, None, None, false);
        assert_eq!(reply, Some(b"{}\n".as_slice()));
        let s = String::from_utf8(out.unwrap()).unwrap();
        assert!(s.contains(r#""hook_event_name":"PostToolUseFailure""#));

        let stop_ok =
            br#"{"conversationId":"c1","hookEventName":"Stop","terminationReason":"NO_TOOL_CALL"}"#;
        let (out, reply) = parse_message(stop_ok, &[], || Some(5), None, None, false);
        assert_eq!(reply, Some(b"{}\n".as_slice()));
        let s = String::from_utf8(out.unwrap()).unwrap();
        assert!(s.contains(r#""hook_event_name":"Stop""#) && s.contains(r#""hwnd":"5""#));

        let stop_err =
            br#"{"conversationId":"c1","hookEventName":"Stop","terminationReason":"ERROR"}"#;
        let (out, reply) = parse_message(stop_err, &[], || Some(5), None, None, false);
        assert_eq!(reply, Some(b"{}\n".as_slice()));
        let s = String::from_utf8(out.unwrap()).unwrap();
        assert!(s.contains(r#""hook_event_name":"StopFailure""#));

        // Claude'un başlattığı agy: normal bitiş kaydı siler, hata yine görünür (ADR-0078)
        for (doc, want) in [
            (stop_ok.as_slice(), "SessionEnd"),
            (stop_err, "StopFailure"),
        ] {
            let (out, _) = parse_message(doc, &[], || Some(5), None, None, true);
            let s = String::from_utf8(out.unwrap()).unwrap();
            assert!(s.contains(&format!(r#""hook_event_name":"{want}""#)));
        }

        let pre0 = br#"{"conversationId":"c1","hookEventName":"PreInvocation","invocationNum":0}"#;
        let (out, reply) = parse_message(pre0, &[], || Some(5), None, None, false);
        assert_eq!(reply, Some(b"{}\n".as_slice()));
        let s = String::from_utf8(out.unwrap()).unwrap();
        assert!(
            s.contains(r#""hook_event_name":"UserPromptSubmit""#) && s.contains(r#""hwnd":"5""#)
        );

        let pre2 = br#"{"conversationId":"c1","hookEventName":"PreInvocation","invocationNum":2}"#;
        let (out, reply) = parse_message(pre2, &[], || Some(5), None, None, false);
        assert_eq!(reply, Some(b"{}\n".as_slice()));
        let s = String::from_utf8(out.unwrap()).unwrap();
        assert!(!s.contains("hwnd"));

        let sess = br#"{"conversationId":"c1","hookEventName":"SessionStart"}"#;
        let (out, reply) = parse_message(sess, &[], || None, None, None, false);
        assert!(out.is_none() && reply == Some(b"{}\n".as_slice()));
    }

    fn plan_doc(event: &str, tool: &str, input: &str) -> String {
        format!(
            r#"{{"session_id":"s","hook_event_name":"{event}","tool_name":"{tool}","tool_input":{input},"tool_use_id":"x"}}"#
        )
    }
    const UPDATE_PLAN: &str = "mcp__ccd_turn__update_plan";

    #[test]
    fn plan_items_and_step() {
        let input = r#"{"intro":"secret intro","items":[{"content":"Look","status":"completed"},{"content":"Code \"it\"","status":"in_progress"},{"content":"Test","status":"pending"}],"scope":"continuation"}"#;
        let m = msg(&plan_doc("PreToolUse", UPDATE_PLAN, input)).unwrap();
        assert_eq!(
            m,
            r#"{"hook_event_name":"PreToolUse","session_id":"s","tool_name":"mcp__ccd_turn__update_plan","plan":["Look","Code \"it\"","Test"],"step":"2"}"#
        );
        assert!(!m.contains("secret") && !m.contains("continuation"));
        // PostToolUse planı yeniden yollamaz (advance iki kez uygulanmasın)
        let post = msg(&plan_doc("PostToolUse", UPDATE_PLAN, input)).unwrap();
        assert!(
            !post.contains("plan\":") && !post.contains("step"),
            "{post}"
        );
        let end = |input: &str| msg(&plan_doc("PreToolUse", UPDATE_PLAN, input)).unwrap();
        assert!(end(r#"{"advance":true}"#).ends_with(r#","step":"+"}"#));
        assert!(end(r#"{"done":[2],"start":4}"#).ends_with(r#","step":"4"}"#));
        assert!(!end(r#"{"done":[3]}"#).contains("step"));
        assert!(!end(r#"{"advance":false}"#).contains("step"));
        assert!(!end(r#"{"start":"x"}"#).contains("step"));
        // başka araç: plan okunmaz
        let other = msg(&plan_doc("PreToolUse", "Bash", input)).unwrap();
        assert!(!other.contains("plan\":"));
    }

    #[test]
    fn todo_write_limits() {
        let long = "a".repeat(130);
        let mut todos: Vec<String> = (0..25)
            .map(|i| {
                format!(r#"{{"content":"t{i}","status":"pending","activeForm":"secret form"}}"#)
            })
            .collect();
        todos[0] = format!(r#"{{"content":"{long}","status":"completed","activeForm":"x"}}"#);
        let input = format!(r#"{{"todos":[{}]}}"#, todos.join(","));
        let m = msg(&plan_doc("PreToolUse", "TodoWrite", &input)).unwrap();
        let plan = m.split(r#""plan":["#).nth(1).unwrap();
        let plan = &plan[..plan.find(']').unwrap()];
        assert_eq!(plan.split(',').count(), STEPS_MAX);
        assert!(plan.starts_with(r#""","t1""#), "{plan}");
        assert!(
            m.ends_with(r#"],"step":"0"}"#) && !m.contains("secret"),
            "{m}"
        );
    }

    #[test]
    fn plan_truncated_stays_valid() {
        let input = r#"{"items":[{"content":"A","status":"in_progress"},{"content":"B","status":"pending"},{"content":"C","status":"pending"}]}"#;
        let doc = plan_doc("PreToolUse", UPDATE_PLAN, input);
        for cut in 60..doc.len() {
            if let Some(m) = message(&doc.as_bytes()[..cut], || None, None, None) {
                let m = String::from_utf8(m).unwrap();
                assert!(m.ends_with("\"}"), "{cut}: {m}");
                if let Some(i) = m.find(r#""plan":["#) {
                    assert!(m[i..].contains("],\"step\":\""), "{cut}: {m}");
                }
            }
        }
        let cut = &doc[..doc.find(r#""B""#).unwrap() + 2];
        assert!(msg(cut).unwrap().ends_with(r#""plan":["A"],"step":"1"}"#));
    }

    #[test]
    fn value_walker() {
        let doc = br#"{"a":"x\"]}","b":[1,{"c":"}"}],"d":true, "e" : 12 }"#;
        let kv: Vec<(String, String)> = items(doc, 0)
            .into_iter()
            .map(|(k, v)| {
                (
                    String::from_utf8_lossy(k).into(),
                    String::from_utf8_lossy(v).into(),
                )
            })
            .collect();
        assert_eq!(
            kv,
            [
                ("a".into(), r#""x\"]}""#.into()),
                ("b".into(), r#"[1,{"c":"}"}]"#.into()),
                ("d".into(), "true".into()),
                ("e".into(), "12 ".into()),
            ]
        );
        assert_eq!(items(b"[]", 0), vec![]);
        assert_eq!(items(b"{}", 0), vec![]);
        assert_eq!(items(br#"["a","b"#, 0), vec![(&b""[..], &br#""a""#[..])]);
        assert_eq!(value_end(br#""abc"#, 0), None);
        assert_eq!(value_end(br#"{"a":[1,2]}x"#, 0), Some(11));
        assert_eq!(field(br#"{"k" : "v\"w"}"#, "k"), Some(&br#"v\"w"#[..]));
    }

    #[test]
    fn antigravity_unknown_tool_arg_keys() {
        let doc = br#"{"conversationId":"c1","hookEventName":"PostToolUse","toolCall":{"name":"task_boundary","args":{"TaskName":"Build X","TaskStatus":"Coding","Mode":"EXECUTION","bad-key":"v","Nested":{"Inner":"y"}}}}"#;
        let (out, _) = parse_message(doc, &[], || None, None, None, false);
        let s = String::from_utf8(out.unwrap()).unwrap();
        assert!(
            s.contains(r#""arg_keys":"TaskName,TaskStatus,Mode,Nested""#),
            "{s}"
        );
        assert!(
            !s.contains("Build X")
                && !s.contains("Coding")
                && !s.contains("EXECUTION")
                && !s.contains("Inner")
        );
        let known = br#"{"conversationId":"c1","hookEventName":"PostToolUse","toolCall":{"name":"run_command","args":{"CommandLine":"x","toolSummary":"Build"}}}"#;
        let (out, _) = parse_message(known, &[], || None, None, None, false);
        assert!(
            !String::from_utf8(out.unwrap())
                .unwrap()
                .contains("arg_keys")
        );
        // anahtar sınırı
        let many: Vec<String> = (0..40).map(|i| format!(r#""Key{i:02}":1"#)).collect();
        let big = format!(
            r#"{{"conversationId":"c1","hookEventName":"PostToolUse","toolCall":{{"name":"x","args":{{{}}}}}}}"#,
            many.join(",")
        );
        let keys = arg_keys(&big.as_bytes()[big.find("\"toolCall\"").unwrap()..]);
        assert!(keys.len() <= KEYS_MAX && keys.starts_with(b"Key00,Key01"));
    }

    #[test]
    fn antigravity_large_payload_reads_tail() {
        let padding = "x".repeat(HEAD + TAIL);
        let big = format!(
            r#"{{"toolCall":{{"id":"t1","name":"write_file","args":{{"Path":"E:\\src\\big.rs","Content":"{padding}"}}}},"conversationId":"c-big","cwd":"E:\\p\\lowmonitor","hookEventName":"PostToolUse"}}"#
        );
        let mut cursor = std::io::Cursor::new(big.as_bytes());
        let (head, tail) = read_stdin(&mut cursor);
        assert_eq!(head.len(), HEAD);
        assert_eq!(tail.len(), TAIL);
        let (out, reply) = parse_message(&head, &tail, || None, None, None, false);
        assert_eq!(reply, Some(b"{}\n".as_slice()));
        let s = String::from_utf8(out.unwrap()).unwrap();
        assert!(
            s.contains(r#""source":"antigravity""#)
                && s.contains(r#""hook_event_name":"PostToolUse""#)
                && s.contains(r#""session_id":"c-big""#)
                && s.contains(r#""project":"lowmonitor""#)
                && s.contains(r#""tool_name":"write_file""#)
                && s.contains(r#""detail":"big.rs""#),
            "{s}"
        );
    }

    #[test]
    fn antigravity_toolcall_keys_fallback_when_no_args() {
        let doc = br#"{"toolCall":{"id":"t1","name":"update_steps","arguments":{"steps":[]}},"conversationId":"c1","hookEventName":"PostToolUse"}"#;
        let out = String::from_utf8(ag_message(doc, b"", || None, false).unwrap()).unwrap();
        assert!(
            out.contains(r#""arg_keys":"tc:id,name,arguments""#),
            "{out}"
        );
    }

    #[test]
    fn antigravity_update_focus_emits_detail() {
        let doc = br#"{"toolCall":{"id":"t2","name":"update_focus","args":{"focus":"Running unit tests"}},"conversationId":"c1","hookEventName":"PostToolUse"}"#;
        let out = String::from_utf8(ag_message(doc, b"", || None, false).unwrap()).unwrap();
        assert!(out.contains(r#""detail":"Running unit tests""#), "{out}");
    }

    #[test]
    fn org_from_config_dir() {
        let list = "o-1\tclaude\no-2\twork\n";
        let of = |d: &str| org_of(list, d);
        assert_eq!(of(r"C:\Users\x\.claude-work").as_deref(), Some("o-2"));
        assert_eq!(of(r"C:\Users\x\.claude-work\").as_deref(), Some("o-2"));
        assert_eq!(of(r"C:\Users\x\.claude"), None); // varsayılan giriş: boş org
        assert_eq!(of(r"D:\work"), None);
    }

    #[test]
    fn claude_subagent_and_agent_id_report_root_keys() {
        let pre = br#"{"hook_event_name":"PreToolUse","session_id":"s1","tool_name":"Agent","tool_use_id":"u1","tool_input":{"description":"scan","prompt":"secret"}}"#;
        let out = String::from_utf8(message(pre, || None, None, None).unwrap()).unwrap();
        assert!(
            out.contains(
                r#""arg_keys":"hook_event_name,session_id,tool_name,tool_use_id,tool_input""#
            ),
            "{out}"
        );
        assert!(out.contains(r#""tool_use_id":"u1""#), "{out}");
        assert!(!out.contains("secret"));

        let nested = br#"{"hook_event_name":"PreToolUse","session_id":"s1","tool_name":"Read","agent_id":"a1","tool_input":{"file_path":"x.rs"}}"#;
        let out = String::from_utf8(message(nested, || None, None, None).unwrap()).unwrap();
        assert!(
            out.contains(
                r#""arg_keys":"hook_event_name,session_id,tool_name,agent_id,tool_input""#
            ),
            "{out}"
        );
        assert!(out.contains(r#""agent":"a1""#), "{out}");

        let plain = br#"{"hook_event_name":"PreToolUse","session_id":"s1","tool_name":"Bash","tool_input":{"command":"ls"}}"#;
        let out = String::from_utf8(message(plain, || None, None, None).unwrap()).unwrap();
        assert!(!out.contains("arg_keys"), "{out}");
        assert!(!out.contains(r#""agent""#), "{out}");
        // aracın kendi girdisindeki aynı ad ajan sayılmaz
        let own = br#"{"hook_event_name":"PreToolUse","session_id":"s1","tool_name":"X","tool_input":{"agent_id":"b"}}"#;
        let out = String::from_utf8(message(own, || None, None, None).unwrap()).unwrap();
        assert!(!out.contains(r#""agent""#), "{out}");
    }
}
